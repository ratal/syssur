#![cfg(not(target_arch = "wasm32"))]

use roxmltree::{Document, Node};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use sysmlv2_model::{
    full::{library_to_full_json_with_units, EmissionPolicy},
    model::Model,
};
use syssur_lang::install_prepared_stdlib;

const REPRESENTATIVE_XMI: &[&str] = &[
    "Kernel Libraries/Kernel Data Type Library/ScalarValues.kermlx",
    "Systems Library/Parts.sysmlx",
    "Domain Libraries/Quantities and Units/ISQ.sysmlx",
];

const IMPORTANT_PROPERTIES: &[&str] = &[
    "declaredShortName",
    "direction",
    "isAbstract",
    "isComposite",
    "isEnd",
    "isImpliedIncluded",
    "isOrdered",
    "isReference",
    "isStandard",
    "isUnique",
    "isVariable",
    "isVariation",
    "visibility",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn release_dir() -> PathBuf {
    if let Ok(v) = std::env::var("SYSSUR_OMG_RELEASE_DIR") {
        let p = PathBuf::from(v);
        return if p.is_absolute() {
            p
        } else {
            repo_root().join(p)
        };
    }
    repo_root().join("SysML-v2-Release")
}

fn git_revision(path: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn git_dirty(path: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["status", "--short"])
        .output()
        .is_ok_and(|output| output.status.success() && !output.stdout.is_empty())
}

fn toolkit_revision() -> Option<String> {
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).ok()?;
    lock.lines().find_map(|line| {
        let marker = "source = \"git+https://github.com/Open-MBEE/sysml-toolkit.git?branch=main#";
        line.strip_prefix(marker)?
            .strip_suffix('"')
            .map(str::to_string)
    })
}

fn local_type(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_string()
}

fn xsi_type(node: Node<'_, '_>) -> Option<String> {
    node.attributes()
        .find(|a| {
            a.name() == "type"
                && a.namespace()
                    .is_some_and(|n| n.contains("XMLSchema-instance"))
        })
        .map(|a| local_type(a.value()))
}

fn xmi_id(node: Node<'_, '_>) -> Option<String> {
    node.attributes()
        .find(|a| a.name() == "id" && a.namespace().is_some_and(|n| n.contains("XMI")))
        .map(|a| a.value().to_string())
        .or_else(|| node.attribute("elementId").map(str::to_string))
}

fn href_id(value: &str) -> String {
    value.rsplit('#').next().unwrap_or(value).trim().to_string()
}

fn plain_attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.name() == name && attribute.namespace().is_none())
        .map(|attribute| attribute.value())
}

fn xml_ref(node: Node<'_, '_>) -> Option<String> {
    node.attribute("href")
        .or_else(|| {
            node.attributes()
                .find(|a| a.name() == "idref" && a.namespace().is_some_and(|n| n.contains("XMI")))
                .map(|a| a.value())
        })
        .map(href_id)
        .or_else(|| xmi_id(node))
}

fn xml_refs(node: Node<'_, '_>, property: &str) -> Vec<String> {
    let mut refs = Vec::new();
    if let Some(value) = plain_attribute(node, property) {
        refs.extend(
            value
                .split_whitespace()
                .filter(|s| !s.is_empty())
                .map(href_id),
        );
    }
    for child in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == property)
    {
        if let Some(value) = xml_ref(child) {
            refs.push(value);
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

fn json_refs(row: &Value, property: &str) -> Vec<String> {
    fn collect(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(id) => out.push(id.clone()),
            Value::Array(values) => values.iter().for_each(|value| collect(value, out)),
            Value::Object(object) => {
                if let Some(id) = object.get("@id").and_then(Value::as_str) {
                    out.push(id.to_string());
                } else if let Some(reference) = object.get("@ref").and_then(Value::as_str) {
                    out.push(reference.to_string());
                }
            }
            _ => {}
        }
    }
    let mut refs = Vec::new();
    if let Some(value) = row.get(property) {
        collect(value, &mut refs);
    }
    refs.sort();
    refs.dedup();
    refs
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct ElementFact {
    id: String,
    qualified_name: String,
    metaclass: String,
    owner: Option<String>,
    types: Vec<String>,
    properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct RelationshipFact {
    id: String,
    metaclass: String,
    implied: bool,
    owner: Option<String>,
    endpoints: BTreeSet<(String, String)>,
}

#[derive(Clone, Debug, Default, Serialize)]
struct NormalizedFacts {
    elements: BTreeMap<String, ElementFact>,
    relationships: BTreeMap<String, RelationshipFact>,
    unsupported: BTreeMap<String, usize>,
    #[serde(skip)]
    internal_ids: BTreeSet<String>,
}

fn relation_endpoint_refs(
    metaclass: &str,
    owner: Option<&str>,
    refs: impl Fn(&str) -> Vec<String>,
) -> BTreeSet<(String, String)> {
    let mut endpoints = BTreeSet::new();
    let pair = |source: &str, target: &str| (source.to_string(), target.to_string());
    let add_pairs =
        |out: &mut BTreeSet<(String, String)>, sources: Vec<String>, targets: Vec<String>| {
            for source in sources {
                for target in &targets {
                    out.insert((source.clone(), target.clone()));
                }
            }
        };
    let explicit = match metaclass {
        "Subclassification" => Some(("subclassifier", "superclassifier")),
        "FeatureTyping" | "ConjugatedPortTyping" => Some(("typedFeature", "type")),
        "Subsetting" => Some(("subsettingFeature", "subsettedFeature")),
        "CrossSubsetting" => Some(("crossingFeature", "crossedFeature")),
        "Redefinition" => Some(("redefiningFeature", "redefinedFeature")),
        "ReferenceSubsetting" => Some(("referencingFeature", "referencedFeature")),
        "TypeFeaturing" => Some(("featureOfType", "featuringType")),
        "FeatureChaining" => Some(("feature", "chainingFeature")),
        "Specialization" => Some(("specific", "general")),
        "Conjugation" => Some(("conjugatedType", "type")),
        "Dependency" => Some(("client", "supplier")),
        _ => None,
    };
    if let Some((source_property, target_property)) = explicit {
        let mut sources = refs(source_property);
        if sources.is_empty() && owner.is_some() {
            sources.push(owner.unwrap().to_string());
        }
        add_pairs(&mut endpoints, sources, refs(target_property));
        return endpoints;
    }

    let target_property = match metaclass {
        "OwningMembership"
        | "FeatureMembership"
        | "EndFeatureMembership"
        | "ParameterMembership"
        | "ReturnParameterMembership"
        | "ResultExpressionMembership"
        | "FeatureValue"
        | "VariantMembership" => Some("ownedRelatedElement"),
        "Membership" => Some("memberElement"),
        "MembershipImport" => Some("importedMembership"),
        "NamespaceImport" => Some("importedNamespace"),
        _ => None,
    };
    if let (Some(source), Some(target_property)) = (owner, target_property) {
        add_pairs(
            &mut endpoints,
            vec![source.to_string()],
            refs(target_property),
        );
    } else {
        if let (Some(source), Some(target)) = (
            refs("source").into_iter().next(),
            refs("target").into_iter().next(),
        ) {
            endpoints.insert(pair(&source, &target));
        }
    }
    endpoints
}

fn is_relationship_metaclass(metaclass: &str) -> bool {
    matches!(
        metaclass,
        "Subclassification"
            | "FeatureTyping"
            | "ConjugatedPortTyping"
            | "Subsetting"
            | "CrossSubsetting"
            | "Redefinition"
            | "ReferenceSubsetting"
            | "TypeFeaturing"
            | "FeatureChaining"
            | "Specialization"
            | "Conjugation"
            | "Dependency"
            | "OwningMembership"
            | "FeatureMembership"
            | "EndFeatureMembership"
            | "ParameterMembership"
            | "ReturnParameterMembership"
            | "ResultExpressionMembership"
            | "FeatureValue"
            | "VariantMembership"
            | "Membership"
            | "MembershipImport"
            | "NamespaceImport"
            | "BindingConnector"
    ) || metaclass.ends_with("Membership")
        || metaclass.ends_with("Import")
}

fn normalize_xmi_doc(raw: &str) -> Result<NormalizedFacts, roxmltree::Error> {
    let doc = Document::parse(raw)?;
    let mut facts = NormalizedFacts::default();
    let mut pending_types: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    fn walk(
        node: Node<'_, '_>,
        owner_id: Option<String>,
        owner_qname: Option<String>,
        facts: &mut NormalizedFacts,
        pending_types: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        let metaclass = xsi_type(node)
            .or_else(|| (node.tag_name().name() == "Namespace").then(|| "Namespace".into()));
        let is_relationship = node.tag_name().name() == "ownedRelationship";
        let current_id = xmi_id(node);
        let mut child_owner_id = owner_id.clone();
        let mut child_owner_qname = owner_qname.clone();

        if let Some(ref metaclass) = metaclass {
            if is_relationship {
                let implied = node.attribute("isImplied") == Some("true");
                let endpoints =
                    relation_endpoint_refs(metaclass, owner_id.as_deref(), |p| xml_refs(node, p));
                if endpoints.is_empty() {
                    *facts.unsupported.entry(metaclass.clone()).or_default() += 1;
                } else if let Some(id) = current_id.clone() {
                    facts.relationships.insert(
                        id.clone(),
                        RelationshipFact {
                            id,
                            metaclass: metaclass.clone(),
                            implied,
                            owner: owner_id.clone(),
                            endpoints,
                        },
                    );
                    if matches!(metaclass.as_str(), "FeatureTyping" | "ConjugatedPortTyping") {
                        let rel = facts
                            .relationships
                            .get(&current_id.clone().unwrap())
                            .unwrap();
                        for (source, target) in &rel.endpoints {
                            pending_types
                                .entry(source.clone())
                                .or_default()
                                .insert(target.clone());
                        }
                    }
                }
            } else if let Some(id) = current_id.clone() {
                child_owner_id = Some(id.clone());
                facts.internal_ids.insert(id.clone());
                if let Some(name) = node.attribute("declaredName") {
                    let qualified_name = owner_qname
                        .as_deref()
                        .map(|owner| format!("{owner}::{name}"))
                        .unwrap_or_else(|| name.to_string());
                    child_owner_qname = Some(qualified_name.clone());
                    let properties = IMPORTANT_PROPERTIES
                        .iter()
                        .filter_map(|property| {
                            node.attribute(*property)
                                .map(|value| ((*property).to_string(), value.to_string()))
                        })
                        .collect();
                    facts.elements.insert(
                        id.clone(),
                        ElementFact {
                            id,
                            qualified_name: qualified_name.clone(),
                            metaclass: metaclass.clone(),
                            owner: if qualified_name.contains("::") {
                                owner_id.clone()
                            } else {
                                None
                            },
                            types: Vec::new(),
                            properties,
                        },
                    );
                }
            }
        }

        for child in node.children().filter(Node::is_element) {
            walk(
                child,
                child_owner_id.clone(),
                child_owner_qname.clone(),
                facts,
                pending_types,
            );
        }
    }

    let Some(root) = doc.root().first_element_child() else {
        return Ok(facts);
    };
    walk(root, None, None, &mut facts, &mut pending_types);
    for (id, types) in pending_types {
        if let Some(element) = facts.elements.get_mut(&id) {
            element.types = types.into_iter().collect();
        }
    }
    let relationship_count = facts.relationships.len();
    facts.relationships.retain(|_, relationship| {
        relationship.endpoints.iter().all(|(source, target)| {
            (!facts.internal_ids.contains(source) || facts.elements.contains_key(source))
                && (!facts.internal_ids.contains(target) || facts.elements.contains_key(target))
        })
    });
    let omitted = relationship_count - facts.relationships.len();
    if omitted > 0 {
        facts.unsupported.insert(
            "<relationship involving unnamed synthetic element>".into(),
            omitted,
        );
    }
    Ok(facts)
}

fn merge_facts(target: &mut NormalizedFacts, source: NormalizedFacts) {
    target.elements.extend(source.elements);
    target.relationships.extend(source.relationships);
    for (metaclass, count) in source.unsupported {
        *target.unsupported.entry(metaclass).or_default() += count;
    }
    target.internal_ids.extend(source.internal_ids);
}

fn normalize_xmi_files(base: &Path) -> NormalizedFacts {
    let mut facts = NormalizedFacts::default();
    for relative in REPRESENTATIVE_XMI {
        let path = base.join("sysml.library.xmi.implied").join(relative);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let parsed = normalize_xmi_doc(&raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
        merge_facts(&mut facts, parsed);
    }
    facts
}

fn normalize_full_json(
    full: &Value,
    expected_elements: &BTreeMap<String, ElementFact>,
) -> NormalizedFacts {
    let rows = full
        .as_array()
        .expect("toolkit library full JSON must be an element array");
    let by_id: BTreeMap<&str, &Value> = rows
        .iter()
        .filter_map(|row| row.get("@id").and_then(Value::as_str).map(|id| (id, row)))
        .collect();
    let expected_ids: BTreeSet<&str> = expected_elements.keys().map(String::as_str).collect();
    let selected_roots: Vec<String> = expected_elements
        .values()
        .filter(|element| !element.qualified_name.contains("::"))
        .map(|element| element.qualified_name.clone())
        .collect();

    let mut scoped = BTreeSet::new();
    for row in rows {
        let id = row.get("@id").and_then(Value::as_str);
        let qname = row.get("qualifiedName").and_then(Value::as_str);
        if id.is_some_and(|id| expected_ids.contains(id))
            || qname.is_some_and(|qname| {
                selected_roots
                    .iter()
                    .any(|root| qname == root || qname.starts_with(&format!("{root}::")))
            })
        {
            if let Some(id) = id {
                scoped.insert(id.to_string());
            }
        }
    }
    loop {
        let before = scoped.len();
        for (id, row) in &by_id {
            if json_refs(row, "owner")
                .iter()
                .any(|owner| scoped.contains(owner))
            {
                scoped.insert((*id).to_string());
            }
        }
        if scoped.len() == before {
            break;
        }
    }

    let mut facts = NormalizedFacts::default();
    for row in rows {
        let Some(id) = row.get("@id").and_then(Value::as_str) else {
            continue;
        };
        let Some(metaclass) = row.get("@type").and_then(Value::as_str) else {
            continue;
        };
        let model_name = row
            .get("declaredName")
            .or_else(|| row.get("name"))
            .and_then(Value::as_str);
        if let Some(name) = model_name {
            if !scoped.contains(id) {
                continue;
            }
            let qualified_name = row
                .get("qualifiedName")
                .and_then(Value::as_str)
                .unwrap_or(name)
                .to_string();
            let properties = IMPORTANT_PROPERTIES
                .iter()
                .filter_map(|property| {
                    row.get(*property)
                        .and_then(|value| match value {
                            Value::String(v) => Some(v.clone()),
                            Value::Bool(v) => Some(v.to_string()),
                            Value::Number(v) => Some(v.to_string()),
                            _ => None,
                        })
                        .map(|value| ((*property).to_string(), value))
                })
                .collect();
            facts.elements.insert(
                id.to_string(),
                ElementFact {
                    id: id.to_string(),
                    qualified_name: qualified_name.clone(),
                    metaclass: metaclass.to_string(),
                    owner: if qualified_name.contains("::") {
                        json_refs(row, "owner").into_iter().next()
                    } else {
                        None
                    },
                    types: Vec::new(),
                    properties,
                },
            );
        } else {
            if !is_relationship_metaclass(metaclass)
                && json_refs(row, "source").is_empty()
                && json_refs(row, "target").is_empty()
            {
                continue;
            }
            let endpoints =
                relation_endpoint_refs(metaclass, None, |property| json_refs(row, property));
            let owner = json_refs(row, "owner").into_iter().next();
            let endpoints = if endpoints.is_empty() {
                relation_endpoint_refs(metaclass, owner.as_deref(), |property| {
                    json_refs(row, property)
                })
            } else {
                endpoints
            };
            let in_scope = owner.as_ref().is_some_and(|id| scoped.contains(id))
                || endpoints.iter().any(|(source, _)| scoped.contains(source));
            if !in_scope {
                continue;
            }
            if endpoints.is_empty() {
                *facts.unsupported.entry(metaclass.to_string()).or_default() += 1;
                continue;
            }
            facts.relationships.insert(
                id.to_string(),
                RelationshipFact {
                    id: id.to_string(),
                    metaclass: metaclass.to_string(),
                    implied: row.get("isImplied").and_then(Value::as_bool) == Some(true),
                    owner,
                    endpoints,
                },
            );
        }
    }
    let relationship_types: Vec<(String, String)> = facts
        .relationships
        .values()
        .filter(|relationship| {
            matches!(
                relationship.metaclass.as_str(),
                "FeatureTyping" | "ConjugatedPortTyping"
            )
        })
        .flat_map(|relationship| relationship.endpoints.iter().cloned())
        .collect();
    for (source, target) in relationship_types {
        if let Some(element) = facts.elements.get_mut(&source) {
            if !element.types.contains(&target) {
                element.types.push(target);
            }
        }
    }
    for element in facts.elements.values_mut() {
        element.types.sort();
        element.types.dedup();
    }
    facts.internal_ids = scoped;
    let before = facts.relationships.len();
    facts.relationships.retain(|_, relationship| {
        relationship.endpoints.iter().all(|(source, target)| {
            (!facts.internal_ids.contains(source) || facts.elements.contains_key(source))
                && (!facts.internal_ids.contains(target) || facts.elements.contains_key(target))
        })
    });
    let omitted = before - facts.relationships.len();
    if omitted > 0 {
        facts.unsupported.insert(
            "<relationship involving unnamed synthetic element>".into(),
            omitted,
        );
    }
    facts
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
struct Comparison {
    matched: Vec<String>,
    missing: Vec<String>,
    unexpected: Vec<String>,
    mismatched: Vec<String>,
}

fn render_element(element: &ElementFact) -> String {
    format!(
        "{} [{}] owner={} type={:?} properties={:?}",
        element.qualified_name,
        element.metaclass,
        element.owner.as_deref().unwrap_or("-"),
        element.types,
        element.properties
    )
}

fn render_relationship(relationship: &RelationshipFact) -> String {
    format!(
        "{} {} {} {:?}",
        relationship.id,
        relationship.metaclass,
        if relationship.implied {
            "implied"
        } else {
            "explicit"
        },
        relationship.endpoints
    )
}

fn compare_fact_maps<T: Clone>(
    expected: &BTreeMap<String, T>,
    actual: &BTreeMap<String, T>,
    eq: impl Fn(&T, &T) -> bool,
    render: impl Fn(&T) -> String,
    mismatch: impl Fn(&T, &T) -> String,
) -> Comparison {
    let mut result = Comparison::default();
    for (id, expected_fact) in expected {
        match actual.get(id) {
            None => result
                .missing
                .push(format!("{id}: {}", render(expected_fact))),
            Some(actual_fact) if eq(expected_fact, actual_fact) => {
                result
                    .matched
                    .push(format!("{id}: {}", render(expected_fact)));
            }
            Some(actual_fact) => result.mismatched.push(format!(
                "{id}: expected {}; actual {} ({})",
                render(expected_fact),
                render(actual_fact),
                mismatch(expected_fact, actual_fact)
            )),
        }
    }
    for (id, actual_fact) in actual {
        if !expected.contains_key(id) {
            result
                .unexpected
                .push(format!("{id}: {}", render(actual_fact)));
        }
    }
    result
}

fn normalized_element_comparable(mut element: ElementFact, other: &ElementFact) -> ElementFact {
    element
        .properties
        .retain(|key, _| other.properties.contains_key(key));
    element
}

fn compare_elements(
    expected: &BTreeMap<String, ElementFact>,
    actual: &BTreeMap<String, ElementFact>,
) -> Comparison {
    compare_fact_maps(
        expected,
        actual,
        |expected, actual| expected == &normalized_element_comparable(actual.clone(), expected),
        render_element,
        |expected, actual| {
            let mut fields = Vec::new();
            for (name, left, right) in [
                (
                    "qualified name",
                    expected.qualified_name.as_str(),
                    actual.qualified_name.as_str(),
                ),
                (
                    "metaclass",
                    expected.metaclass.as_str(),
                    actual.metaclass.as_str(),
                ),
                (
                    "owner",
                    expected.owner.as_deref().unwrap_or("-"),
                    actual.owner.as_deref().unwrap_or("-"),
                ),
            ] {
                if left != right {
                    fields.push(format!("{name} {left:?} != {right:?}"));
                }
            }
            if expected.types != actual.types {
                fields.push(format!("types {:?} != {:?}", expected.types, actual.types));
            }
            for (property, value) in &expected.properties {
                let actual_value = actual.properties.get(property).map(String::as_str);
                if actual_value != Some(value.as_str()) {
                    fields.push(format!("{property} {value:?} != {:?}", actual_value));
                }
            }
            fields.join("; ")
        },
    )
}

fn compare_relationships(
    expected: &BTreeMap<String, RelationshipFact>,
    actual: &BTreeMap<String, RelationshipFact>,
) -> Comparison {
    fn semantic_equal(left: &RelationshipFact, right: &RelationshipFact) -> bool {
        left.metaclass == right.metaclass
            && left.implied == right.implied
            && left.endpoints == right.endpoints
    }
    fn sources(fact: &RelationshipFact) -> BTreeSet<&str> {
        fact.endpoints
            .iter()
            .map(|(source, _)| source.as_str())
            .collect()
    }

    let mut result = Comparison::default();
    let mut remaining: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    for expected_fact in expected.values() {
        if let Some((actual_id, _)) = remaining
            .iter()
            .filter_map(|id| actual.get(*id).map(|fact| (*id, fact)))
            .find(|(_, fact)| semantic_equal(expected_fact, fact))
        {
            result.matched.push(format!(
                "{}: {} == {}",
                expected_fact.id,
                render_relationship(expected_fact),
                actual_id
            ));
            remaining.remove(actual_id);
            continue;
        }
        let source_set = sources(expected_fact);
        if let Some((actual_id, actual_fact)) = remaining
            .iter()
            .filter_map(|id| actual.get(*id).map(|fact| (*id, fact)))
            .find(|(_, fact)| {
                expected_fact.metaclass == fact.metaclass
                    && expected_fact.implied == fact.implied
                    && sources(fact) == source_set
            })
        {
            result.mismatched.push(format!(
                "{}: expected {}; actual {} (endpoints {:?} != {:?}; relationship UUIDs are not semantic identity)",
                expected_fact.id,
                render_relationship(expected_fact),
                render_relationship(actual_fact),
                expected_fact.endpoints,
                actual_fact.endpoints
            ));
            remaining.remove(actual_id);
        } else {
            result.missing.push(format!(
                "{}: {}",
                expected_fact.id,
                render_relationship(expected_fact)
            ));
        }
    }
    for id in remaining {
        result
            .unexpected
            .push(format!("{id}: {}", render_relationship(&actual[id])));
    }
    result
}

fn render_comparison(lines: &mut Vec<String>, heading: &str, comparison: &Comparison) {
    lines.push(format!("## {heading}"));
    lines.push(String::new());
    lines.push(format!("- Matched: **{}**", comparison.matched.len()));
    lines.push(format!("- Missing: **{}**", comparison.missing.len()));
    lines.push(format!("- Unexpected: **{}**", comparison.unexpected.len()));
    lines.push(format!("- Mismatched: **{}**", comparison.mismatched.len()));
    for (name, values) in [
        ("Missing", &comparison.missing),
        ("Unexpected", &comparison.unexpected),
        ("Mismatched", &comparison.mismatched),
    ] {
        if values.is_empty() {
            continue;
        }
        lines.push(String::new());
        lines.push(format!("### {name}"));
        lines.extend(values.iter().take(200).map(|value| format!("- `{value}`")));
        if values.len() > 200 {
            lines.push(format!("- … {} additional facts", values.len() - 200));
        }
    }
    lines.push(String::new());
}

fn write_report(
    base: &Path,
    expected: &NormalizedFacts,
    actual: &NormalizedFacts,
    elements: &Comparison,
    relationships: &Comparison,
) {
    #[derive(Serialize)]
    struct Report<'a> {
        release_revision: Option<String>,
        release_dirty: bool,
        toolkit_revision: Option<String>,
        syssur_revision: Option<String>,
        syssur_dirty: bool,
        release_path: String,
        source: &'static str,
        corpus: Vec<&'static str>,
        elements: &'a Comparison,
        relationships: &'a Comparison,
        unsupported_xmi: &'a BTreeMap<String, usize>,
        unsupported_syssur: &'a BTreeMap<String, usize>,
        limitations: Vec<&'static str>,
    }

    let limitations = vec![
        "Comparison is intentionally scoped to three representative standard/kernel/domain packages, not every file in the 120 MB official XMI corpus.",
        "XMI hrefs and xmi:idrefs are normalized to their UUID fragment; external endpoint identities are compared by normative ID without importing the target file.",
        "XMI has no serialized qualifiedName: named element qualification is reconstructed from XML ownership. Derived synthetic names whose owner is a relationship are represented by the nearest non-relationship element owner.",
        "Only important scalar properties exposed as XMI attributes are compared. Derived collection closures, documentation bodies, textual representations, expressions, and positional expression values are not scalar-normalized by this differential.",
        "Relationship families without a normalizable source/target encoding are listed as unsupported rather than being counted as matches. They include non-binary and expression-specific associations if encountered.",
        "Toolkit full JSON is emitted at EmissionPolicy::default (passthrough). Closure-level inherited/imported collections are therefore not asserted by the differential.",
        "The pinned toolkit full form does not expose names for eight XMI-declared synthetic snapshot features; their IDs and incident relationships therefore remain explicit missing facts rather than being silently equated by UUID.",
    ];
    let report = Report {
        release_revision: git_revision(base),
        release_dirty: git_dirty(base),
        toolkit_revision: toolkit_revision(),
        syssur_revision: git_revision(&repo_root()),
        syssur_dirty: git_dirty(&repo_root()),
        release_path: base.display().to_string(),
        source: "Systems-Modeling/SysML-v2-Release/sysml.library.xmi.implied",
        corpus: REPRESENTATIVE_XMI.to_vec(),
        elements,
        relationships,
        unsupported_xmi: &expected.unsupported,
        unsupported_syssur: &actual.unsupported,
        limitations: limitations.clone(),
    };

    let out_dir = repo_root().join("target/omg-conformance");
    std::fs::create_dir_all(&out_dir).expect("create target/omg-conformance");
    std::fs::write(
        out_dir.join("xmi_implied_diff.json"),
        serde_json::to_string_pretty(&report).expect("serialize differential JSON") + "\n",
    )
    .expect("write differential JSON");

    let mut lines = vec![
        "# Official XMI Implied Normalized Differential".to_string(),
        String::new(),
        "> This report compares resolved Syssur/SysML semantics with the official release's `sysml.library.xmi.implied`; it is a representative fact differential, not a complete OMG conformance claim.".to_string(),
        String::new(),
        "## Provenance".to_string(),
        String::new(),
        format!(
            "- Release revision: `{}`{}",
            git_revision(base).as_deref().unwrap_or("unavailable"),
            if git_dirty(base) {
                " (dirty checkout)"
            } else {
                ""
            }
        ),
        format!("- Toolkit revision: `{}`", toolkit_revision().as_deref().unwrap_or("unavailable")),
        format!(
            "- Syssur revision: `{}`{}",
            git_revision(&repo_root())
                .as_deref()
                .unwrap_or("unavailable"),
            if git_dirty(&repo_root()) {
                " (dirty worktree)"
            } else {
                ""
            }
        ),
        format!("- Official source: `{}/sysml.library.xmi.implied`", base.display()),
        String::new(),
        "## Representative Corpus".to_string(),
        String::new(),
    ];
    for file in REPRESENTATIVE_XMI {
        lines.push(format!("- `{file}`"));
    }
    lines.push(String::new());
    render_comparison(&mut lines, "Named Elements", elements);
    render_comparison(
        &mut lines,
        "Relationships (Explicit + Implied)",
        relationships,
    );
    lines.push("## Normalization Limits".to_string());
    lines.push(String::new());
    for limitation in limitations {
        lines.push(format!("- {limitation}"));
    }
    if !expected.unsupported.is_empty() || !actual.unsupported.is_empty() {
        lines.push(String::new());
        lines.push("## Unsupported Relationship Encodings".to_string());
        lines.push(String::new());
        for (side, values) in [
            ("official XMI", &expected.unsupported),
            ("Syssur/toolkit", &actual.unsupported),
        ] {
            lines.push(format!("### {side}"));
            for (metaclass, count) in values {
                lines.push(format!("- `{metaclass}`: {count}"));
            }
        }
    }
    std::fs::write(out_dir.join("xmi_implied_diff.md"), lines.join("\n") + "\n")
        .expect("write differential Markdown");
}

fn comparison_ids(values: &[String]) -> BTreeSet<&str> {
    values
        .iter()
        .filter_map(|value| value.split_once(':').map(|(id, _)| id))
        .collect()
}

#[test]
fn normalizer_handles_attribute_href_and_owned_relationship_endpoints() {
    let facts = normalize_xmi_doc(
        r#"<?xml version="1.0"?>
        <sysml:Namespace xmlns:xmi="http://www.omg.org/XMI"
          xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
          xmlns:sysml="https://www.omg.org/spec/SysML/20250201"
          xmi:id="root">
          <ownedRelationship xsi:type="sysml:OwningMembership" xmi:id="m1">
            <ownedRelatedElement xsi:type="sysml:LibraryPackage" xmi:id="p1"
              declaredName="P" isStandard="true">
              <ownedRelationship xsi:type="sysml:OwningMembership" xmi:id="m2">
                <ownedRelatedElement xsi:type="sysml:DataType" xmi:id="d1"
                  declaredName="D" isAbstract="true">
                  <ownedRelationship xsi:type="sysml:Subclassification" xmi:id="s1"
                    subclassifier="d1" isImplied="true">
                    <superclassifier href="Else.kermlx#base"/>
                  </ownedRelationship>
                </ownedRelatedElement>
              </ownedRelationship>
            </ownedRelatedElement>
          </ownedRelationship>
        </sysml:Namespace>"#,
    )
    .unwrap();
    assert_eq!(facts.elements["d1"].qualified_name, "P::D");
    assert_eq!(facts.elements["d1"].owner.as_deref(), Some("p1"));
    assert_eq!(
        facts.relationships["s1"].endpoints,
        BTreeSet::from([("d1".into(), "base".into())])
    );
    assert!(facts.relationships["s1"].implied);
    assert_eq!(
        facts.relationships["m2"].endpoints,
        BTreeSet::from([("p1".into(), "d1".into())])
    );
}

#[test]
fn comparison_classifies_mismatched_facts_instead_of_only_counts() {
    let expected = BTreeMap::from([(
        "d1".to_string(),
        ElementFact {
            id: "d1".into(),
            qualified_name: "P::D".into(),
            metaclass: "DataType".into(),
            owner: Some("p1".into()),
            types: vec!["base".into()],
            properties: BTreeMap::from([("isAbstract".into(), "true".into())]),
        },
    )]);
    let mut changed = expected.clone();
    changed.get_mut("d1").unwrap().owner = Some("wrong".into());
    let comparison = compare_elements(&expected, &changed);
    assert!(comparison.matched.is_empty());
    assert_eq!(comparison.mismatched.len(), 1);
    assert!(comparison.mismatched[0].contains("owner"));
}

#[test]
#[ignore]
fn omg_stdlib_xmi_implied_conformance() {
    let base = release_dir();
    let expected = normalize_xmi_files(&base);
    assert!(
        !expected.elements.is_empty() && !expected.relationships.is_empty(),
        "representative XMI corpus did not yield elements and relationships"
    );

    let mut model = Model::new();
    install_prepared_stdlib(&mut model).expect("install prepared standard library");
    let (full, units) = library_to_full_json_with_units(&model, EmissionPolicy::default())
        .expect("emit full standard library JSON");
    assert!(units.len() >= REPRESENTATIVE_XMI.len());
    let actual = normalize_full_json(&full, &expected.elements);
    let elements = compare_elements(&expected.elements, &actual.elements);
    let relationships = compare_relationships(&expected.relationships, &actual.relationships);
    write_report(&base, &expected, &actual, &elements, &relationships);

    eprintln!(
        "XMI differential: elements {}/{} matched, relationships {}/{} matched; report: {}",
        elements.matched.len(),
        expected.elements.len(),
        relationships.matched.len(),
        expected.relationships.len(),
        repo_root()
            .join("target/omg-conformance/xmi_implied_diff.md")
            .display()
    );

    assert!(
        elements.unexpected.is_empty()
            && elements.mismatched.is_empty()
            && relationships.unexpected.is_empty()
            && relationships.mismatched.is_empty(),
        "normalized XMI differential gained unexpected/mismatched facts; elements missing={} unexpected={} mismatched={}, relationships missing={} unexpected={} mismatched={}",
        elements.missing.len(),
        elements.unexpected.len(),
        elements.mismatched.len(),
        relationships.missing.len(),
        relationships.unexpected.len(),
        relationships.mismatched.len()
    );

    let pinned_release =
        git_revision(&base).as_deref() == Some("15e8a465123a86a928d0021febdcaddcd8294679");
    let pinned_toolkit =
        toolkit_revision().as_deref() == Some("15baacf60668eb8cb88a494005c5ff7058b35103");
    if pinned_release && pinned_toolkit {
        let expected_missing_elements = BTreeSet::from([
            "251ae611-fd79-5f96-a0f5-0b668cce7282",
            "3494e5e2-50f3-5ce5-9029-abf42a3df9e8",
            "3fd32af5-cc7d-52f7-86d3-a6c940f96f64",
            "5b6c2252-aaf4-5bc3-b7e3-d28ab07419b4",
            "8bd09fdc-81fc-533c-a26e-946dfcfbabb7",
            "b20b9624-d9bf-5b89-99ba-ee82e4157a2d",
            "b6801dfd-6ce8-5932-99ab-4d7dc651c16a",
            "e1d12982-0a72-5f43-a435-246d4522ab1c",
        ]);
        let expected_missing_relationships = BTreeSet::from([
            "0ad92fd8-f07a-5391-bea5-2653ffdf9f9f",
            "1847021e-b82a-5161-a578-68191220af23",
            "1a928365-a6fd-5cfb-91d2-2d72c399af3f",
            "1f83333e-f19b-502a-ad39-0535a624c90c",
            "1fb25fab-70ed-5c81-91e5-4ed964ff658a",
            "3e1fce34-fafe-5a25-b839-d8156056f824",
            "4fc02331-4228-5fc9-a336-35e4542836c6",
            "527c0264-b357-5eb7-af67-adb815568fba",
            "53e7122a-0ba1-541e-8134-7026fa9e0f90",
            "5796bad4-998b-5af0-b46e-7f7129f0bfe6",
            "587b2fe4-a76d-5482-b8bf-b0735b586cae",
            "6611d932-5c00-5086-a836-85a6dfadec80",
            "6ed6e17f-27e4-5345-b87f-88fb4073fbc0",
            "77a2d0e4-a079-5120-a380-f38efc7c2a39",
            "780d9aba-da08-534d-80a8-eb70a82d4b68",
            "7c250810-eed1-5ce1-b431-747d4b0d464b",
            "8b2450ca-5156-51c5-aa39-c682e3c40f00",
            "9ec5e3cf-2488-5ecc-b247-56c79b316921",
            "a98917f9-1779-536a-bc08-e3a65a01c8f5",
            "b449adf9-583a-5003-802e-4f5a57fa6b31",
            "bca4fdb7-774d-5f48-bfbd-f12817abebb3",
            "c40d9a22-c3fe-556d-8086-c22cf04f6051",
            "d5de5eb2-ed86-519d-aaec-ab4dcd4bd2d5",
            "d6bfd232-2dcd-52af-b7ca-b6026c870622",
            "e0830c9c-f311-55d2-a519-f7b987487a4a",
            "f2d29197-aa1c-5a7f-a080-29f99a905845",
        ]);
        assert_eq!(
            comparison_ids(&elements.missing),
            expected_missing_elements,
            "the missing named-element baseline changed for the pinned release/toolkit"
        );
        assert_eq!(
            comparison_ids(&relationships.missing),
            expected_missing_relationships,
            "the missing relationship baseline changed for the pinned release/toolkit"
        );
        assert!(
            comparison_ids(&elements.matched).contains("d1e9242d-b2e3-5270-bf69-4f4fb0447193"),
            "ScalarValues::Boolean must remain a matched named identity"
        );
        assert!(
            comparison_ids(&relationships.matched).contains("2502e06c-4320-540a-9e0b-7536638044a1"),
            "explicit Boolean specialization must remain matched"
        );
        assert!(
            comparison_ids(&relationships.matched).contains("a5c2ea85-e02a-5e8c-8675-5a3175135fbe"),
            "implied Part::start subsetting must remain matched"
        );
    } else if !elements.missing.is_empty() || !relationships.missing.is_empty() {
        panic!(
            "missing XMI facts require a revision-scoped baseline; release={:?}, toolkit={:?}",
            git_revision(&base),
            toolkit_revision()
        );
    }
}

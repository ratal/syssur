#![cfg(not(target_arch = "wasm32"))]

use roxmltree::{Document, Node};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use sysmlv2_model::{
    full::{resolved_compact_to_full_json_text, EmissionPolicy, TextLayout},
    json::{library_to_compact_json_with_units, ClosurePolicy, ResolvedModel},
    model::Model,
};
use syssur_lang::install_prepared_stdlib;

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
        let source =
            line.strip_prefix("source = \"git+https://github.com/Open-MBEE/sysml-toolkit.git")?;
        let (_, revision) = source.strip_suffix('"')?.split_once('#')?;
        Some(revision.to_string())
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

fn uuid_like(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 8 | 13 | 18 | 23) && *byte == b'-'
                || !matches!(index, 8 | 13 | 18 | 23) && byte.is_ascii_hexdigit()
        })
}

fn normalize_qualified_name(value: &str) -> String {
    value
        .split("::")
        .map(|part| {
            part.strip_prefix('\'')
                .and_then(|part| part.strip_suffix('\''))
                .unwrap_or(part)
        })
        .collect::<Vec<_>>()
        .join("::")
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

fn json_scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct ElementFact {
    id: String,
    qualified_name: String,
    metaclass: String,
    owner: Option<String>,
    types: Vec<String>,
    properties: BTreeMap<String, String>,
    references: BTreeMap<String, Vec<String>>,
    synthetic: bool,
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
        "FeatureInverting" => Some(("featureInverted", "invertingFeature")),
        "Disjoining" => Some(("typeDisjoined", "disjoiningType")),
        "Specialization" => Some(("specific", "general")),
        "Conjugation" => Some(("conjugatedType", "type")),
        "PortConjugation" => Some(("conjugatedType", "originalPortDefinition")),
        "Annotation" => Some(("annotatingElement", "annotatedElement")),
        "Dependency" => Some(("client", "supplier")),
        _ => None,
    };
    if let Some((source_property, target_property)) = explicit {
        let mut sources = refs(source_property);
        if let (true, Some(owner)) = (sources.is_empty(), owner) {
            sources.push(owner.to_string());
        }
        add_pairs(&mut endpoints, sources, refs(target_property));
        if !endpoints.is_empty() {
            return endpoints;
        }
    }

    if matches!(
        metaclass,
        "Unioning" | "Intersecting" | "Differencing" | "FeatureValue"
    ) {
        let target_property = match metaclass {
            "Unioning" => "unioningType",
            "Intersecting" => "intersectingType",
            "Differencing" => "differencingType",
            _ => "ownedRelatedElement",
        };
        if let Some(source) = owner {
            add_pairs(
                &mut endpoints,
                vec![source.to_string()],
                refs(target_property),
            );
        }
        if !endpoints.is_empty() {
            return endpoints;
        }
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
        value if value.ends_with("Membership") => Some("ownedRelatedElement"),
        _ => None,
    };
    if let (Some(source), Some(target_property)) = (owner, target_property) {
        add_pairs(
            &mut endpoints,
            vec![source.to_string()],
            refs(target_property),
        );
        if !endpoints.is_empty() {
            return endpoints;
        }
    }
    if let (Some(source), Some(target)) = (
        refs("source").into_iter().next(),
        refs("target").into_iter().next(),
    ) {
        endpoints.insert(pair(&source, &target));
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
            | "FeatureInverting"
            | "Disjoining"
            | "Unioning"
            | "Intersecting"
            | "Differencing"
            | "FeatureValue"
            | "Specialization"
            | "Conjugation"
            | "PortConjugation"
            | "Dependency"
            | "OwningMembership"
            | "FeatureMembership"
            | "EndFeatureMembership"
            | "ParameterMembership"
            | "ReturnParameterMembership"
            | "ResultExpressionMembership"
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
            if is_relationship || is_relationship_metaclass(metaclass) {
                let implied = node.attribute("isImplied") == Some("true");
                let endpoints =
                    relation_endpoint_refs(metaclass, owner_id.as_deref(), |p| xml_refs(node, p));
                if endpoints.is_empty() && metaclass != "BindingConnector" {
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
            }
            if !is_relationship {
                if let Some(id) = current_id.clone() {
                    child_owner_id = Some(id.clone());
                    facts.internal_ids.insert(id.clone());
                    let synthetic = node.attribute("declaredName").is_none();
                    let qualified_name = if let Some(name) = node.attribute("declaredName") {
                        owner_qname
                            .as_deref()
                            .map(|owner| format!("{owner}::{name}"))
                            .unwrap_or_else(|| name.to_string())
                    } else {
                        format!("<synthetic:{metaclass}:{id}>")
                    };
                    if !synthetic {
                        child_owner_qname = Some(qualified_name.clone());
                    }
                    let mut properties = BTreeMap::new();
                    for attribute in node
                        .attributes()
                        .filter(|attribute| attribute.namespace().is_none())
                    {
                        if matches!(attribute.name(), "elementId" | "declaredName")
                            || attribute.value().split_whitespace().all(uuid_like)
                        {
                            continue;
                        }
                        properties
                            .insert(attribute.name().to_string(), attribute.value().to_string());
                    }
                    let mut references: BTreeMap<String, Vec<String>> = node
                        .attributes()
                        .filter(|attribute| {
                            attribute.namespace().is_none()
                                && !matches!(
                                    attribute.name(),
                                    "elementId" | "declaredName" | "declaredShortName"
                                )
                        })
                        .filter_map(|attribute| {
                            let ids: Vec<String> = attribute
                                .value()
                                .split_whitespace()
                                .filter(|value| uuid_like(value))
                                .map(href_id)
                                .collect();
                            (!ids.is_empty()).then(|| (attribute.name().to_string(), ids))
                        })
                        .collect();
                    for child in node.children().filter(Node::is_element) {
                        let property = child.tag_name().name();
                        if matches!(property, "ownedRelationship" | "ownedRelatedElement") {
                            continue;
                        }
                        let ids = xml_refs(node, property);
                        if !ids.is_empty() {
                            references
                                .entry(property.to_string())
                                .or_default()
                                .extend(ids);
                        }
                    }
                    for ids in references.values_mut() {
                        ids.sort();
                        ids.dedup();
                    }
                    facts.elements.insert(
                        id.clone(),
                        ElementFact {
                            id,
                            qualified_name: qualified_name.clone(),
                            metaclass: metaclass.clone(),
                            owner: if synthetic || qualified_name.contains("::") {
                                owner_id.clone()
                            } else {
                                None
                            },
                            types: Vec::new(),
                            properties,
                            references,
                            synthetic,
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

fn official_xmi_files(base: &Path) -> Vec<String> {
    fn visit(root: &Path, directory: &Path, files: &mut Vec<String>) {
        for entry in std::fs::read_dir(directory).expect("read official XMI directory") {
            let path = entry.expect("official XMI entry").path();
            if path.is_dir() {
                visit(root, &path, files);
            } else if matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("sysmlx" | "kermlx")
            ) {
                files.push(
                    path.strip_prefix(root)
                        .expect("XMI file below corpus root")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }

    let root = base.join("sysml.library.xmi.implied");
    let mut files = Vec::new();
    visit(&root, &root, &mut files);
    files.sort();
    files
}

fn normalize_xmi_files(base: &Path) -> (Vec<String>, NormalizedFacts) {
    let files = official_xmi_files(base);
    let mut facts = NormalizedFacts::default();
    for relative in &files {
        let path = base.join("sysml.library.xmi.implied").join(relative);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let parsed = normalize_xmi_doc(&raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
        merge_facts(&mut facts, parsed);
    }
    (files, facts)
}

fn normalize_full_json_str(full_json: &str) -> NormalizedFacts {
    use serde::de::{Deserializer, SeqAccess, Visitor};

    struct FactsVisitor;
    impl<'de> Visitor<'de> for FactsVisitor {
        type Value = NormalizedFacts;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON array of toolkit full-form element objects")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut facts = NormalizedFacts::default();
            let mut scoped = BTreeSet::new();
            let mut direct_owners: HashMap<String, Option<String>> = HashMap::new();
            let mut pending_owning_rel: Vec<(String, String)> = Vec::new();
            while let Some(row) = seq.next_element::<Value>()? {
                let Some(id) = row.get("@id").and_then(Value::as_str) else {
                    continue;
                };
                scoped.insert(id.to_string());
                let direct_owner = json_refs(&row, "owner").into_iter().next();
                direct_owners.insert(id.to_string(), direct_owner.clone());
                let Some(metaclass) = row.get("@type").and_then(Value::as_str) else {
                    continue;
                };
                let declared_name = row.get("declaredName").and_then(Value::as_str);
                if let Some(name) = declared_name {
                    let qualified_name = row
                        .get("qualifiedName")
                        .and_then(Value::as_str)
                        .unwrap_or(name)
                        .to_string();
                    let mut properties: BTreeMap<String, String> = row
                        .as_object()
                        .expect("full JSON row is an object")
                        .iter()
                        .filter(|(property, _)| {
                            !property.starts_with('@')
                                && !matches!(
                                    property.as_str(),
                                    "elementId"
                                        | "declaredName"
                                        | "declaredShortName"
                                        | "name"
                                        | "qualifiedName"
                                )
                        })
                        .filter_map(|(property, value)| {
                            json_scalar(value).map(|value| (property.clone(), value))
                        })
                        .collect();
                    if let Some(short_name) = row.get("shortName").and_then(json_scalar) {
                        properties.insert("declaredShortName".into(), short_name);
                    }
                    let owner = if qualified_name.contains("::") {
                        if direct_owner.is_none() {
                            if let Some(rel) =
                                json_refs(&row, "owningRelationship").into_iter().next()
                            {
                                pending_owning_rel.push((id.to_string(), rel));
                            }
                        }
                        direct_owner.clone()
                    } else {
                        None
                    };
                    facts.elements.insert(
                        id.to_string(),
                        ElementFact {
                            id: id.to_string(),
                            qualified_name: normalize_qualified_name(&qualified_name),
                            metaclass: metaclass.to_string(),
                            owner,
                            types: Vec::new(),
                            properties,
                            references: row
                                .as_object()
                                .expect("full JSON row is an object")
                                .iter()
                                .filter(|(property, _)| {
                                    !matches!(
                                        property.as_str(),
                                        "owner"
                                            | "owningRelationship"
                                            | "ownedRelationship"
                                            | "ownedRelatedElement"
                                            | "source"
                                            | "target"
                                            | "elementId"
                                            | "declaredName"
                                            | "declaredShortName"
                                            | "shortName"
                                    )
                                })
                                .filter_map(|(property, value)| {
                                    let ids: Vec<String> = json_refs(&row, property)
                                        .into_iter()
                                        .filter(|id| uuid_like(id))
                                        .collect();
                                    (!ids.is_empty() && !value.is_string())
                                        .then(|| (property.clone(), ids))
                                })
                                .collect(),
                            synthetic: false,
                        },
                    );
                } else if !is_relationship_metaclass(metaclass) || metaclass == "BindingConnector" {
                    if direct_owner.is_none() {
                        if let Some(rel) = json_refs(&row, "owningRelationship").into_iter().next()
                        {
                            pending_owning_rel.push((id.to_string(), rel));
                        }
                    }
                    facts.elements.insert(
                        id.to_string(),
                        ElementFact {
                            id: id.to_string(),
                            qualified_name: format!("<synthetic:{metaclass}:{id}>"),
                            metaclass: metaclass.to_string(),
                            owner: direct_owner.clone(),
                            types: Vec::new(),
                            properties: row
                                .as_object()
                                .expect("full JSON row is an object")
                                .iter()
                                .filter(|(property, _)| {
                                    !property.starts_with('@')
                                        && !matches!(
                                            property.as_str(),
                                            "elementId" | "declaredName" | "declaredShortName"
                                        )
                                })
                                .filter_map(|(property, value)| {
                                    json_scalar(value).map(|value| (property.clone(), value))
                                })
                                .collect(),
                            references: BTreeMap::new(),
                            synthetic: true,
                        },
                    );
                }
                if is_relationship_metaclass(metaclass)
                    || (!json_refs(&row, "source").is_empty()
                        && !json_refs(&row, "target").is_empty())
                {
                    let endpoints = relation_endpoint_refs(metaclass, None, |property| {
                        json_refs(&row, property)
                    });
                    let owner = direct_owner;
                    let endpoints = if endpoints.is_empty() {
                        relation_endpoint_refs(metaclass, owner.as_deref(), |property| {
                            json_refs(&row, property)
                        })
                    } else {
                        endpoints
                    };
                    if endpoints.is_empty() {
                        if metaclass != "BindingConnector" {
                            *facts.unsupported.entry(metaclass.to_string()).or_default() += 1;
                        }
                    } else {
                        facts.relationships.insert(
                            id.to_string(),
                            RelationshipFact {
                                id: id.to_string(),
                                metaclass: metaclass.to_string(),
                                implied: row.get("isImplied").and_then(Value::as_bool)
                                    == Some(true),
                                owner,
                                endpoints,
                            },
                        );
                    }
                }
            }
            for (id, rel_id) in pending_owning_rel {
                if let Some(element) = facts.elements.get_mut(&id) {
                    element.owner = direct_owners.get(&rel_id).cloned().flatten();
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
            Ok(facts)
        }
    }

    serde_json::Deserializer::from_str(full_json)
        .deserialize_seq(FactsVisitor)
        .expect("toolkit library full JSON must be a valid element array")
}

fn reconcile_synthetic_identities(
    expected: &NormalizedFacts,
    actual: &mut NormalizedFacts,
) -> usize {
    let mut expected_to_actual: BTreeMap<String, String> = BTreeMap::new();
    let mut used_actual = BTreeSet::new();
    for (id, element) in &expected.elements {
        if actual
            .elements
            .get(id)
            .is_some_and(|actual| !element.synthetic || actual.synthetic)
        {
            expected_to_actual.insert(id.clone(), id.clone());
            used_actual.insert(id.clone());
        }
    }

    let properties_match = |expected: &ElementFact, actual: &ElementFact| {
        expected.properties.iter().all(|(property, value)| {
            actual
                .properties
                .get(property)
                .is_some_and(|actual| actual == value)
        })
    };
    let types_match =
        |expected: &ElementFact, actual: &ElementFact, mapping: &BTreeMap<String, String>| {
            expected.types.len() == actual.types.len()
                && expected.types.iter().all(|target| {
                    let actual_target = mapping.get(target).map(String::as_str);
                    actual_target.is_some_and(|target| actual.types.contains(&target.to_string()))
                        || expected.types.is_empty()
                })
        };
    let mut changed = true;
    while changed {
        changed = false;
        let mut candidates: BTreeMap<(Option<String>, String), Vec<String>> = BTreeMap::new();
        for (id, element) in &actual.elements {
            if element.synthetic && !used_actual.contains(id) {
                candidates
                    .entry((element.owner.clone(), element.metaclass.clone()))
                    .or_default()
                    .push(id.clone());
            }
        }
        for (expected_id, expected_element) in &expected.elements {
            if !expected_element.synthetic || expected_to_actual.contains_key(expected_id) {
                continue;
            }
            let Some(owner) = expected_element
                .owner
                .as_ref()
                .and_then(|owner| expected_to_actual.get(owner))
                .cloned()
                .or_else(|| expected_element.owner.is_none().then_some(String::new()))
            else {
                continue;
            };
            let actual_owner = (!owner.is_empty()).then_some(owner);
            let Some(values) =
                candidates.get_mut(&(actual_owner.clone(), expected_element.metaclass.clone()))
            else {
                continue;
            };
            if let Some(index) = values.iter().position(|actual_id| {
                let actual_element = &actual.elements[actual_id];
                properties_match(expected_element, actual_element)
                    && types_match(expected_element, actual_element, &expected_to_actual)
            }) {
                let actual_id = values.remove(index);
                used_actual.insert(actual_id.clone());
                expected_to_actual.insert(expected_id.clone(), actual_id);
                changed = true;
            }
        }
    }

    let actual_to_expected: BTreeMap<String, String> = expected_to_actual
        .into_iter()
        .map(|(expected, actual)| (actual, expected))
        .collect();
    let old_elements = std::mem::take(&mut actual.elements);
    for (old_id, mut element) in old_elements {
        let id = actual_to_expected.get(&old_id).cloned().unwrap_or(old_id);
        element.id = id.clone();
        if let Some(expected) = expected.elements.get(&id) {
            element.qualified_name = expected.qualified_name.clone();
        }
        if let Some(owner) = &element.owner {
            if let Some(expected_owner) = actual_to_expected.get(owner) {
                element.owner = Some(expected_owner.clone());
            }
        }
        for target in &mut element.types {
            if let Some(expected_target) = actual_to_expected.get(target) {
                *target = expected_target.clone();
            }
        }
        actual.elements.insert(id, element);
    }
    for relationship in actual.relationships.values_mut() {
        if let Some(owner) = &relationship.owner {
            if let Some(expected_owner) = actual_to_expected.get(owner) {
                relationship.owner = Some(expected_owner.clone());
            }
        }
        relationship.endpoints = relationship
            .endpoints
            .iter()
            .map(|(source, target)| {
                (
                    actual_to_expected
                        .get(source)
                        .cloned()
                        .unwrap_or_else(|| source.clone()),
                    actual_to_expected
                        .get(target)
                        .cloned()
                        .unwrap_or_else(|| target.clone()),
                )
            })
            .collect();
    }
    actual_to_expected.len()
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
        .references
        .retain(|key, _| other.references.contains_key(key));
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
            for (property, value) in &expected.references {
                if actual.references.get(property) != Some(value) {
                    fields.push(format!(
                        "{property} references {value:?} != {:?}",
                        actual.references.get(property)
                    ));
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
    type SemanticKey = (String, bool, BTreeSet<(String, String)>);
    type SourceKey = (String, bool, BTreeSet<String>);
    fn sources(fact: &RelationshipFact) -> BTreeSet<String> {
        fact.endpoints
            .iter()
            .map(|(source, _)| source.clone())
            .collect()
    }

    let mut result = Comparison::default();
    let mut remaining: BTreeSet<String> = actual.keys().cloned().collect();
    let mut exact: BTreeMap<SemanticKey, BTreeSet<String>> = BTreeMap::new();
    let mut by_source: BTreeMap<SourceKey, BTreeSet<String>> = BTreeMap::new();
    for (id, fact) in actual {
        exact
            .entry((fact.metaclass.clone(), fact.implied, fact.endpoints.clone()))
            .or_default()
            .insert(id.clone());
        by_source
            .entry((fact.metaclass.clone(), fact.implied, sources(fact)))
            .or_default()
            .insert(id.clone());
    }

    for expected_fact in expected.values() {
        let semantic_key = (
            expected_fact.metaclass.clone(),
            expected_fact.implied,
            expected_fact.endpoints.clone(),
        );
        if let Some(actual_id) = exact.get_mut(&semantic_key).and_then(|values| {
            while let Some(id) = values.pop_first() {
                if remaining.contains(&id) {
                    return Some(id);
                }
            }
            None
        }) {
            let actual_fact = &actual[&actual_id];
            result.matched.push(format!(
                "{}: {} == {}",
                expected_fact.id,
                render_relationship(expected_fact),
                actual_id
            ));
            remaining.remove(&actual_id);
            if let Some(values) = by_source.get_mut(&(
                actual_fact.metaclass.clone(),
                actual_fact.implied,
                sources(actual_fact),
            )) {
                values.remove(&actual_id);
            }
            continue;
        }
        let source_key = (
            expected_fact.metaclass.clone(),
            expected_fact.implied,
            sources(expected_fact),
        );
        if let Some(actual_id) = by_source.get_mut(&source_key).and_then(|values| {
            while let Some(id) = values.pop_first() {
                if remaining.contains(&id) {
                    return Some(id);
                }
            }
            None
        }) {
            let actual_fact = &actual[&actual_id];
            result.mismatched.push(format!(
                "{}: expected {}; actual {} (endpoints {:?} != {:?}; relationship UUIDs are not semantic identity)",
                expected_fact.id,
                render_relationship(expected_fact),
                render_relationship(actual_fact),
                expected_fact.endpoints,
                actual_fact.endpoints
            ));
            remaining.remove(&actual_id);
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
            .push(format!("{id}: {}", render_relationship(&actual[&id])));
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
    corpus: &[String],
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
        corpus: &'a [String],
        elements: &'a Comparison,
        relationships: &'a Comparison,
        unsupported_xmi: &'a BTreeMap<String, usize>,
        unsupported_syssur: &'a BTreeMap<String, usize>,
        limitations: Vec<&'static str>,
    }

    let limitations = vec![
        "XMI hrefs and xmi:idrefs are normalized to their UUID fragment; external endpoint identities are compared by normative ID without importing the target file.",
        "XMI has no serialized qualifiedName: named element qualification is reconstructed from XML ownership. Unnamed elements are normalized by metaclass, ownership, scalar facts, collections, expressions, and source identity.",
        "All scalar attributes and normalizable collection references are compared. Expression trees are represented by their canonical owned synthetic elements and reference facts.",
        "Relationship families without a normalizable source/target encoding are listed as unsupported rather than being counted as matches.",
        "Toolkit full JSON is emitted with ClosurePolicy::Closure; inherited/imported collections are asserted wherever the XMI serializes the same fact.",
        "The canonical model retains unnamed synthetic rows and external reference identities. Semantically equivalent synthetic UUIDs are reconciled only when ownership, metaclass, types, and scalar facts agree.",
    ];
    let report = Report {
        release_revision: git_revision(base),
        release_dirty: git_dirty(base),
        toolkit_revision: toolkit_revision(),
        syssur_revision: git_revision(&repo_root()),
        syssur_dirty: git_dirty(&repo_root()),
        release_path: base.display().to_string(),
        source: "Systems-Modeling/SysML-v2-Release/sysml.library.xmi.implied",
        corpus,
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
        "> This report compares resolved Syssur/SysML semantics with all official `sysml.library.xmi.implied` files; missing/mismatched facts remain upstream or implementation blockers, not a conformance claim.".to_string(),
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
        "## Official Corpus".to_string(),
        String::new(),
    ];
    for file in corpus {
        lines.push(format!("- `{file}`"));
    }
    lines.push(String::new());
    render_comparison(&mut lines, "Elements (Named + Synthetic)", elements);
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
            references: BTreeMap::new(),
            synthetic: false,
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
    let (corpus, expected) = normalize_xmi_files(&base);
    assert!(
        !expected.elements.is_empty() && !expected.relationships.is_empty(),
        "official XMI corpus did not yield elements and relationships"
    );
    assert_eq!(corpus.len(), 94, "official XMI corpus drifted");
    assert_eq!(
        expected
            .relationships
            .values()
            .filter(|relationship| relationship.implied)
            .count(),
        178_336,
        "the official implied relationship inventory changed"
    );

    let full_json = {
        let mut model = Model::new();
        install_prepared_stdlib(&mut model).expect("install prepared standard library");
        let (compact, units) = library_to_compact_json_with_units(&model);
        assert!(units.len() >= corpus.len());
        let resolved = ResolvedModel::build(&model);
        let policy = EmissionPolicy {
            closures: ClosurePolicy::Closure {
                include_implied: true,
            },
            ..EmissionPolicy::default()
        };
        resolved_compact_to_full_json_text(resolved, &model, compact, policy, TextLayout::Compact)
            .expect("emit full standard library JSON")
    };
    let mut actual = normalize_full_json_str(&full_json);
    drop(full_json);
    let reconciled = reconcile_synthetic_identities(&expected, &mut actual);
    eprintln!("XMI synthetic identity normalization: {reconciled} shared semantic identities");
    let elements = compare_elements(&expected.elements, &actual.elements);
    let relationships = compare_relationships(&expected.relationships, &actual.relationships);
    write_report(
        &base,
        &corpus,
        &expected,
        &actual,
        &elements,
        &relationships,
    );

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
        elements.missing.is_empty()
            && elements.unexpected.is_empty()
            && elements.mismatched.is_empty()
            && relationships.missing.is_empty()
            && relationships.unexpected.is_empty()
            && relationships.mismatched.is_empty()
            && expected.unsupported.is_empty()
            && actual.unsupported.is_empty(),
        "full 94-file semantic XMI differential is blocked; elements missing={} unexpected={} mismatched={}, relationships missing={} unexpected={} mismatched={}, unsupported XMI={:?}, unsupported Syssur={:?}",
        elements.missing.len(),
        elements.unexpected.len(),
        elements.mismatched.len(),
        relationships.missing.len(),
        relationships.unexpected.len(),
        relationships.mismatched.len(),
        expected.unsupported,
        actual.unsupported
    );
}

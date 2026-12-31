use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use sysmlv2_model::json::{
    derives, property_catalog, CatalogEntry, Derived, DerivedValue, ElementRef, PropertyShape,
    Reference, ResolvedModel,
};
use sysmlv2_model::metamodel;
use sysmlv2_syntax::ast::{FeatureSpecialization, Member, MemberKind, SourceUnit, Usage};
use syssur_model::{
    CanonicalDerivedFact, CanonicalDerivedStatus, CanonicalDiagnostic, CanonicalElement,
    CanonicalMetaclassSpec, CanonicalModel, CanonicalPropertyKind, CanonicalPropertySpec,
    CanonicalSourceSpan, DiagnosticItem,
};

fn property_kind(entry: CatalogEntry, target: &str) -> CanonicalPropertyKind {
    match entry.shape {
        PropertyShape::Array => CanonicalPropertyKind::Array,
        PropertyShape::Boolean => CanonicalPropertyKind::Boolean,
        PropertyShape::Enumeration => CanonicalPropertyKind::Enumeration,
        PropertyShape::RequiredReference => CanonicalPropertyKind::Reference,
        PropertyShape::Nullable | PropertyShape::Scalar => match target {
            "Boolean" => CanonicalPropertyKind::Boolean,
            "Integer" | "UnlimitedNatural" | "Natural" | "Real" => CanonicalPropertyKind::Number,
            "String" => CanonicalPropertyKind::String,
            "Element" | "Relationship" | "Namespace" | "Type" | "Feature" | "Classifier" => {
                CanonicalPropertyKind::Reference
            }
            other if other.ends_with("Kind") => CanonicalPropertyKind::Enumeration,
            _ => CanonicalPropertyKind::Reference,
        },
        _ => CanonicalPropertyKind::Any,
    }
}

pub(crate) fn canonical_metamodel() -> BTreeMap<String, CanonicalMetaclassSpec> {
    let entries: Vec<_> = property_catalog().collect();
    let mut metaclasses: BTreeMap<String, CanonicalMetaclassSpec> = BTreeMap::new();
    for entry in &entries {
        let Some(property) = metamodel::property(entry.metaclass, entry.property) else {
            continue;
        };
        let effective = property.effective.unwrap_or(property.requested);
        let spec = CanonicalPropertySpec {
            id: property.requested.id.to_string(),
            declaring_metaclass: property.requested.declaring_metaclass.to_string(),
            name: property.requested.name.to_string(),
            target: effective.target.to_string(),
            kind: property_kind(*entry, effective.target),
            derived: effective.derived,
            lower: effective.lower,
            upper: effective.upper,
            unique: effective.unique,
            ordered: effective.ordered,
            enum_values: effective
                .enum_values
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            storage_names: effective
                .storage_names
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            default_json: effective
                .default_json
                .and_then(|raw| serde_json::from_str(raw).ok()),
        };
        metaclasses
            .entry(entry.metaclass.to_string())
            .or_default()
            .properties
            .insert(entry.property.to_string(), spec);
    }

    let names: Vec<String> = metaclasses.keys().cloned().collect();
    let mut declaring_metaclasses = BTreeSet::new();
    for entry in &entries {
        if let Some(property) = metamodel::property(entry.metaclass, entry.property) {
            declaring_metaclasses.insert(property.requested.declaring_metaclass.to_string());
            if let Some(effective) = property.effective {
                declaring_metaclasses.insert(effective.declaring_metaclass.to_string());
            }
        }
    }
    let mut ancestors: BTreeSet<String> = names
        .iter()
        .cloned()
        .chain(metaclasses.values().flat_map(|metaclass| {
            metaclass
                .properties
                .values()
                .map(|property| property.target.clone())
        }))
        .collect();
    ancestors.extend(declaring_metaclasses);
    for name in &names {
        let conforms_to = ancestors
            .iter()
            .filter(|general| {
                general.as_str() != name && sysmlv2_model::json::metaclass_conforms(name, general)
            })
            .cloned()
            .collect();
        if let Some(spec) = metaclasses.get_mut(name) {
            spec.ancestors = conforms_to;
        }
    }
    metaclasses
}

fn reference_value(resolved: &ResolvedModel, reference: Reference) -> Value {
    match reference {
        Reference::Element(element) => json!({"@id": resolved.element_id(element).to_string()}),
        Reference::External(id) => json!({"@id": id.to_string()}),
        Reference::Unresolved(spelling) => json!({"@ref": spelling}),
        _ => Value::Null,
    }
}

fn derived_value(resolved: &ResolvedModel, value: DerivedValue) -> Value {
    match value {
        DerivedValue::Null => Value::Null,
        DerivedValue::Bool(value) => json!(value),
        DerivedValue::Str(value) | DerivedValue::Literal(value) => json!(value),
        DerivedValue::Element(element) => {
            json!({"@id": resolved.element_id(element).to_string()})
        }
        DerivedValue::Elements(elements) => Value::Array(
            elements
                .into_iter()
                .map(|element| json!({"@id": resolved.element_id(element).to_string()}))
                .collect(),
        ),
        DerivedValue::Reference(reference) => reference_value(resolved, reference),
        DerivedValue::References(references) => Value::Array(
            references
                .into_iter()
                .map(|reference| reference_value(resolved, reference))
                .collect(),
        ),
        DerivedValue::Strings(values) => {
            Value::Array(values.into_iter().map(Value::String).collect())
        }
        DerivedValue::Literals(values) => {
            Value::Array(values.into_iter().map(Value::String).collect())
        }
        _ => Value::Null,
    }
}

fn semantic_status(metaclass: &str, property: &str) -> CanonicalDerivedStatus {
    match derives(metaclass, property) {
        sysmlv2_model::json::Derives::Exact => CanonicalDerivedStatus::Exact,
        sysmlv2_model::json::Derives::Passthrough => CanonicalDerivedStatus::Passthrough,
        _ => CanonicalDerivedStatus::NotComputed,
    }
}

fn id_of(resolved: &ResolvedModel, element: ElementRef) -> String {
    resolved.element_id(element).to_string()
}

pub(crate) fn from_resolved(
    resolved: &mut ResolvedModel,
    unit_files: &[String],
    parsed_units: &BTreeMap<String, SourceUnit>,
) -> CanonicalModel {
    let mut model = CanonicalModel {
        metamodel: canonical_metamodel(),
        ..CanonicalModel::default()
    };
    let user_ids: BTreeSet<String> = resolved
        .user_elements()
        .map(|element| id_of(resolved, element))
        .collect();
    let mut queue: Vec<ElementRef> = resolved.elements().collect();
    let mut seen = BTreeSet::new();
    let mut implied = BTreeSet::new();
    for element in queue.clone() {
        let id = id_of(resolved, element);
        if !seen.insert(id.clone()) {
            continue;
        }
        if user_ids.contains(&id) {
            for relationship in resolved.implied_relationships(element) {
                let relationship_id = id_of(resolved, relationship);
                implied.insert(relationship_id.clone());
                seen.insert(relationship_id);
                queue.push(relationship);
            }
        }
    }

    let refs: Vec<ElementRef> = queue
        .into_iter()
        .filter(|element| seen.contains(&id_of(resolved, *element)))
        .collect();
    let mut owner_by_relationship = BTreeMap::new();
    let mut relationship_by_child = BTreeMap::new();
    for &element in &refs {
        let owner_id = id_of(resolved, element);
        for relationship in resolved.owned_relationships(element) {
            owner_by_relationship.insert(id_of(resolved, relationship), owner_id.clone());
        }
        for child in resolved.owned_related_elements(element) {
            relationship_by_child.insert(id_of(resolved, child), id_of(resolved, element));
        }
    }

    for element in refs {
        let id = id_of(resolved, element);
        let metaclass = resolved.element_type(element).to_string();
        let mut canonical = CanonicalElement::new(id.clone(), metaclass.clone());
        canonical.name = resolved.element_name(element).map(str::to_string);
        canonical.qualified_name = resolved.element_qualified_name(element);
        canonical.properties = resolved.element_properties(element).into_iter().collect();
        canonical.owner = resolved.owner(element).map(|owner| id_of(resolved, owner));
        canonical.owning_relationship = relationship_by_child.get(&id).cloned();
        canonical.owned_relationships = resolved
            .owned_relationships(element)
            .into_iter()
            .map(|relationship| id_of(resolved, relationship))
            .collect();
        canonical.owned_related_elements = resolved
            .owned_related_elements(element)
            .into_iter()
            .map(|child| id_of(resolved, child))
            .collect();
        canonical.implied = implied.contains(&id)
            || canonical
                .properties
                .get("isImplied")
                .and_then(Value::as_bool)
                .unwrap_or(false);

        if let Some((file, line, column)) = resolved.declaration_position(element) {
            let extent = resolved.member_extent(element);
            canonical.source_span = Some(CanonicalSourceSpan {
                file: file.to_string(),
                start: extent.map(|(_, span)| span.start as usize),
                end: extent.map(|(_, span)| span.end as usize),
                line: Some(line),
                column: Some(column),
            });
        } else if let Some((unit, span)) = resolved.member_extent(element) {
            canonical.source_span = Some(CanonicalSourceSpan {
                file: unit_files.get(unit).cloned().unwrap_or_default(),
                start: Some(span.start as usize),
                end: Some(span.end as usize),
                line: None,
                column: None,
            });
        }
        canonical.synthetic = canonical.source_span.is_none();

        if user_ids.contains(&id) {
            if let Some(metaclass_spec) = model.metamodel.get(&metaclass) {
                let properties: Vec<CanonicalPropertySpec> =
                    metaclass_spec.properties.values().cloned().collect();
                for property in properties {
                    if !property.derived {
                        continue;
                    }
                    let status = semantic_status(&metaclass, &property.name);
                    let value = match resolved.derived(element, &property.name) {
                        Derived::Value(value) => Some(derived_value(resolved, value)),
                        Derived::NotComputed | Derived::NotDeclared => None,
                    };
                    canonical
                        .derived_properties
                        .insert(property.name, CanonicalDerivedFact { status, value });
                }
            }
        }

        let mut full_json: Map<String, Value> = canonical
            .properties
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        for (property, fact) in &canonical.derived_properties {
            if let Some(value) = &fact.value {
                full_json.insert(property.clone(), value.clone());
            }
        }
        full_json.insert("@id".into(), json!(id));
        full_json.insert("@type".into(), json!(metaclass));
        full_json.insert("elementId".into(), json!(canonical.id));
        canonical.full_json = full_json;
        canonical.refresh_full_json();
        model.elements.insert(canonical.id.clone(), canonical);
    }

    for (relationship, owner) in owner_by_relationship {
        if let Some(element) = model.elements.get_mut(&relationship) {
            if element.owner.is_none() {
                element.owner = Some(owner);
                element.refresh_full_json();
            }
        }
    }
    preserve_textual_conjugation(&mut model, parsed_units);
    model
}

fn preserve_textual_conjugation(
    model: &mut CanonicalModel,
    parsed_units: &BTreeMap<String, SourceUnit>,
) {
    let mut conjugated: BTreeSet<(String, usize, usize)> = BTreeSet::new();
    for (file, unit) in parsed_units {
        collect_conjugated_usage_spans(file, &unit.members, &mut conjugated);
    }
    for element in model.elements.values_mut() {
        let Some(span) = &element.source_span else {
            continue;
        };
        if !span
            .start
            .zip(span.end)
            .is_some_and(|(start, end)| conjugated.contains(&(span.file.clone(), start, end)))
        {
            continue;
        }
        element.derived_properties.insert(
            "isConjugated".into(),
            CanonicalDerivedFact {
                status: CanonicalDerivedStatus::Exact,
                value: Some(json!(true)),
            },
        );
        element.refresh_full_json();
    }
}

fn collect_conjugated_usage_spans(
    file: &str,
    members: &[Member],
    spans: &mut BTreeSet<(String, usize, usize)>,
) {
    for member in members {
        let process_usage = |usage: &Usage, spans: &mut BTreeSet<_>| {
            if usage
                .declaration
                .specializations
                .iter()
                .any(|specialization| {
                    matches!(
                        specialization,
                        FeatureSpecialization::TypedBy(types)
                            if types.iter().any(|type_ref| type_ref.is_conjugated)
                    )
                })
            {
                spans.insert((
                    file.to_string(),
                    member.span.start as usize,
                    member.span.end as usize,
                ));
            }
            if let Some(body) = &usage.body {
                collect_conjugated_usage_spans(file, body, spans);
            }
        };
        match &member.kind {
            MemberKind::Package(package) => {
                if let Some(body) = &package.body {
                    collect_conjugated_usage_spans(file, body, spans);
                }
            }
            MemberKind::Definition(definition) => {
                if let Some(body) = &definition.body {
                    collect_conjugated_usage_spans(file, body, spans);
                }
            }
            MemberKind::Usage(usage)
            | MemberKind::Subject(usage)
            | MemberKind::Actor(usage)
            | MemberKind::Stakeholder(usage)
            | MemberKind::Objective(usage)
            | MemberKind::FramedConcern(usage)
            | MemberKind::Render(usage)
            | MemberKind::Return(usage) => process_usage(usage, spans),
            MemberKind::RequirementConstraint { usage, .. } => process_usage(usage, spans),
            MemberKind::RequirementVerification(usage) => process_usage(usage, spans),
            MemberKind::StateSubaction {
                action: Some(usage),
                ..
            } => process_usage(usage, spans),
            _ => {}
        }
    }
}

pub fn from_full_json(full: &Value) -> CanonicalModel {
    let mut model = CanonicalModel::from_full_json(full);
    model.metamodel = canonical_metamodel();
    model
}

pub fn from_full_json_str_light(json: &str) -> Result<CanonicalModel, String> {
    let mut model = CanonicalModel::from_full_json_str_light(json)
        .map_err(|error| format!("Failed to parse full JSON: {error}"))?;
    model.metamodel = canonical_metamodel();
    Ok(model)
}

pub(crate) fn set_diagnostics(model: &mut CanonicalModel, diagnostics: &[DiagnosticItem]) {
    model.diagnostics = diagnostics
        .iter()
        .map(|diagnostic| CanonicalDiagnostic {
            severity: format!("{:?}", diagnostic.severity).to_ascii_lowercase(),
            message: diagnostic.message.clone(),
            rule_id: diagnostic
                .rule
                .clone()
                .or_else(|| diagnostic_rule(&diagnostic.message)),
            requirement_id: diagnostic
                .rule
                .as_ref()
                .map(|rule| format!("part2a-8.4:{rule}")),
            element_id: model
                .elements
                .values()
                .find(|element| {
                    element.source_span.as_ref().is_some_and(|span| {
                        span.file == diagnostic.span.file
                            && span
                                .start
                                .is_some_and(|start| start <= diagnostic.span.start)
                            && span.end.is_some_and(|end| end >= diagnostic.span.end)
                    })
                })
                .map(|element| element.id.clone()),
            property: None,
            expected: diagnostic
                .rule
                .as_ref()
                .map(|rule| format!("semantic rule `{rule}` must hold")),
            source_span: Some(CanonicalSourceSpan {
                file: diagnostic.span.file.clone(),
                start: Some(diagnostic.span.start),
                end: Some(diagnostic.span.end),
                line: None,
                column: None,
            }),
        })
        .collect();
}

fn diagnostic_rule(message: &str) -> Option<String> {
    let rule = if message.starts_with("ambiguous reference ") {
        "reference-ambiguous"
    } else if message.starts_with("alias target ") {
        "alias-unresolved"
    } else if message.starts_with("unresolved reference ") {
        "reference-unresolved"
    } else if message.starts_with("circular namespace import:") {
        "import-cycle"
    } else if message.starts_with("unexpected character ")
        || message.starts_with("unterminated ")
        || message.starts_with("invalid escape ")
        || message.starts_with("expected ")
        || message.starts_with("missing ")
    {
        "syntax-error"
    } else {
        return None;
    };
    Some(rule.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABSTRACT_PHASE1_EVIDENCE: &str =
        include_str!("../../../tools/omg-conformance/abstract_phase1_evidence.json");

    fn expected_bounds(multiplicity: Option<&str>) -> (usize, Option<usize>) {
        match multiplicity {
            None => (1, Some(1)),
            Some("0..1") => (0, Some(1)),
            Some("0..*") => (0, None),
            other => panic!("unexpected PDF multiplicity: {other:?}"),
        }
    }

    fn conforming_target(
        metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
        target: &str,
    ) -> Option<String> {
        metamodel.iter().find_map(|(name, spec)| {
            (name == target || spec.ancestors.contains(target)).then(|| name.clone())
        })
    }

    fn nonconforming_target(
        metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
        target: &str,
    ) -> Option<String> {
        metamodel.iter().find_map(|(name, spec)| {
            (name != target && !spec.ancestors.contains(target)).then(|| name.clone())
        })
    }

    fn property_samples(
        metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
        spec: &CanonicalPropertySpec,
    ) -> Option<(Value, Value, Option<String>, Option<Value>)> {
        let count = spec
            .upper
            .unwrap_or(spec.lower.max(1))
            .min(spec.lower.max(1));
        let invalid = |kind: CanonicalPropertyKind, target: &str| match kind {
            CanonicalPropertyKind::Boolean => Some(json!("not-a-boolean")),
            CanonicalPropertyKind::Integer | CanonicalPropertyKind::Number => {
                Some(json!("not-a-number"))
            }
            CanonicalPropertyKind::String | CanonicalPropertyKind::Enumeration => Some(json!(42)),
            CanonicalPropertyKind::Reference => Some(json!({"not": "a reference"})),
            CanonicalPropertyKind::Array if target == "Boolean" => Some(json!(["not-a-boolean"])),
            CanonicalPropertyKind::Array if target == "String" => Some(json!([42])),
            CanonicalPropertyKind::Array
                if matches!(target, "Integer" | "UnlimitedNatural" | "Natural" | "Real") =>
            {
                Some(json!(["not-a-number"]))
            }
            CanonicalPropertyKind::Array if target.ends_with("Kind") => Some(json!([42])),
            CanonicalPropertyKind::Array => Some(json!({"not": "a reference array"})),
            CanonicalPropertyKind::Object | CanonicalPropertyKind::Any => None,
        };
        let target_metaclass = match spec.kind {
            CanonicalPropertyKind::Reference => conforming_target(metamodel, &spec.target),
            CanonicalPropertyKind::Array
                if !matches!(
                    spec.target.as_str(),
                    "Boolean" | "Integer" | "UnlimitedNatural" | "Natural" | "Real" | "String"
                ) && !spec.target.ends_with("Kind") =>
            {
                conforming_target(metamodel, &spec.target)
            }
            _ => None,
        };
        let values = match spec.kind {
            CanonicalPropertyKind::Boolean => (json!(true), json!(false)),
            CanonicalPropertyKind::Integer | CanonicalPropertyKind::Number => (json!(1), json!(2)),
            CanonicalPropertyKind::String => (json!("value"), json!("updated")),
            CanonicalPropertyKind::Enumeration => {
                let values = &spec.enum_values;
                let first = values.first().cloned().unwrap_or_else(|| "value".into());
                let second = values
                    .get(1)
                    .cloned()
                    .or_else(|| values.first().cloned())
                    .unwrap_or_else(|| "value".into());
                (json!(first), json!(second))
            }
            CanonicalPropertyKind::Reference => {
                target_metaclass.as_deref()?;
                (json!({"@id": "target"}), json!({"@id": "target-updated"}))
            }
            CanonicalPropertyKind::Array => {
                let item = match spec.target.as_str() {
                    "Boolean" => json!(true),
                    "Integer" | "UnlimitedNatural" | "Natural" | "Real" => json!(1),
                    "String" => json!("value"),
                    target if target.ends_with("Kind") => json!(spec
                        .enum_values
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "value".into())),
                    _ => json!({"@id": "target"}),
                };
                let updated_item = match spec.target.as_str() {
                    "Boolean" => json!(false),
                    "Integer" | "UnlimitedNatural" | "Natural" | "Real" => json!(2),
                    "String" => json!("updated"),
                    target if target.ends_with("Kind") => json!(spec
                        .enum_values
                        .get(1)
                        .or_else(|| spec.enum_values.first())
                        .cloned()
                        .unwrap_or_else(|| "value".into())),
                    _ => json!({"@id": "target-updated"}),
                };
                (
                    Value::Array(vec![item; count]),
                    Value::Array(vec![updated_item; count]),
                )
            }
            CanonicalPropertyKind::Object => (json!({}), json!({"updated": true})),
            CanonicalPropertyKind::Any => {
                let Some(target) = target_metaclass.as_deref() else {
                    return Some((
                        json!("value"),
                        json!("updated"),
                        None,
                        invalid(spec.kind, &spec.target),
                    ));
                };
                let _ = target;
                (json!({"@id": "target"}), json!({"@id": "target-updated"}))
            }
        };
        Some((
            values.0,
            values.1,
            target_metaclass,
            invalid(spec.kind, &spec.target),
        ))
    }

    #[test]
    fn from_full_json_preserves_unnamed_rows_and_relationships() {
        let full = json!([
            {
                "@id": "owner",
                "@type": "PartDefinition",
                "declaredName": "P",
                "ownedRelationship": [{"@id": "typing"}]
            },
            {
                "@id": "typing",
                "@type": "TypeFeaturing",
                "owner": {"@id": "owner"},
                "featureOfType": {"@id": "synthetic"},
                "featuringType": {"@id": "owner"}
            },
            {
                "@id": "synthetic",
                "@type": "AttributeUsage",
                "owningRelationship": {"@id": "typing"},
                "isImpliedIncluded": true
            }
        ]);
        let model = from_full_json(&full);
        assert_eq!(model.elements.len(), 3);
        assert!(model.elements["synthetic"].name.is_none());
        assert!(model.elements["synthetic"].implied);
        assert_eq!(
            model.elements["typing"]
                .relationship_endpoints
                .get("featureOfType"),
            Some(&vec!["synthetic".to_string()])
        );
    }

    #[test]
    fn schema_covers_every_catalogued_concrete_metaclass_and_editable_property() {
        let metamodel = canonical_metamodel();
        let entries: Vec<_> = property_catalog().collect();
        let expected_metaclasses: BTreeSet<_> = entries
            .iter()
            .map(|entry| entry.metaclass.to_string())
            .collect();
        assert_eq!(
            metamodel.keys().cloned().collect::<BTreeSet<_>>(),
            expected_metaclasses
        );
        for entry in entries {
            let spec = &metamodel[entry.metaclass].properties[entry.property];
            assert_eq!(spec.name, entry.property);
            if !entry.owned {
                assert!(spec.derived);
            }
        }
    }

    #[test]
    fn generic_crud_round_trips_every_editable_property() {
        fn target_metaclass(
            metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
            target: &str,
        ) -> Option<String> {
            metamodel
                .get(target)
                .map(|_| target.to_string())
                .or_else(|| {
                    metamodel.iter().find_map(|(name, spec)| {
                        spec.ancestors.contains(target).then(|| name.clone())
                    })
                })
        }

        fn sample(
            metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
            spec: &CanonicalPropertySpec,
        ) -> Option<(Value, Option<String>)> {
            let scalar = match spec.kind {
                CanonicalPropertyKind::Boolean => json!(true),
                CanonicalPropertyKind::Integer | CanonicalPropertyKind::Number => json!(1),
                CanonicalPropertyKind::String => json!("value"),
                CanonicalPropertyKind::Enumeration => {
                    json!(spec
                        .enum_values
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "value".into()))
                }
                CanonicalPropertyKind::Reference => {
                    let target = target_metaclass(metamodel, &spec.target)?;
                    return Some((json!({"@id": "target"}), Some(target)));
                }
                CanonicalPropertyKind::Array => {
                    let target = if matches!(
                        spec.target.as_str(),
                        "Boolean" | "Integer" | "UnlimitedNatural" | "Natural" | "Real" | "String"
                    ) {
                        None
                    } else {
                        target_metaclass(metamodel, &spec.target)
                    };
                    let item = match spec.target.as_str() {
                        "Boolean" => json!(true),
                        "Integer" | "UnlimitedNatural" | "Natural" | "Real" => json!(1),
                        "String" => json!("value"),
                        _ => json!({"@id": "target"}),
                    };
                    let count = spec.lower.max(1).min(spec.upper.unwrap_or(1).max(1));
                    return Some((Value::Array(vec![item; count]), target));
                }
                CanonicalPropertyKind::Object => json!({}),
                CanonicalPropertyKind::Any => {
                    let target = target_metaclass(metamodel, &spec.target);
                    if target.is_some() {
                        return Some((json!({"@id": "target"}), target));
                    }
                    json!("value")
                }
            };
            Some((scalar, None))
        }

        let metamodel = canonical_metamodel();
        let mut exercised = 0;
        for (metaclass, metaclass_spec) in &metamodel {
            for spec in metaclass_spec
                .properties
                .values()
                .filter(|spec| !spec.derived)
            {
                let Some((value, target_metaclass)) = sample(&metamodel, spec) else {
                    continue;
                };
                let value = if spec.name == "elementId" {
                    json!("source")
                } else {
                    value
                };
                let mut source_spec = CanonicalMetaclassSpec::default();
                source_spec
                    .properties
                    .insert(spec.name.clone(), spec.clone());
                let mut model = CanonicalModel {
                    metamodel: BTreeMap::from([(metaclass.clone(), source_spec)]),
                    ..CanonicalModel::default()
                };
                if let Some(target_metaclass) = target_metaclass {
                    model.metamodel.entry(target_metaclass.clone()).or_default();
                    model
                        .create(CanonicalElement::new("target", target_metaclass))
                        .unwrap();
                }
                let mut source = CanonicalElement::new("source", metaclass.clone());
                source.properties.insert(spec.name.clone(), value.clone());
                model.create(source).unwrap_or_else(|error| {
                    panic!(
                        "{metaclass}.{} ({:?}, ids={:?}): {error}",
                        spec.name,
                        spec.kind,
                        model.elements.keys().collect::<Vec<_>>()
                    )
                });
                assert_eq!(
                    model.read("source").unwrap().properties.get(&spec.name),
                    Some(&value)
                );
                model.delete("source").expect("delete source");
                assert!(model.read("source").is_none());
                exercised += 1;
            }
        }
        assert!(
            exercised > 200,
            "expected broad owned-property CRUD evidence"
        );
    }

    #[test]
    fn abstract_phase1_registry_matches_canonical_metamodel() {
        let registry: Value =
            serde_json::from_str(ABSTRACT_PHASE1_EVIDENCE).expect("valid abstract registry JSON");
        let entries = registry["entries"]
            .as_array()
            .expect("abstract registry entries");
        assert_eq!(
            entries.len(),
            registry["entry_count"].as_u64().unwrap() as usize
        );
        assert_eq!(entries.len(), 422);

        let metamodel = canonical_metamodel();
        for entry in entries {
            let details = &entry["details"];
            match entry["requirement_type"].as_str().unwrap() {
                "concrete-metaclass" => {
                    let name = details["metaclass"].as_str().unwrap();
                    assert!(
                        metamodel.contains_key(name),
                        "canonical concrete metaclass missing: {name}"
                    );
                }
                "inheritance-rule" => {
                    let metaclass = details["metaclass"].as_str().unwrap();
                    let superclass = details["superclass"].as_str().unwrap();
                    assert!(
                        sysmlv2_model::json::metaclass_conforms(metaclass, superclass),
                        "{metaclass} must conform to {superclass}"
                    );
                    let unrelated = metamodel.keys().find(|candidate| {
                        *candidate != metaclass
                            && !sysmlv2_model::json::metaclass_conforms(candidate, superclass)
                    });
                    assert!(
                        unrelated.is_some(),
                        "{metaclass} conformant and non-conformant cases must remain distinct"
                    );
                }
                "metaclass-property" | "metaclass-relationship" => {
                    let owner = details["owner"].as_str().unwrap();
                    let name = details["property"].as_str().unwrap();
                    let descriptor = metamodel::property(owner, name)
                        .unwrap_or_else(|| panic!("canonical property missing: {owner}.{name}"));
                    let requested = descriptor.requested;
                    assert_eq!(requested.declaring_metaclass, owner, "{owner}.{name}");
                    assert_eq!(requested.name, name, "{owner}.{name}");
                    assert_eq!(
                        requested.target,
                        details["property_type"].as_str().unwrap(),
                        "{owner}.{name} target"
                    );
                    assert_eq!(
                        requested.derived,
                        details["derived"].as_bool().unwrap(),
                        "{owner}.{name} derivation"
                    );
                    assert_eq!(
                        (requested.lower, requested.upper),
                        expected_bounds(details["multiplicity"].as_str()),
                        "{owner}.{name} multiplicity"
                    );
                    assert_eq!(
                        requested.ordered,
                        details["qualifiers"]
                            .as_str()
                            .unwrap()
                            .split(',')
                            .any(|part| part.trim().trim_matches(['{', '}']) == "ordered"),
                        "{owner}.{name} ordering"
                    );
                    assert!(
                        metamodel.values().any(|class| {
                            class.properties.get(name).is_some_and(|property| {
                                property.id == requested.id
                                    && property.declaring_metaclass == owner
                                    && property.derived == requested.derived
                            })
                        }),
                        "canonical concrete schema omitted {owner}.{name}"
                    );
                    let target = details["property_type"].as_str().unwrap();
                    if sysmlv2_model::metaclass_name(target).is_some() {
                        let conforming = conforming_target(&metamodel, target)
                            .unwrap_or_else(|| panic!("no concrete target for {target}"));
                        assert!(sysmlv2_model::json::metaclass_conforms(&conforming, target));
                        if let Some(wrong) = nonconforming_target(&metamodel, target) {
                            assert!(!sysmlv2_model::json::metaclass_conforms(&wrong, target));
                        }
                    }
                }
                other => panic!("unexpected structural evidence type: {other}"),
            }
        }
    }

    #[test]
    fn abstract_phase1_crud_enforces_every_property_invariant() {
        let registry: Value =
            serde_json::from_str(ABSTRACT_PHASE1_EVIDENCE).expect("valid abstract registry JSON");
        let canonical = canonical_metamodel();
        let mut exercised = 0;
        for entry in registry["entries"].as_array().unwrap() {
            if !matches!(
                entry["requirement_type"].as_str(),
                Some("metaclass-property" | "metaclass-relationship")
            ) {
                continue;
            }
            let owner = entry["details"]["owner"].as_str().unwrap();
            let property = entry["details"]["property"].as_str().unwrap();
            let (concrete, canonical_spec) = canonical
                .iter()
                .find(|(_, class)| {
                    class.properties.get(property).is_some_and(|spec| {
                        spec.declaring_metaclass == owner && spec.name == property
                    })
                })
                .unwrap_or_else(|| panic!("missing concrete projection for {owner}.{property}"));
            let spec = canonical_spec.properties[property].clone();
            let mut source_spec = CanonicalMetaclassSpec::default();
            source_spec
                .properties
                .insert(property.to_string(), spec.clone());
            let mut model = CanonicalModel {
                metamodel: BTreeMap::from([(concrete.clone(), source_spec)]),
                ..CanonicalModel::default()
            };
            if spec.derived {
                let (derived_value, _, target_metaclass, _) = property_samples(&canonical, &spec)
                    .unwrap_or_else(|| panic!("no derived read sample for {owner}.{property}"));
                if let Some(target) = target_metaclass {
                    model.metamodel.entry(target.clone()).or_default();
                    model
                        .elements
                        .insert("target".into(), CanonicalElement::new("target", target));
                }
                model
                    .create(CanonicalElement::new("source", concrete))
                    .unwrap();
                let derived = CanonicalDerivedFact {
                    status: CanonicalDerivedStatus::Exact,
                    value: Some(derived_value.clone()),
                };
                model
                    .elements
                    .get_mut("source")
                    .unwrap()
                    .derived_properties
                    .insert(property.to_string(), derived.clone());
                model
                    .elements
                    .get_mut("source")
                    .unwrap()
                    .refresh_full_json();
                assert_eq!(
                    model.read("source").unwrap().derived_properties[property],
                    derived
                );
                assert_eq!(
                    model.read("source").unwrap().full_json[property],
                    derived_value
                );
                assert_eq!(
                    model
                        .update_property("source", property, json!([]))
                        .unwrap_err()
                        .code,
                    "derived-property"
                );
                assert_eq!(
                    model.delete_property("source", property).unwrap_err().code,
                    "derived-property"
                );
                let mut authored = CanonicalElement::new("authored-derived", concrete);
                authored.properties.insert(property.into(), json!([]));
                assert_eq!(model.create(authored).unwrap_err().code, "derived-property");
            } else {
                let (initial, updated, target_metaclass, invalid) =
                    property_samples(&canonical, &spec)
                        .unwrap_or_else(|| panic!("no sample for {owner}.{property}"));
                if let Some(target) = &target_metaclass {
                    model.metamodel.entry(target.clone()).or_default();
                    for id in ["target", "target-updated"] {
                        model
                            .elements
                            .insert(id.into(), CanonicalElement::new(id, target.clone()));
                    }
                }
                let mut source = CanonicalElement::new("source", concrete);
                source.properties.insert(property.into(), initial.clone());
                model
                    .create(source)
                    .unwrap_or_else(|error| panic!("{owner}.{property} create failed: {error}"));
                assert_eq!(model.read("source").unwrap().properties[property], initial);
                model
                    .update_property("source", property, updated.clone())
                    .unwrap_or_else(|error| panic!("{owner}.{property} update failed: {error}"));
                assert_eq!(model.read("source").unwrap().properties[property], updated);
                assert_eq!(model.read("source").unwrap().full_json[property], updated);
                if let Some(invalid) = invalid {
                    let error = model
                        .update_property("source", property, invalid)
                        .unwrap_err();
                    assert!(
                        matches!(
                            error.code,
                            "property-type" | "property-cardinality" | "property-not-unique"
                        ),
                        "{owner}.{property}: unexpected invalid-value error {error}"
                    );
                    assert_eq!(model.read("source").unwrap().properties[property], updated);
                }
                model
                    .delete_property("source", property)
                    .unwrap_or_else(|error| {
                        assert_eq!(
                            error.code, "required-property",
                            "{owner}.{property} unexpected delete error {error}"
                        );
                    });
                if spec.default_json.is_some() {
                    assert_eq!(
                        model.read("source").unwrap().properties.get(property),
                        spec.default_json.as_ref()
                    );
                }
                model.delete("source").unwrap();
                assert!(model.read("source").is_none());
            }
            exercised += 1;
        }
        assert_eq!(exercised, 217);
    }

    #[test]
    fn abstract_phase1_creates_updates_deletes_every_concrete_metaclass() {
        let registry: Value =
            serde_json::from_str(ABSTRACT_PHASE1_EVIDENCE).expect("valid abstract registry JSON");
        let canonical = canonical_metamodel();
        let metaclasses: BTreeSet<_> = registry["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["requirement_type"] == "concrete-metaclass")
            .map(|entry| entry["details"]["metaclass"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(metaclasses.len(), 89);
        let mut model = CanonicalModel {
            metamodel: metaclasses
                .iter()
                .map(|name| (name.clone(), CanonicalMetaclassSpec::default()))
                .collect(),
            ..CanonicalModel::default()
        };
        for metaclass in &metaclasses {
            assert!(canonical.contains_key(metaclass), "{metaclass}");
            let id = format!("phase1-{metaclass}");
            model.create(CanonicalElement::new(&id, metaclass)).unwrap();
            model
                .update(&id, |element| {
                    element.name = Some("updated".into());
                })
                .unwrap();
            assert_eq!(model.read(&id).unwrap().name.as_deref(), Some("updated"));
            model.delete(&id).unwrap();
            assert!(model.read(&id).is_none());
        }
        assert_eq!(
            model
                .create(CanonicalElement::new("unknown", "NotAMetaclass"))
                .unwrap_err()
                .code,
            "unknown-metaclass"
        );
    }
}

use super::{run_with_large_stack, KERML_KPAR_METAMODEL, SYSML_KPAR_METAMODEL};
use crate::{canonical, prepared_standard_library};
use roxmltree::{Document, Node};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use sysmlv2_model::full::{resolved_compact_to_full_json_text, EmissionPolicy, TextLayout};
use sysmlv2_model::json::{library_to_compact_json_with_units, ClosurePolicy, ResolvedModel};
use sysmlv2_model::model::Model;
use syssur_model::{
    CanonicalMetaclassSpec, CanonicalModel, CanonicalPropertyKind, CanonicalPropertySpec,
};
use uuid::Uuid;

const XMI_NS: &str = "http://www.omg.org/spec/XMI/20131001";
const XMI_LEGACY_NS: &str = "http://www.omg.org/XMI";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

fn is_full(value: &Value, metamodel: &BTreeMap<String, CanonicalMetaclassSpec>) -> bool {
    value.as_array().is_some_and(|rows| {
        !rows.is_empty()
            && rows.iter().all(|row| {
                row.as_object().is_some_and(|object| {
                    object
                        .get("@type")
                        .and_then(Value::as_str)
                        .and_then(|name| metamodel.get(name))
                        .is_some_and(|spec| {
                            spec.properties
                                .keys()
                                .all(|property| object.contains_key(property))
                        })
                })
            })
    })
}

fn reference(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object
            .get("@id")
            .or_else(|| object.get("@ref"))
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
    })
}

fn validate_value(value: &Value, spec: &CanonicalPropertySpec, full: bool) -> Result<(), String> {
    if value.is_null() {
        return if spec.kind == CanonicalPropertyKind::Reference && spec.lower > 0 {
            Err("required reference is null".to_string())
        } else {
            Ok(())
        };
    }
    if spec.kind == CanonicalPropertyKind::Array || value.is_array() {
        let values = value
            .as_array()
            .ok_or_else(|| "expected array".to_string())?;
        if values.len() < spec.lower || spec.upper.is_some_and(|upper| values.len() > upper) {
            return Err(format!(
                "cardinality {} outside {}..{}",
                values.len(),
                spec.lower,
                spec.upper.map_or("*".to_string(), |v| v.to_string())
            ));
        }
        let primitive = matches!(
            spec.target.as_str(),
            "Boolean" | "String" | "Integer" | "Natural" | "UnlimitedNatural" | "Real"
        );
        if values.iter().any(|item| {
            if primitive {
                match spec.target.as_str() {
                    "Boolean" => !item.is_boolean(),
                    "String" => !item.is_string(),
                    _ => !item.is_number(),
                }
            } else {
                !reference(item) || (full && item.get("@ref").is_some())
            }
        }) {
            return Err("array item has invalid schema shape".to_string());
        }
        if spec.unique {
            let unique: BTreeSet<String> = values.iter().map(Value::to_string).collect();
            if unique.len() != values.len() {
                return Err("array is not unique".to_string());
            }
        }
        return Ok(());
    }
    let valid = match spec.kind {
        CanonicalPropertyKind::Boolean => value.is_boolean(),
        CanonicalPropertyKind::Integer => value.is_i64() || value.is_u64(),
        CanonicalPropertyKind::Number => value.is_number(),
        CanonicalPropertyKind::String => value.is_string(),
        CanonicalPropertyKind::Enumeration => value.as_str().is_some_and(|v| {
            spec.enum_values.is_empty() || spec.enum_values.iter().any(|e| e == v)
        }),
        CanonicalPropertyKind::Reference => {
            reference(value) && (!full || value.get("@ref").is_none())
        }
        CanonicalPropertyKind::Object => value.is_object(),
        CanonicalPropertyKind::Any => true,
        CanonicalPropertyKind::Array => unreachable!(),
    };
    valid
        .then_some(())
        .ok_or_else(|| "value has invalid schema shape".to_string())
}

fn validate_as(value: &Value, override_full: Option<bool>) -> Result<CanonicalModel, String> {
    let rows = value
        .as_array()
        .ok_or_else(|| "Interchange JSON must be an element array".to_string())?;
    if rows.is_empty() {
        return Err("Interchange JSON element array is empty".to_string());
    }
    let metamodel = canonical::canonical_metamodel();
    let full = override_full.unwrap_or_else(|| is_full(value, &metamodel));
    let mut ids = BTreeSet::new();
    for (index, row) in rows.iter().enumerate() {
        let object = row
            .as_object()
            .ok_or_else(|| format!("Interchange row {index} is not an object"))?;
        let id = object
            .get("@id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| format!("Interchange row {index} has no @id"))?;
        Uuid::parse_str(id).map_err(|_| format!("Interchange row {index} has non-UUID @id"))?;
        if !ids.insert(id) {
            return Err(format!("Duplicate interchange element id `{id}`"));
        }
        let metaclass = object
            .get("@type")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Element `{id}` has no @type"))?;
        let spec = metamodel
            .get(metaclass)
            .ok_or_else(|| format!("Element `{id}` has unknown metaclass `{metaclass}`"))?;
        for (property, item) in object {
            if matches!(property.as_str(), "@id" | "@type" | "isImplied") {
                continue;
            }
            let property_spec = spec
                .properties
                .get(property)
                .ok_or_else(|| format!("Element `{id}` has undeclared property `{property}`"))?;
            validate_value(item, property_spec, full)
                .map_err(|error| format!("Element `{id}` property `{property}`: {error}"))?;
        }
        if full {
            for (property, property_spec) in &spec.properties {
                let item = object
                    .get(property)
                    .ok_or_else(|| format!("Full JSON element `{id}` is missing `{property}`"))?;
                if property_spec.kind == CanonicalPropertyKind::Reference
                    && property_spec.lower > 0
                    && item.is_null()
                {
                    return Err(format!(
                        "Full JSON element `{id}` has null required reference `{property}`"
                    ));
                }
            }
        }
    }
    Ok(canonical::from_full_json(value))
}

pub fn validate_interchange_json(value: &Value) -> Result<CanonicalModel, String> {
    validate_as(value, None)
}

pub fn validate_compact_interchange_json(value: &Value) -> Result<CanonicalModel, String> {
    validate_as(value, Some(false))
}

pub fn validate_full_interchange_json(value: &Value) -> Result<CanonicalModel, String> {
    validate_as(value, Some(true))
}

pub fn canonical_to_interchange_json(model: &CanonicalModel, full: bool) -> Result<Value, String> {
    let mut rows = Vec::with_capacity(model.elements.len());
    for element in model.elements.values() {
        let spec = model
            .metamodel
            .get(&element.metaclass)
            .ok_or_else(|| format!("Unknown metaclass {}", element.metaclass))?;
        let mut row = Map::new();
        row.insert("@id".into(), Value::String(element.id.clone()));
        row.insert("@type".into(), Value::String(element.metaclass.clone()));
        for (property, value) in element.full_json_map().iter() {
            if matches!(property.as_str(), "@id" | "@type" | "isImplied") {
                continue;
            }
            let property_spec = spec.properties.get(property).ok_or_else(|| {
                format!(
                    "{}.{} is not declared by the normative schema",
                    element.metaclass, property
                )
            })?;
            if full || !property_spec.derived {
                row.insert(property.clone(), value.clone());
            }
        }
        if full && spec.properties.contains_key("isImplied") {
            row.insert("isImplied".into(), Value::Bool(element.implied));
        }
        rows.push(Value::Object(row));
    }
    let value = Value::Array(rows);
    if full {
        validate_full_interchange_json(&value)?;
    } else {
        validate_compact_interchange_json(&value)?;
    }
    Ok(value)
}

pub fn compact_json_for_lift(value: &Value) -> Result<Value, String> {
    let canonical = validate_interchange_json(value)?;
    if !is_full(value, &canonical.metamodel) {
        return Ok(value.clone());
    }
    canonical_to_interchange_json(&canonical, false)
}

pub fn canonical_standard_library() -> Result<CanonicalModel, String> {
    run_with_large_stack(|| {
        let json = {
            let mut model = Model::new();
            prepared_standard_library()
                .clone()
                .install(&mut model)
                .map_err(|error| format!("Failed to install standard library: {error}"))?;
            let (compact, _units) = library_to_compact_json_with_units(&model);
            let resolved = ResolvedModel::build(&model);
            let policy = EmissionPolicy {
                closures: ClosurePolicy::Closure {
                    include_implied: true,
                },
                ..EmissionPolicy::default()
            };
            resolved_compact_to_full_json_text(
                resolved,
                &model,
                compact,
                policy,
                TextLayout::Compact,
            )
            .map_err(|error| format!("Failed to emit standard library: {error}"))?
        };
        canonical::from_full_json_str_light(&json)
    })
}

pub fn canonical_metamodel_schema() -> BTreeMap<String, CanonicalMetaclassSpec> {
    canonical::canonical_metamodel()
}

pub fn validate_normative_library_uuids(
    model: &CanonicalModel,
    is_kerml: bool,
) -> Result<usize, String> {
    let by_name: BTreeMap<String, BTreeSet<String>> = model
        .elements
        .values()
        .filter_map(|element| {
            element
                .qualified_name
                .as_ref()
                .map(|name| (name.clone(), element.id.clone()))
        })
        .fold(BTreeMap::new(), |mut out, (name, id)| {
            out.entry(name).or_default().insert(id);
            out
        });
    let mut checked = 0;
    for (name, ids) in by_name {
        let expected = super::normative_library_uuid(&name, is_kerml);
        let alternate = super::normative_library_uuid(&name, !is_kerml);
        if !ids.contains(&expected) && !ids.contains(&alternate) {
            return Err(format!(
                "Normative UUID drift for `{name}`: expected {expected} or {alternate}, got {ids:?}"
            ));
        }
        checked += 1;
    }
    Ok(checked)
}

fn normalized(model: &CanonicalModel, value: &Value) -> Value {
    match value {
        Value::Array(values) => {
            let mut out: Vec<_> = values
                .iter()
                .map(|value| normalized(model, value))
                .collect();
            out.sort_by_key(Value::to_string);
            out.dedup();
            Value::Array(out)
        }
        Value::Object(object) => {
            if let Some(id) = object
                .get("@id")
                .or_else(|| object.get("@ref"))
                .and_then(Value::as_str)
            {
                return Value::String(
                    model
                        .elements
                        .get(id)
                        .map(|element| {
                            element
                                .qualified_name
                                .clone()
                                .or_else(|| element.name.clone())
                                .map(|name| format!("{}:{name}", element.metaclass))
                                .unwrap_or_else(|| format!("<{}>", element.metaclass))
                        })
                        .unwrap_or_else(|| id.to_string()),
                );
            }
            Value::Object(
                object
                    .iter()
                    .map(|(key, value)| (key.clone(), normalized(model, value)))
                    .collect(),
            )
        }
        scalar => scalar.clone(),
    }
}

fn relationships_match(
    expected: &syssur_model::CanonicalElement,
    actual: &syssur_model::CanonicalElement,
) -> bool {
    expected.metaclass == actual.metaclass
        && expected
            .relationship_endpoints
            .iter()
            .all(|(property, targets)| {
                actual
                    .relationship_endpoints
                    .get(property)
                    .is_some_and(|actual_targets| {
                        targets.iter().all(|id| actual_targets.contains(id))
                    })
            })
}

pub fn canonical_models_equivalent(
    expected_model: &CanonicalModel,
    actual_model: &CanonicalModel,
) -> Result<usize, String> {
    let mut checked = 0;
    for (id, expected) in &expected_model.elements {
        let actual = if let Some(actual) = actual_model.elements.get(id) {
            actual
        } else if expected.is_relationship() {
            actual_model
                .elements
                .values()
                .find(|actual| relationships_match(expected, actual))
                .ok_or_else(|| format!("Missing semantic relationship `{}`", expected.metaclass))?
        } else {
            return Err(format!("Missing semantic element `{id}`"));
        };
        if expected.metaclass != actual.metaclass
            || expected.name != actual.name
            || expected
                .qualified_name
                .as_ref()
                .is_some_and(|name| actual.qualified_name.as_ref() != Some(name))
        {
            return Err(format!("Element `{id}` identity differs"));
        }
        let expected_json = expected.full_json_map();
        let actual_json = actual.full_json_map();
        for (property, expected_value) in expected_json.iter() {
            if matches!(
                property.as_str(),
                "@id" | "@type" | "elementId" | "owner" | "owningRelationship"
            ) {
                continue;
            }
            if property == "ownedRelationship" {
                let actual_owned: Vec<_> = actual_json
                    .get(property)
                    .into_iter()
                    .flat_map(reference_ids)
                    .filter_map(|id| actual_model.elements.get(&id))
                    .collect();
                for relationship_id in reference_ids(expected_value) {
                    let Some(expected_relationship) = expected_model.elements.get(&relationship_id)
                    else {
                        continue;
                    };
                    if !actual_owned.iter().any(|relationship| {
                        relationships_match(expected_relationship, relationship)
                    }) {
                        return Err(format!(
                            "Element `{id}` misses owned relationship {}",
                            expected_relationship.metaclass
                        ));
                    }
                }
                continue;
            }
            let Some(actual_value) = actual_json.get(property) else {
                if expected_value.is_null()
                    || expected_value == &Value::Bool(false)
                    || expected_value.as_array().is_some_and(Vec::is_empty)
                {
                    continue;
                }
                return Err(format!("Element `{id}` is missing property `{property}`"));
            };
            if normalized(expected_model, expected_value) != normalized(actual_model, actual_value)
            {
                return Err(format!(
                    "Element `{id}` property `{property}` differs semantically"
                ));
            }
        }
        checked += 1;
    }
    Ok(checked)
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\r', "&#xD;")
        .replace('\n', "&#xA;")
        .replace('\t', "&#x9;")
}

pub(crate) fn reference_ids(value: &Value) -> Vec<String> {
    match value {
        Value::Object(object) => object
            .get("@id")
            .or_else(|| object.get("@ref"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .into_iter()
            .collect(),
        Value::Array(items) => items.iter().flat_map(reference_ids).collect(),
        _ => Vec::new(),
    }
}

fn emit_xmi(
    row: &Map<String, Value>,
    rows: &BTreeMap<String, &Map<String, Value>>,
    metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
    visited: &mut BTreeSet<String>,
    contained: Option<&str>,
    depth: usize,
    out: &mut String,
) -> Result<(), String> {
    let id = row
        .get("@id")
        .and_then(Value::as_str)
        .ok_or_else(|| "XMI row has no @id".to_string())?;
    if !visited.insert(id.to_string()) {
        return Err(format!("XMI ownership cycle at `{id}`"));
    }
    let metaclass = row
        .get("@type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("XMI row `{id}` has no @type"))?;
    let indent = "  ".repeat(depth);
    let tag = contained
        .map(str::to_string)
        .unwrap_or_else(|| format!("sysml:{metaclass}"));
    out.push_str(&format!(
        "{indent}<{tag} xmi:id=\"{}\" elementId=\"{}\"",
        xml_escape(id),
        xml_escape(id)
    ));
    if contained.is_some() {
        out.push_str(&format!(" xsi:type=\"sysml:{metaclass}\""));
    }
    let mut children = Vec::new();
    for (property, value) in row {
        if matches!(
            property.as_str(),
            "@id"
                | "@type"
                | "elementId"
                | "owner"
                | "owningRelationship"
                | "ownedRelationship"
                | "ownedRelatedElement"
        ) {
            continue;
        }
        match value {
            Value::String(text) => out.push_str(&format!(" {property}=\"{}\"", xml_escape(text))),
            Value::Bool(value) => out.push_str(&format!(" {property}=\"{value}\"")),
            Value::Number(value) => out.push_str(&format!(" {property}=\"{value}\"")),
            Value::Null => {}
            _ => children.push((property, value)),
        }
    }
    let owned_relationships = row
        .get("ownedRelationship")
        .into_iter()
        .flat_map(reference_ids);
    let owned_related = row
        .get("ownedRelatedElement")
        .into_iter()
        .flat_map(reference_ids);
    let owned_relationships: Vec<_> = owned_relationships.collect();
    let owned_related: Vec<_> = owned_related.collect();
    if children.is_empty() && owned_relationships.is_empty() && owned_related.is_empty() {
        out.push_str("/>\n");
        return Ok(());
    }
    out.push_str(">\n");
    for relationship in owned_relationships {
        if let Some(child) = rows.get(&relationship) {
            emit_xmi(
                child,
                rows,
                metamodel,
                visited,
                Some("ownedRelationship"),
                depth + 1,
                out,
            )?;
        }
    }
    for related in owned_related {
        if let Some(child) = rows.get(&related) {
            emit_xmi(
                child,
                rows,
                metamodel,
                visited,
                Some("ownedRelatedElement"),
                depth + 1,
                out,
            )?;
        }
    }
    for (property, value) in children {
        let property_spec = metamodel
            .get(metaclass)
            .and_then(|spec| spec.properties.get(property));
        let targets = reference_ids(value);
        if !targets.is_empty() {
            for target in targets {
                out.push_str(&format!(
                    "{indent}  <{property} href=\"#{}\"/>\n",
                    xml_escape(&target)
                ));
            }
            continue;
        }
        let values = match value {
            Value::Array(values) => values.as_slice(),
            scalar => std::slice::from_ref(scalar),
        };
        for scalar in values {
            if let Some(text) = xml_scalar_text(scalar, property_spec) {
                out.push_str(&format!(
                    "{indent}  <{property}>{}</{property}>\n",
                    xml_escape(&text)
                ));
            }
        }
    }
    out.push_str(&format!("{indent}</{tag}>\n"));
    Ok(())
}

fn primitive_kind_for_target(target: &str) -> Option<CanonicalPropertyKind> {
    match target {
        "Boolean" => Some(CanonicalPropertyKind::Boolean),
        "Integer" | "UnlimitedNatural" | "Natural" | "Real" => Some(CanonicalPropertyKind::Number),
        "String" => Some(CanonicalPropertyKind::String),
        value if value.ends_with("Kind") => Some(CanonicalPropertyKind::Enumeration),
        _ => None,
    }
}

fn xml_scalar_text(value: &Value, spec: Option<&CanonicalPropertySpec>) -> Option<String> {
    let kind = spec.map(|item| {
        if item.kind == CanonicalPropertyKind::Array {
            primitive_kind_for_target(&item.target).unwrap_or(CanonicalPropertyKind::Array)
        } else {
            item.kind
        }
    });
    match value {
        Value::String(value)
            if !matches!(
                kind,
                Some(CanonicalPropertyKind::Reference | CanonicalPropertyKind::Array)
            ) =>
        {
            Some(value.clone())
        }
        Value::Bool(value)
            if !matches!(
                kind,
                Some(CanonicalPropertyKind::Reference | CanonicalPropertyKind::Array)
            ) =>
        {
            Some(value.to_string())
        }
        Value::Number(value)
            if !matches!(
                kind,
                Some(CanonicalPropertyKind::Reference | CanonicalPropertyKind::Array)
            ) =>
        {
            Some(value.to_string())
        }
        Value::Null => None,
        _ => None,
    }
}

pub fn export_xmi_from_canonical(canonical: &CanonicalModel) -> Result<String, String> {
    export_xmi_from_canonical_for_metamodel(canonical, SYSML_KPAR_METAMODEL)
}

pub(crate) fn export_xmi_from_canonical_for_metamodel(
    canonical: &CanonicalModel,
    metamodel_uri: &str,
) -> Result<String, String> {
    if metamodel_uri != SYSML_KPAR_METAMODEL && metamodel_uri != KERML_KPAR_METAMODEL {
        return Err(format!("Unsupported XMI metamodel `{metamodel_uri}`"));
    }
    let rows: BTreeMap<String, &Map<String, Value>> = canonical
        .elements
        .iter()
        .map(|(id, element)| (id.clone(), &element.full_json))
        .collect();
    let mut owned = BTreeSet::new();
    for element in canonical.elements.values() {
        owned.extend(element.owned_relationships.iter().cloned());
        owned.extend(element.owned_related_elements.iter().cloned());
    }
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xmi:XMI xmi:version=\"2.5.1\" xmlns:xmi=\"{XMI_NS}\" xmlns:xsi=\"{XSI_NS}\" xmlns:sysml=\"{metamodel_uri}\">\n"
    );
    let metamodel = canonical::canonical_metamodel();
    let mut visited = BTreeSet::new();
    for (id, row) in &rows {
        if !owned.contains(id) {
            emit_xmi(row, &rows, &metamodel, &mut visited, None, 1, &mut xml)?;
        }
    }
    for (id, row) in &rows {
        if !visited.contains(id) {
            emit_xmi(row, &rows, &metamodel, &mut visited, None, 1, &mut xml)?;
        }
    }
    xml.push_str("</xmi:XMI>\n");
    import_xmi_canonical(&xml)?;
    Ok(xml)
}

fn xmi_type(node: Node<'_, '_>) -> Option<String> {
    node.attributes()
        .find(|attribute| {
            attribute.name() == "type"
                && attribute
                    .namespace()
                    .is_some_and(|namespace| namespace == XSI_NS)
        })
        .map(|attribute| {
            attribute
                .value()
                .rsplit(':')
                .next()
                .unwrap_or(attribute.value())
                .to_string()
        })
        .or_else(|| {
            node.tag_name()
                .namespace()
                .is_some_and(|namespace| {
                    namespace == SYSML_KPAR_METAMODEL || namespace == KERML_KPAR_METAMODEL
                })
                .then(|| node.tag_name().name().to_string())
        })
}

fn xmi_id(node: Node<'_, '_>) -> Option<String> {
    node.attribute("elementId").map(str::to_string).or_else(|| {
        node.attributes()
            .find(|attribute| {
                attribute.name() == "id"
                    && attribute
                        .namespace()
                        .is_some_and(|namespace| namespace.contains("XMI"))
            })
            .map(|attribute| attribute.value().to_string())
    })
}

fn xml_scalar(value: &str, spec: &CanonicalPropertySpec) -> Value {
    match spec.kind {
        CanonicalPropertyKind::Boolean => Value::Bool(value == "true"),
        CanonicalPropertyKind::Integer => value
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(value.to_string())),
        CanonicalPropertyKind::Number => value
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(value.to_string())),
        CanonicalPropertyKind::Reference => Value::Object(Map::from_iter([(
            "@id".into(),
            Value::String(fragment(value)),
        )])),
        CanonicalPropertyKind::Array => Value::Array(
            value
                .split_whitespace()
                .map(|item| xml_scalar(item, &array_item_spec(spec)))
                .collect(),
        ),
        _ => Value::String(value.to_string()),
    }
}

fn array_item_spec(spec: &CanonicalPropertySpec) -> CanonicalPropertySpec {
    let kind = primitive_kind_for_target(&spec.target).unwrap_or(CanonicalPropertyKind::Reference);
    CanonicalPropertySpec {
        kind,
        ..spec.clone()
    }
}

fn fragment(value: &str) -> String {
    value
        .rsplit_once('#')
        .map(|(_, id)| id)
        .unwrap_or(value)
        .to_string()
}

fn append(object: &mut Map<String, Value>, property: &str, value: Value, array: bool) {
    match object.get_mut(property) {
        Some(Value::Array(items)) => items.push(value),
        Some(existing) => *existing = Value::Array(vec![existing.take(), value]),
        None => {
            object.insert(
                property.to_string(),
                if array {
                    Value::Array(vec![value])
                } else {
                    value
                },
            );
        }
    }
}

fn parse_xmi_node(
    node: Node<'_, '_>,
    owner: Option<String>,
    rows: &mut BTreeMap<String, Map<String, Value>>,
    metamodel: &BTreeMap<String, CanonicalMetaclassSpec>,
) -> Result<Option<String>, String> {
    let Some(metaclass) = xmi_type(node) else {
        return Ok(None);
    };
    let id = xmi_id(node).ok_or_else(|| "XMI element lacks xmi:id/elementId".to_string())?;
    Uuid::parse_str(&id).map_err(|_| format!("XMI element `{id}` is not a UUID"))?;
    let spec = metamodel
        .get(&metaclass)
        .ok_or_else(|| format!("XMI element `{id}` has unknown metaclass `{metaclass}`"))?;
    if rows.contains_key(&id) {
        return Err(format!("Duplicate XMI element id `{id}`"));
    }
    let mut row = Map::new();
    row.insert("@id".into(), Value::String(id.clone()));
    row.insert("@type".into(), Value::String(metaclass));
    if let Some(owner) = &owner {
        row.insert(
            "owner".into(),
            Value::Object(Map::from_iter([(
                "@id".into(),
                Value::String(owner.clone()),
            )])),
        );
    }
    for attribute in node
        .attributes()
        .filter(|attribute| attribute.namespace().is_none())
    {
        if matches!(attribute.name(), "elementId" | "href") {
            continue;
        }
        if let Some(property) = spec.properties.get(attribute.name()) {
            row.insert(
                attribute.name().to_string(),
                xml_scalar(attribute.value(), property),
            );
        }
    }
    rows.insert(id.clone(), row);
    for child in node.children().filter(Node::is_element) {
        let property = child.tag_name().name();
        if xmi_type(child).is_some() && child.attribute("href").is_none() {
            let child_owner = match property {
                "ownedRelationship" => Some(id.clone()),
                "ownedRelatedElement" => owner.clone(),
                _ => None,
            };
            let child_id = parse_xmi_node(child, child_owner, rows, metamodel)?
                .ok_or_else(|| format!("XMI element `{property}` has no xmi:type"))?;
            if property == "ownedRelatedElement" {
                if let Some(child) = rows.get_mut(&child_id) {
                    child.insert(
                        "owningRelationship".into(),
                        Value::Object(Map::from_iter([("@id".into(), Value::String(id.clone()))])),
                    );
                }
            }
            append(
                rows.get_mut(&id).expect("parent row"),
                property,
                Value::Object(Map::from_iter([("@id".into(), Value::String(child_id))])),
                spec.properties
                    .get(property)
                    .is_some_and(|property| property.kind == CanonicalPropertyKind::Array),
            );
        } else {
            let href = child
                .attribute("href")
                .or_else(|| {
                    child
                        .attributes()
                        .find(|attribute| attribute.name() == "idref")
                        .map(|attribute| attribute.value())
                })
                .map(fragment);
            let value = if let Some(id) = href {
                Value::Object(Map::from_iter([("@id".into(), Value::String(id))]))
            } else if let (Some(text), Some(property_spec)) =
                (child.text(), spec.properties.get(property))
            {
                if property_spec.kind == CanonicalPropertyKind::Array {
                    xml_scalar(text, &array_item_spec(property_spec))
                } else {
                    xml_scalar(text, property_spec)
                }
            } else {
                continue;
            };
            append(
                rows.get_mut(&id).expect("parent row"),
                property,
                value,
                spec.properties
                    .get(property)
                    .is_some_and(|property| property.kind == CanonicalPropertyKind::Array),
            );
        }
    }
    Ok(Some(id))
}

pub fn import_xmi_canonical(xml: &str) -> Result<CanonicalModel, String> {
    let document = Document::parse(xml).map_err(|error| format!("Malformed XMI: {error}"))?;
    let root = document
        .root()
        .first_element_child()
        .ok_or_else(|| "XMI has no root".to_string())?;
    let xmi_namespace = root
        .namespaces()
        .find(|namespace| namespace.name() == Some("xmi"))
        .map(|namespace| namespace.uri());
    if !xmi_namespace.is_some_and(|namespace| namespace == XMI_NS || namespace == XMI_LEGACY_NS) {
        return Err("Unsupported or missing XMI namespace".to_string());
    }
    let roots: Vec<_> = if root.tag_name().name() == "XMI" {
        root.children().filter(Node::is_element).collect()
    } else {
        vec![root]
    };
    let metamodel = canonical::canonical_metamodel();
    let mut rows = BTreeMap::new();
    for root in roots {
        let namespace = root.tag_name().namespace().unwrap_or_default();
        if namespace != SYSML_KPAR_METAMODEL && namespace != KERML_KPAR_METAMODEL {
            return Err(format!("Unsupported XMI metamodel namespace `{namespace}`"));
        }
        parse_xmi_node(root, None, &mut rows, &metamodel)?;
    }
    validate_compact_interchange_json(&Value::Array(
        rows.into_values().map(Value::Object).collect(),
    ))
}

pub fn xmi_to_compact(xml: &str) -> Result<Value, String> {
    let model = import_xmi_canonical(xml)?;
    let mut rows = Vec::new();
    for element in model.elements.values() {
        rows.push(Value::Object(element.full_json_map().into_owned()));
    }
    Ok(Value::Array(rows))
}

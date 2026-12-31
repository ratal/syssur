use crate::ids::Span;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalPropertyKind {
    Boolean,
    Integer,
    Number,
    String,
    Enumeration,
    Reference,
    Array,
    Object,
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalPropertySpec {
    pub id: String,
    pub declaring_metaclass: String,
    pub name: String,
    pub target: String,
    pub kind: CanonicalPropertyKind,
    pub derived: bool,
    pub lower: usize,
    pub upper: Option<usize>,
    pub unique: bool,
    pub ordered: bool,
    #[serde(default)]
    pub enum_values: Vec<String>,
    #[serde(default)]
    pub storage_names: Vec<String>,
    #[serde(default)]
    pub default_json: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalMetaclassSpec {
    #[serde(default)]
    pub properties: BTreeMap<String, CanonicalPropertySpec>,
    #[serde(default)]
    pub ancestors: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalReferenceKind {
    Resolved,
    External,
    Lexical,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalReference {
    pub property: String,
    pub target: String,
    pub kind: CanonicalReferenceKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalDerivedStatus {
    Exact,
    Passthrough,
    NotComputed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalDerivedFact {
    pub status: CanonicalDerivedStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalSourceSpan {
    pub file: String,
    pub start: Option<usize>,
    pub end: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

impl From<&Span> for CanonicalSourceSpan {
    fn from(span: &Span) -> Self {
        Self {
            file: span.file.clone(),
            start: Some(span.start),
            end: Some(span.end),
            line: None,
            column: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalElement {
    pub id: String,
    pub metaclass: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualified_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owning_relationship: Option<String>,
    #[serde(default)]
    pub owned_relationships: Vec<String>,
    #[serde(default)]
    pub owned_related_elements: Vec<String>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub derived_properties: BTreeMap<String, CanonicalDerivedFact>,
    #[serde(default)]
    pub references: Vec<CanonicalReference>,
    #[serde(default)]
    pub relationship_endpoints: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub implied: bool,
    #[serde(default)]
    pub synthetic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_span: Option<CanonicalSourceSpan>,
    #[serde(default)]
    pub full_json: Map<String, Value>,
    #[serde(skip)]
    pub raw_full_json: Option<String>,
}

impl CanonicalElement {
    pub fn new(id: impl Into<String>, metaclass: impl Into<String>) -> Self {
        let id = id.into();
        let metaclass = metaclass.into();
        let mut full_json = Map::new();
        full_json.insert("@id".into(), json!(id));
        full_json.insert("@type".into(), json!(metaclass));
        Self {
            id,
            metaclass,
            name: None,
            qualified_name: None,
            owner: None,
            owning_relationship: None,
            owned_relationships: Vec::new(),
            owned_related_elements: Vec::new(),
            properties: BTreeMap::new(),
            derived_properties: BTreeMap::new(),
            references: Vec::new(),
            relationship_endpoints: BTreeMap::new(),
            implied: false,
            synthetic: true,
            source_span: None,
            full_json,
            raw_full_json: None,
        }
    }

    pub fn is_relationship(&self) -> bool {
        matches!(
            self.metaclass.as_str(),
            "BindingConnector"
                | "Connector"
                | "Annotation"
                | "Specialization"
                | "Conjugation"
                | "PortConjugation"
                | "Disjoining"
                | "FeatureInverting"
                | "Intersecting"
                | "Unioning"
                | "Differencing"
                | "FeatureValue"
        ) || self.metaclass.ends_with("Membership")
            || self.metaclass.ends_with("Import")
            || self.metaclass.ends_with("Subclassification")
            || self.metaclass.ends_with("Specialization")
            || self.metaclass.ends_with("Subsetting")
            || self.metaclass.ends_with("Redefinition")
            || self.metaclass.ends_with("Typing")
            || self.metaclass.ends_with("Featuring")
            || !self.relationship_endpoints.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalSemanticRelationship {
    pub id: String,
    pub metaclass: String,
    pub implied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub targets: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalDiagnostic {
    pub severity: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default)]
    pub source_span: Option<CanonicalSourceSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalInvariantViolation {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    pub message: String,
}

impl fmt::Display for CanonicalInvariantViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalCrudError {
    pub code: &'static str,
    pub message: String,
}

impl fmt::Display for CanonicalCrudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CanonicalCrudError {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalModel {
    #[serde(default)]
    pub elements: BTreeMap<String, CanonicalElement>,
    #[serde(default)]
    pub metamodel: BTreeMap<String, CanonicalMetaclassSpec>,
    #[serde(default)]
    pub diagnostics: Vec<CanonicalDiagnostic>,
}

impl CanonicalModel {
    pub fn is_owned_by(&self, element: &str, owner: &str) -> bool {
        let mut current = self.elements.get(element);
        let mut seen = BTreeSet::new();
        while let Some(candidate) = current {
            let Some(next) = candidate.owner.as_deref() else {
                return false;
            };
            if next == owner {
                return true;
            }
            if !seen.insert(next.to_string()) {
                return false;
            }
            current = self.elements.get(next);
        }
        false
    }

    pub fn is_visible_from(&self, element: &str, scope: &str) -> bool {
        let Some(element) = self.elements.get(element) else {
            return false;
        };
        let visibility = element
            .properties
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("public");
        match visibility {
            "public" => true,
            "private" | "protected" => {
                element.owner.as_deref() == Some(scope)
                    || element
                        .owner
                        .as_deref()
                        .is_some_and(|owner| self.is_owned_by(scope, owner))
            }
            _ => false,
        }
    }

    pub fn semantic_relationships(&self) -> Vec<CanonicalSemanticRelationship> {
        self.elements
            .values()
            .filter_map(|element| {
                if element.metaclass == "BindingConnector" {
                    let mut ends = Vec::new();
                    for membership in &element.owned_relationships {
                        let Some(membership) = self.elements.get(membership) else {
                            continue;
                        };
                        for end_id in &membership.owned_related_elements {
                            let Some(end) = self.elements.get(end_id) else {
                                continue;
                            };
                            for relationship in &end.owned_relationships {
                                let Some(relationship) = self.elements.get(relationship) else {
                                    continue;
                                };
                                if relationship.metaclass == "ReferenceSubsetting" {
                                    ends.extend(
                                        relationship
                                            .relationship_endpoints
                                            .get("referencedFeature")
                                            .into_iter()
                                            .flatten()
                                            .cloned(),
                                    );
                                }
                            }
                        }
                    }
                    if ends.len() >= 2 {
                        ends.sort();
                        ends.dedup();
                    }
                    if !ends.is_empty() {
                        return Some(CanonicalSemanticRelationship {
                            id: element.id.clone(),
                            metaclass: element.metaclass.clone(),
                            implied: element.implied,
                            owner: element.owner.clone(),
                            sources: ends.first().cloned().into_iter().collect(),
                            targets: ends.into_iter().skip(1).collect(),
                        });
                    }
                }
                let (source_property, target_property) = match element.metaclass.as_str() {
                    "Subclassification" => ("subclassifier", "superclassifier"),
                    "FeatureTyping" | "ConjugatedPortTyping" => ("typedFeature", "type"),
                    "Subsetting" => ("subsettingFeature", "subsettedFeature"),
                    "CrossSubsetting" => ("crossingFeature", "crossedFeature"),
                    "Redefinition" => ("redefiningFeature", "redefinedFeature"),
                    "ReferenceSubsetting" => ("referencingFeature", "referencedFeature"),
                    "TypeFeaturing" => ("featureOfType", "featuringType"),
                    "FeatureChaining" => ("feature", "chainingFeature"),
                    "FeatureInverting" => ("featureInverted", "invertingFeature"),
                    "Disjoining" => ("typeDisjoined", "disjoiningType"),
                    "Specialization" => ("specific", "general"),
                    "Conjugation" => ("conjugatedType", "originalType"),
                    "PortConjugation" => ("conjugatedType", "originalPortDefinition"),
                    "Annotation" => ("annotatingElement", "annotatedElement"),
                    "Dependency" => ("client", "supplier"),
                    "Unioning" => ("owner", "unioningType"),
                    "Intersecting" => ("owner", "intersectingType"),
                    "Differencing" => ("owner", "differencingType"),
                    "FeatureValue" => ("owner", "value"),
                    "Membership"
                    | "OwningMembership"
                    | "FeatureMembership"
                    | "EndFeatureMembership"
                    | "ParameterMembership"
                    | "ReturnParameterMembership"
                    | "ResultExpressionMembership"
                    | "VariantMembership" => ("owner", "ownedRelatedElement"),
                    "MembershipImport" => ("owner", "importedMembership"),
                    "NamespaceImport" => ("owner", "importedNamespace"),
                    "BindingConnector" => ("source", "target"),
                    _ if element.metaclass.ends_with("Membership") => {
                        ("owner", "ownedRelatedElement")
                    }
                    _ if element.metaclass.ends_with("Import") => ("owner", "importedMembership"),
                    _ => return None,
                };
                let endpoints = |property: &str| {
                    if property == "owner" {
                        return element.owner.clone().into_iter().collect();
                    }
                    if property == "ownedRelatedElement" {
                        return element.owned_related_elements.clone();
                    }
                    if property == "ownedRelationship" {
                        return element.owned_relationships.clone();
                    }
                    element
                        .relationship_endpoints
                        .get(property)
                        .cloned()
                        .unwrap_or_default()
                };
                let mut sources = endpoints(source_property);
                let mut targets = endpoints(target_property);
                if sources.is_empty() {
                    sources = endpoints("source");
                }
                if targets.is_empty() {
                    targets = endpoints("target");
                }
                if sources.is_empty() {
                    sources = element.owner.clone().into_iter().collect();
                }
                (element.is_relationship() && (!sources.is_empty() || !targets.is_empty())).then(
                    || CanonicalSemanticRelationship {
                        id: element.id.clone(),
                        metaclass: element.metaclass.clone(),
                        implied: element.implied,
                        owner: element.owner.clone(),
                        sources,
                        targets,
                    },
                )
            })
            .collect()
    }

    pub fn register_metaclass(&mut self, metaclass: CanonicalMetaclassSpec, name: &str) {
        self.metamodel.insert(name.to_string(), metaclass);
    }

    pub fn register_property(
        &mut self,
        metaclass: impl Into<String>,
        property: CanonicalPropertySpec,
    ) {
        self.metamodel
            .entry(metaclass.into())
            .or_default()
            .properties
            .insert(property.name.clone(), property);
    }

    pub fn create(&mut self, mut element: CanonicalElement) -> Result<(), CanonicalCrudError> {
        if self.elements.contains_key(&element.id) {
            return Err(CanonicalCrudError {
                code: "duplicate-element-id",
                message: format!("element {} already exists", element.id),
            });
        }
        if !self.metamodel.is_empty() && !self.metamodel.contains_key(&element.metaclass) {
            return Err(CanonicalCrudError {
                code: "unknown-metaclass",
                message: format!("metaclass {} is not registered", element.metaclass),
            });
        }
        if let Some(spec) = self.metamodel.get(&element.metaclass) {
            populate_required_properties(&mut element, spec)?;
        }
        element.references = collect_property_references(&element.properties);
        element.relationship_endpoints = collect_relationship_endpoints(&element.properties);
        element.refresh_full_json();

        let id = element.id.clone();
        self.elements.insert(id.clone(), element);
        if let Some(first) = self.validate().into_iter().next() {
            self.elements.remove(&id);
            return Err(CanonicalCrudError {
                code: "invariant-violation",
                message: first.to_string(),
            });
        }
        Ok(())
    }

    pub fn read(&self, id: &str) -> Option<&CanonicalElement> {
        self.elements.get(id)
    }

    pub fn update(
        &mut self,
        id: &str,
        update: impl FnOnce(&mut CanonicalElement),
    ) -> Result<(), CanonicalCrudError> {
        let Some(previous) = self.elements.get(id).cloned() else {
            return Err(CanonicalCrudError {
                code: "missing-element",
                message: format!("element {id} does not exist"),
            });
        };
        let element = self.elements.get_mut(id).expect("checked above");
        update(element);
        if let Some(spec) = self.metamodel.get(element.metaclass.as_str()) {
            if let Err(error) = populate_required_properties(element, spec) {
                self.elements.insert(id.to_string(), previous);
                return Err(error);
            }
        }
        element.references = collect_property_references(&element.properties);
        element.relationship_endpoints = collect_relationship_endpoints(&element.properties);
        element.refresh_full_json();
        if let Some(first) = self.validate().into_iter().next() {
            self.elements.insert(id.to_string(), previous);
            return Err(CanonicalCrudError {
                code: "invariant-violation",
                message: first.to_string(),
            });
        }
        Ok(())
    }

    pub fn update_property(
        &mut self,
        id: &str,
        property: &str,
        value: Value,
    ) -> Result<(), CanonicalCrudError> {
        let spec = self.property_spec_for(id, property)?;
        if spec.derived {
            return Err(CanonicalCrudError {
                code: "derived-property",
                message: format!("derived property {}.{} is read-only", id, property),
            });
        }
        validate_property_value(id, property, &value, spec)?;
        self.update(id, |element| {
            element
                .properties
                .insert(property.to_string(), value.clone());
        })
    }

    pub fn set_reference(
        &mut self,
        id: &str,
        property: &str,
        target: &str,
    ) -> Result<(), CanonicalCrudError> {
        self.update_property(id, property, json!({"@id": target}))
    }

    pub fn set_references(
        &mut self,
        id: &str,
        property: &str,
        targets: &[&str],
    ) -> Result<(), CanonicalCrudError> {
        self.update_property(
            id,
            property,
            Value::Array(
                targets
                    .iter()
                    .map(|target| json!({"@id": target}))
                    .collect(),
            ),
        )
    }

    pub fn delete_property(&mut self, id: &str, property: &str) -> Result<(), CanonicalCrudError> {
        let spec = self.property_spec_for(id, property)?.clone();
        if spec.derived {
            return Err(CanonicalCrudError {
                code: "derived-property",
                message: format!("derived property {}.{} is read-only", id, property),
            });
        }
        if spec.lower > 0 && spec.default_json.is_none() {
            return Err(CanonicalCrudError {
                code: "required-property",
                message: format!(
                    "property {}.{} is required and has no default",
                    id, property
                ),
            });
        }
        self.update(id, |element| {
            element.properties.remove(property);
        })
    }

    pub fn delete(&mut self, id: &str) -> Result<CanonicalElement, CanonicalCrudError> {
        if !self.elements.contains_key(id) {
            return Err(CanonicalCrudError {
                code: "missing-element",
                message: format!("element {id} does not exist"),
            });
        }
        let removed = self.elements.remove(id).expect("checked above");
        if let Some(first) = self.validate().into_iter().next() {
            self.elements.insert(id.to_string(), removed);
            return Err(CanonicalCrudError {
                code: "invariant-violation",
                message: first.to_string(),
            });
        }
        Ok(removed)
    }

    pub fn delete_cascade(
        &mut self,
        id: &str,
    ) -> Result<Vec<CanonicalElement>, CanonicalCrudError> {
        let mut candidate = self.clone();
        if !candidate.elements.contains_key(id) {
            return Err(CanonicalCrudError {
                code: "missing-element",
                message: format!("element {id} does not exist"),
            });
        }
        let mut remove = BTreeSet::new();
        let mut frontier = vec![id.to_string()];
        while let Some(current) = frontier.pop() {
            if !remove.insert(current.clone()) {
                continue;
            }
            if let Some(element) = candidate.elements.get(&current) {
                frontier.extend(element.owned_relationships.clone());
                frontier.extend(element.owned_related_elements.clone());
                frontier.extend(
                    candidate
                        .elements
                        .iter()
                        .filter(|(_, child)| child.owner.as_deref() == Some(current.as_str()))
                        .map(|(child_id, _)| child_id.clone()),
                );
            }
        }
        for element in candidate.elements.values_mut() {
            element.properties = prune_references(element.properties.clone(), &remove);
            element
                .owned_relationships
                .retain(|target| !remove.contains(target));
            element
                .owned_related_elements
                .retain(|target| !remove.contains(target));
            if element
                .owner
                .as_ref()
                .is_some_and(|target| remove.contains(target))
            {
                element.owner = None;
            }
            if element
                .owning_relationship
                .as_ref()
                .is_some_and(|target| remove.contains(target))
            {
                element.owning_relationship = None;
            }
            element.references = collect_property_references(&element.properties);
            element.relationship_endpoints = collect_relationship_endpoints(&element.properties);
            element.refresh_full_json();
        }
        let mut removed = Vec::new();
        for target in &remove {
            if let Some(element) = candidate.elements.remove(target) {
                removed.push(element);
            }
        }
        *self = candidate.commit_if_valid()?;
        Ok(removed)
    }

    pub fn validate(&self) -> Vec<CanonicalInvariantViolation> {
        let mut violations = Vec::new();
        for (id, element) in &self.elements {
            if id != &element.id {
                violations.push(CanonicalInvariantViolation {
                    code: "element-id-key-mismatch".into(),
                    element_id: Some(id.clone()),
                    property: None,
                    message: format!("map key {id} does not match element id {}", element.id),
                });
            }
            if element.metaclass.is_empty() {
                violations.push(CanonicalInvariantViolation {
                    code: "empty-metaclass".into(),
                    element_id: Some(id.clone()),
                    property: None,
                    message: "metaclass is empty".into(),
                });
            }
            if let Some(spec) = self.metamodel.get(&element.metaclass) {
                for (property, value) in &element.properties {
                    if let Some(property_spec) = spec.properties.get(property) {
                        if let Err(error) =
                            validate_property_value(id, property, value, property_spec)
                        {
                            violations.push(CanonicalInvariantViolation {
                                code: error.code.to_string(),
                                element_id: Some(id.clone()),
                                property: Some(property.clone()),
                                message: error.message,
                            });
                        }
                    } else {
                        violations.push(CanonicalInvariantViolation {
                            code: "unknown-property".into(),
                            element_id: Some(id.clone()),
                            property: Some(property.clone()),
                            message: format!(
                                "{}.{} is not declared by {}",
                                id, property, element.metaclass
                            ),
                        });
                    }
                }
            } else if !self.metamodel.is_empty() {
                violations.push(CanonicalInvariantViolation {
                    code: "unknown-metaclass".into(),
                    element_id: Some(id.clone()),
                    property: None,
                    message: format!("metaclass {} is not registered", element.metaclass),
                });
            }
            check_reference_target(
                id,
                "owner",
                element.owner.as_deref(),
                &self.elements,
                &mut violations,
            );
            check_reference_target(
                id,
                "owningRelationship",
                element.owning_relationship.as_deref(),
                &self.elements,
                &mut violations,
            );
            for relationship in &element.owned_relationships {
                check_reference_target(
                    id,
                    "ownedRelationship",
                    Some(relationship),
                    &self.elements,
                    &mut violations,
                );
                if let Some(target) = self.elements.get(relationship) {
                    if target.owner.as_deref() != Some(id.as_str()) {
                        violations.push(CanonicalInvariantViolation {
                            code: "ownership-not-reciprocal".into(),
                            element_id: Some(id.clone()),
                            property: Some("ownedRelationship".into()),
                            message: format!(
                                "{} owns relationship {} but its owner is {:?}",
                                id, relationship, target.owner
                            ),
                        });
                    }
                }
            }
            for child in &element.owned_related_elements {
                check_reference_target(
                    id,
                    "ownedRelatedElement",
                    Some(child),
                    &self.elements,
                    &mut violations,
                );
                if let Some(target) = self.elements.get(child) {
                    if target.owning_relationship.as_deref() != Some(id.as_str()) {
                        violations.push(CanonicalInvariantViolation {
                            code: "ownership-not-reciprocal".into(),
                            element_id: Some(id.clone()),
                            property: Some("ownedRelatedElement".into()),
                            message: format!(
                                "{} owns related element {} but its owning relationship is {:?}",
                                id, child, target.owning_relationship
                            ),
                        });
                    }
                }
            }
            for reference in &element.references {
                if reference.kind == CanonicalReferenceKind::Resolved
                    && !self.elements.contains_key(&reference.target)
                {
                    violations.push(CanonicalInvariantViolation {
                        code: "dangling-reference".into(),
                        element_id: Some(id.clone()),
                        property: Some(reference.property.clone()),
                        message: format!(
                            "{}.{} references missing element {}",
                            id, reference.property, reference.target
                        ),
                    });
                }
            }
        }
        violations
    }

    pub fn from_full_json(full: &Value) -> Self {
        let mut model = Self::default();
        let Some(rows) = full.as_array() else {
            return model;
        };
        for row in rows {
            let Some(object) = row.as_object() else {
                continue;
            };
            let Some(id) = object.get("@id").and_then(Value::as_str) else {
                continue;
            };
            let metaclass = object
                .get("@type")
                .and_then(Value::as_str)
                .unwrap_or("Element");
            let mut element = CanonicalElement::new(id, metaclass);
            element.name = object
                .get("declaredName")
                .or_else(|| object.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string);
            element.qualified_name = object
                .get("qualifiedName")
                .and_then(Value::as_str)
                .map(str::to_string);
            element.owner = first_reference(object.get("owner"));
            element.owning_relationship = first_reference(object.get("owningRelationship"));
            element.owned_relationships = reference_ids(object.get("ownedRelationship"));
            element.owned_related_elements = reference_ids(object.get("ownedRelatedElement"));
            element.implied = object
                .get("isImplied")
                .or_else(|| object.get("isImpliedIncluded"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            element.synthetic = element.name.is_none();
            element.properties = object
                .iter()
                .filter(|(key, _)| {
                    !key.starts_with('@')
                        && !matches!(
                            key.as_str(),
                            "owner"
                                | "owningRelationship"
                                | "ownedRelationship"
                                | "ownedRelatedElement"
                                | "qualifiedName"
                                | "name"
                                | "elementId"
                        )
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            element.full_json = object.clone();
            element.references = collect_object_references(object);
            element.relationship_endpoints = collect_relationship_endpoints_from_object(object);
            model.elements.insert(id.to_string(), element);
        }
        let ids: BTreeSet<String> = model.elements.keys().cloned().collect();
        for element in model.elements.values_mut() {
            for reference in &mut element.references {
                if reference.kind == CanonicalReferenceKind::Resolved
                    && !ids.contains(&reference.target)
                {
                    reference.kind = CanonicalReferenceKind::External;
                }
            }
        }
        model
    }

    /// Streams a full-form JSON element array without keeping `Value::Array`,
    /// `properties`, or `references` in memory (avoids ~4x RSS on the stdlib).
    pub fn from_full_json_str_light(json: &str) -> Result<Self, serde_json::Error> {
        use serde::de::{Deserializer, SeqAccess, Visitor};
        struct ModelVisitor;
        impl<'de> Visitor<'de> for ModelVisitor {
            type Value = CanonicalModel;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of element objects")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut model = CanonicalModel::default();
                while let Some(object) = seq.next_element::<Map<String, Value>>()? {
                    let Some(id) = object.get("@id").and_then(Value::as_str) else {
                        continue;
                    };
                    let metaclass = object
                        .get("@type")
                        .and_then(Value::as_str)
                        .unwrap_or("Element");
                    let mut element = CanonicalElement::new(id, metaclass);
                    element.name = object
                        .get("declaredName")
                        .or_else(|| object.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    element.qualified_name = object
                        .get("qualifiedName")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    element.owner = first_reference(object.get("owner"));
                    element.owning_relationship = first_reference(object.get("owningRelationship"));
                    element.owned_relationships = reference_ids(object.get("ownedRelationship"));
                    element.owned_related_elements =
                        reference_ids(object.get("ownedRelatedElement"));
                    element.implied = object
                        .get("isImplied")
                        .or_else(|| object.get("isImpliedIncluded"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    element.synthetic = element.name.is_none();
                    element.relationship_endpoints =
                        collect_relationship_endpoints_from_object(&object);
                    element.full_json.clear();
                    element.raw_full_json =
                        Some(serde_json::to_string(&object).map_err(serde::de::Error::custom)?);
                    model.elements.insert(element.id.clone(), element);
                }
                Ok(model)
            }
        }
        serde_json::Deserializer::from_str(json).deserialize_seq(ModelVisitor)
    }

    fn property_spec_for(
        &self,
        id: &str,
        property: &str,
    ) -> Result<&CanonicalPropertySpec, CanonicalCrudError> {
        let Some(element) = self.elements.get(id) else {
            return Err(CanonicalCrudError {
                code: "missing-element",
                message: format!("element {id} does not exist"),
            });
        };
        self.metamodel
            .get(&element.metaclass)
            .and_then(|metaclass| metaclass.properties.get(property))
            .ok_or_else(|| CanonicalCrudError {
                code: "unknown-property",
                message: format!(
                    "property {}.{} is not registered",
                    element.metaclass, property
                ),
            })
    }

    fn commit_if_valid(self) -> Result<Self, CanonicalCrudError> {
        let violations = self.validate();
        if let Some(first) = violations.first() {
            return Err(CanonicalCrudError {
                code: "invariant-violation",
                message: first.to_string(),
            });
        }
        Ok(self)
    }
}

impl CanonicalElement {
    pub fn full_json_map(&self) -> std::borrow::Cow<'_, Map<String, Value>> {
        if !self.full_json.is_empty() {
            std::borrow::Cow::Borrowed(&self.full_json)
        } else if let Some(raw) = &self.raw_full_json {
            std::borrow::Cow::Owned(
                serde_json::from_str::<Map<String, Value>>(raw).unwrap_or_default(),
            )
        } else {
            std::borrow::Cow::Borrowed(&self.full_json)
        }
    }

    pub fn refresh_full_json(&mut self) {
        self.references = collect_property_references(&self.properties);
        self.relationship_endpoints = collect_relationship_endpoints(&self.properties);
        self.raw_full_json = None;
        self.full_json.clear();
        self.full_json.insert("@id".into(), json!(self.id.clone()));
        self.full_json
            .insert("@type".into(), json!(self.metaclass.clone()));
        self.full_json
            .insert("elementId".into(), json!(self.id.clone()));
        for (property, value) in &self.properties {
            self.full_json.insert(property.clone(), value.clone());
        }
        for (property, value) in &self.derived_properties {
            if let Some(value) = &value.value {
                self.full_json.insert(property.clone(), value.clone());
            }
        }
        if let Some(name) = &self.name {
            self.full_json.insert("declaredName".into(), json!(name));
        } else {
            self.full_json.remove("declaredName");
        }
        if let Some(name) = &self.qualified_name {
            self.full_json.insert("qualifiedName".into(), json!(name));
        } else {
            self.full_json.remove("qualifiedName");
        }
        insert_reference(&mut self.full_json, "owner", self.owner.as_deref());
        insert_reference(
            &mut self.full_json,
            "owningRelationship",
            self.owning_relationship.as_deref(),
        );
        self.full_json.insert(
            "ownedRelationship".into(),
            Value::Array(
                self.owned_relationships
                    .iter()
                    .map(|id| json!({"@id": id}))
                    .collect(),
            ),
        );
        self.full_json.insert(
            "ownedRelatedElement".into(),
            Value::Array(
                self.owned_related_elements
                    .iter()
                    .map(|id| json!({"@id": id}))
                    .collect(),
            ),
        );
        self.full_json
            .insert("isImpliedIncluded".into(), json!(self.implied));
    }
}

fn validate_property_value(
    id: &str,
    property: &str,
    value: &Value,
    spec: &CanonicalPropertySpec,
) -> Result<(), CanonicalCrudError> {
    if value.is_null() && spec.lower == 0 {
        return Ok(());
    }

    let cardinality = if value.is_array() {
        value.as_array().map(Vec::len)
    } else {
        Some(1)
    };
    let cardinality = cardinality.unwrap_or(0);
    if cardinality < spec.lower || spec.upper.is_some_and(|upper| cardinality > upper) {
        return Err(CanonicalCrudError {
            code: "property-cardinality",
            message: format!(
                "{}.{} cardinality {} is outside {}..{}",
                id,
                property,
                cardinality,
                spec.lower,
                spec.upper.map_or("*".into(), |upper| upper.to_string())
            ),
        });
    }
    if spec.unique
        && value.as_array().is_some_and(|values| {
            let unique: BTreeSet<String> = values
                .iter()
                .filter_map(|value| serde_json::to_string(value).ok())
                .collect();
            values.len() != unique.len()
        })
    {
        return Err(CanonicalCrudError {
            code: "property-not-unique",
            message: format!("{}.{} contains duplicate values", id, property),
        });
    }
    let valid = match spec.kind {
        CanonicalPropertyKind::Boolean => value.is_boolean(),
        CanonicalPropertyKind::Integer => {
            value.is_i64()
                || value.is_u64()
                || value
                    .as_str()
                    .is_some_and(|value| value.parse::<i128>().is_ok())
        }
        CanonicalPropertyKind::Number => {
            value.is_number()
                || value.as_str().is_some_and(|value| {
                    value == "*" || value.parse::<f64>().is_ok() || value.parse::<i128>().is_ok()
                })
        }
        CanonicalPropertyKind::String => value.is_string(),
        CanonicalPropertyKind::Enumeration => value.as_str().is_some_and(|v| {
            spec.enum_values.is_empty() || spec.enum_values.iter().any(|allowed| allowed == v)
        }),
        CanonicalPropertyKind::Reference => is_reference_value(value),
        CanonicalPropertyKind::Array => value.as_array().is_some_and(|values| {
            values.iter().all(|item| {
                if spec.target == "Boolean" {
                    item.is_boolean()
                } else if spec.target == "String" {
                    item.is_string()
                } else if matches!(
                    spec.target.as_str(),
                    "Integer" | "UnlimitedNatural" | "Natural" | "Real"
                ) {
                    item.is_number()
                } else if spec.target.ends_with("Kind") {
                    item.as_str().is_some_and(|candidate| {
                        spec.enum_values.is_empty()
                            || spec.enum_values.iter().any(|allowed| allowed == candidate)
                    })
                } else {
                    is_reference_value(item)
                }
            })
        }),
        CanonicalPropertyKind::Object | CanonicalPropertyKind::Any => true,
    };
    if !valid {
        return Err(CanonicalCrudError {
            code: "property-type",
            message: format!(
                "{}.{} does not match registered target {}",
                id, property, spec.target
            ),
        });
    }
    Ok(())
}

fn populate_required_properties(
    element: &mut CanonicalElement,
    spec: &CanonicalMetaclassSpec,
) -> Result<(), CanonicalCrudError> {
    for property in element.properties.keys() {
        if spec
            .properties
            .get(property)
            .is_some_and(|property_spec| property_spec.derived)
        {
            return Err(CanonicalCrudError {
                code: "derived-property",
                message: format!("derived property {}.{} is read-only", element.id, property),
            });
        }
    }
    for (property, property_spec) in &spec.properties {
        if element.properties.contains_key(property) {
            continue;
        }
        if property_spec.derived {
            continue;
        }
        if property == "elementId" {
            element
                .properties
                .insert(property.clone(), Value::String(element.id.clone()));
        } else if let Some(default) = &property_spec.default_json {
            element.properties.insert(property.clone(), default.clone());
        } else if property_spec.lower > 0 {
            return Err(CanonicalCrudError {
                code: "required-property",
                message: format!(
                    "element {} is missing required property {}.{}",
                    element.id, element.metaclass, property
                ),
            });
        }
    }
    Ok(())
}

fn is_reference_value(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.contains_key("@id") || object.contains_key("@ref"))
}

fn check_reference_target(
    id: &str,
    property: &str,
    target: Option<&str>,
    elements: &BTreeMap<String, CanonicalElement>,
    violations: &mut Vec<CanonicalInvariantViolation>,
) {
    if let Some(target) = target {
        if !elements.contains_key(target) {
            violations.push(CanonicalInvariantViolation {
                code: "dangling-reference".into(),
                element_id: Some(id.to_string()),
                property: Some(property.to_string()),
                message: format!("{}.{} references missing element {}", id, property, target),
            });
        }
    }
}

fn insert_reference(object: &mut Map<String, Value>, property: &str, target: Option<&str>) {
    if let Some(target) = target {
        object.insert(property.into(), json!({"@id": target}));
    } else {
        object.remove(property);
    }
}

pub fn first_reference(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(id) => Some(id.clone()),
        Value::Array(values) => values
            .first()
            .and_then(|value| first_reference(Some(value))),
        Value::Object(object) => object
            .get("@id")
            .or_else(|| object.get("@ref"))
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    }
}

pub fn reference_ids(value: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    collect_reference_values(value, &mut out);
    out.sort();
    out.dedup();
    out
}

fn collect_reference_values(value: Option<&Value>, out: &mut Vec<String>) {
    let Some(value) = value else {
        return;
    };
    match value {
        Value::Array(values) => {
            for value in values {
                collect_reference_values(Some(value), out);
            }
        }
        Value::Object(object) => {
            if let Some(id) = object
                .get("@id")
                .or_else(|| object.get("@ref"))
                .and_then(Value::as_str)
            {
                out.push(id.to_string());
            } else {
                for value in object.values() {
                    collect_reference_values(Some(value), out);
                }
            }
        }
        _ => {}
    }
}

fn collect_references_for_value(
    property: &str,
    value: Option<&Value>,
    out: &mut Vec<CanonicalReference>,
) {
    let Some(value) = value else {
        return;
    };
    match value {
        Value::Array(values) => {
            for value in values {
                collect_references_for_value(property, Some(value), out);
            }
        }
        Value::Object(object) => {
            if let Some(target) = object.get("@id").and_then(Value::as_str) {
                out.push(CanonicalReference {
                    property: property.to_string(),
                    target: target.to_string(),
                    kind: CanonicalReferenceKind::Resolved,
                });
            } else if let Some(target) = object.get("@ref").and_then(Value::as_str) {
                out.push(CanonicalReference {
                    property: property.to_string(),
                    target: target.to_string(),
                    kind: CanonicalReferenceKind::Lexical,
                });
            } else {
                for (nested, value) in object {
                    collect_references_for_value(nested, Some(value), out);
                }
            }
        }
        _ => {}
    }
}

fn collect_property_references(properties: &BTreeMap<String, Value>) -> Vec<CanonicalReference> {
    let mut refs = Vec::new();
    for (property, value) in properties {
        collect_references_for_value(property, Some(value), &mut refs);
    }
    refs
}

fn collect_object_references(object: &Map<String, Value>) -> Vec<CanonicalReference> {
    let mut refs = Vec::new();
    for (property, value) in object {
        if property != "@id" {
            collect_references_for_value(property, Some(value), &mut refs);
        }
    }
    refs
}

fn collect_relationship_endpoints(
    properties: &BTreeMap<String, Value>,
) -> BTreeMap<String, Vec<String>> {
    properties
        .iter()
        .filter_map(|(property, value)| {
            let ids = reference_ids(Some(value));
            (!ids.is_empty()).then(|| (property.clone(), ids))
        })
        .collect()
}

fn collect_relationship_endpoints_from_object(
    object: &Map<String, Value>,
) -> BTreeMap<String, Vec<String>> {
    object
        .iter()
        .filter(|(property, _)| {
            !matches!(
                property.as_str(),
                "owner"
                    | "owningRelationship"
                    | "ownedRelationship"
                    | "ownedRelatedElement"
                    | "annotatedElement"
            )
        })
        .filter_map(|(property, value)| {
            let ids = reference_ids(Some(value));
            (!ids.is_empty()).then(|| (property.clone(), ids))
        })
        .collect()
}

fn prune_references(
    mut value: BTreeMap<String, Value>,
    remove: &BTreeSet<String>,
) -> BTreeMap<String, Value> {
    fn prune(value: Value, remove: &BTreeSet<String>) -> Option<Value> {
        match value {
            Value::Array(values) => {
                let values: Vec<_> = values
                    .into_iter()
                    .filter_map(|value| prune(value, remove))
                    .collect();
                Some(Value::Array(values))
            }
            Value::Object(object) => {
                let referenced = object
                    .get("@id")
                    .or_else(|| object.get("@ref"))
                    .and_then(Value::as_str);
                if referenced.is_some_and(|target| remove.contains(target)) {
                    return None;
                }
                let mut result = Map::new();
                for (key, value) in object {
                    if let Some(value) = prune(value, remove) {
                        result.insert(key, value);
                    }
                }
                Some(Value::Object(result))
            }
            value => Some(value),
        }
    }
    for value in value.values_mut() {
        if let Some(next) = prune(std::mem::take(value), remove) {
            *value = next;
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> CanonicalModel {
        let mut model = CanonicalModel::default();
        model.register_metaclass(
            CanonicalMetaclassSpec {
                properties: BTreeMap::from([
                    (
                        "isAbstract".to_string(),
                        CanonicalPropertySpec {
                            id: "isAbstract".into(),
                            declaring_metaclass: "Definition".into(),
                            name: "isAbstract".into(),
                            target: "Boolean".into(),
                            kind: CanonicalPropertyKind::Boolean,
                            derived: false,
                            lower: 1,
                            upper: Some(1),
                            unique: true,
                            ordered: false,
                            enum_values: Vec::new(),
                            storage_names: vec!["isAbstract".into()],
                            default_json: Some(json!(false)),
                        },
                    ),
                    (
                        "owner".to_string(),
                        CanonicalPropertySpec {
                            id: "owner".into(),
                            declaring_metaclass: "Element".into(),
                            name: "owner".into(),
                            target: "Element".into(),
                            kind: CanonicalPropertyKind::Reference,
                            derived: false,
                            lower: 0,
                            upper: Some(1),
                            unique: true,
                            ordered: false,
                            enum_values: Vec::new(),
                            storage_names: vec!["owner".into()],
                            default_json: None,
                        },
                    ),
                    (
                        "ownedMember".to_string(),
                        CanonicalPropertySpec {
                            id: "ownedMember".into(),
                            declaring_metaclass: "Element".into(),
                            name: "ownedMember".into(),
                            target: "Element".into(),
                            kind: CanonicalPropertyKind::Array,
                            derived: true,
                            lower: 0,
                            upper: None,
                            unique: true,
                            ordered: false,
                            enum_values: Vec::new(),
                            storage_names: vec!["ownedMember".into()],
                            default_json: None,
                        },
                    ),
                ]),
                ancestors: BTreeSet::from(["Element".to_string()]),
            },
            "PartDefinition",
        );
        model
    }

    #[test]
    fn generic_crud_is_transactional_and_readback_preserves_json() {
        let mut model = model();
        model
            .create(CanonicalElement::new("part", "PartDefinition"))
            .unwrap();
        model
            .update_property("part", "isAbstract", json!(true))
            .unwrap();
        assert_eq!(
            model.read("part").unwrap().properties["isAbstract"],
            json!(true)
        );
        assert_eq!(
            model.read("part").unwrap().full_json["isAbstract"],
            json!(true)
        );
        assert_eq!(
            model
                .update_property("part", "isAbstract", json!("true"))
                .unwrap_err()
                .code,
            "property-type"
        );
        assert_eq!(
            model.read("part").unwrap().properties["isAbstract"],
            json!(true)
        );
        assert_eq!(model.delete("part").unwrap().id, "part");
    }

    #[test]
    fn invariants_reject_dangling_references_and_derived_edits() {
        let mut model = model();
        model
            .create(CanonicalElement::new("part", "PartDefinition"))
            .unwrap();
        assert_eq!(
            model
                .set_reference("part", "owner", "missing")
                .unwrap_err()
                .code,
            "invariant-violation"
        );
        assert_eq!(
            model
                .update_property("part", "ownedMember", json!([]))
                .unwrap_err()
                .code,
            "derived-property"
        );
        assert_eq!(
            model.read("part").unwrap().properties["isAbstract"],
            json!(false)
        );
    }

    #[test]
    fn derived_defaults_are_not_written_as_owned_properties() {
        let mut model = model();
        model.register_property(
            "PartDefinition",
            CanonicalPropertySpec {
                id: "isRequiredDerived".into(),
                declaring_metaclass: "Definition".into(),
                name: "isRequiredDerived".into(),
                target: "Boolean".into(),
                kind: CanonicalPropertyKind::Boolean,
                derived: true,
                lower: 1,
                upper: Some(1),
                unique: true,
                ordered: false,
                enum_values: Vec::new(),
                storage_names: vec!["isRequiredDerived".into()],
                default_json: Some(json!(true)),
            },
        );
        model
            .create(CanonicalElement::new("part", "PartDefinition"))
            .unwrap();
        assert!(
            !model
                .read("part")
                .unwrap()
                .properties
                .contains_key("isRequiredDerived"),
            "derived defaults must be represented only by derived readback"
        );
    }

    #[test]
    fn deleting_an_optional_property_removes_stale_interchange_json() {
        let mut model = model();
        model.register_property(
            "PartDefinition",
            CanonicalPropertySpec {
                id: "alias".into(),
                declaring_metaclass: "Element".into(),
                name: "alias".into(),
                target: "String".into(),
                kind: CanonicalPropertyKind::String,
                derived: false,
                lower: 0,
                upper: Some(1),
                unique: true,
                ordered: false,
                enum_values: Vec::new(),
                storage_names: vec!["alias".into()],
                default_json: None,
            },
        );
        model
            .create(CanonicalElement::new("part", "PartDefinition"))
            .unwrap();
        model
            .update_property("part", "alias", json!("Part Alias"))
            .unwrap();
        assert_eq!(model.read("part").unwrap().full_json["alias"], "Part Alias");

        model.delete_property("part", "alias").unwrap();
        assert!(!model.read("part").unwrap().properties.contains_key("alias"));
        assert!(!model.read("part").unwrap().full_json.contains_key("alias"));
    }

    #[test]
    fn required_properties_without_defaults_are_enforced_on_create() {
        let mut model = model();
        model.register_property(
            "PartDefinition",
            CanonicalPropertySpec {
                id: "kind".into(),
                declaring_metaclass: "PartDefinition".into(),
                name: "kind".into(),
                target: "String".into(),
                kind: CanonicalPropertyKind::String,
                derived: false,
                lower: 1,
                upper: Some(1),
                unique: true,
                ordered: false,
                enum_values: Vec::new(),
                storage_names: vec!["kind".into()],
                default_json: None,
            },
        );

        let error = model
            .create(CanonicalElement::new("part", "PartDefinition"))
            .unwrap_err();
        assert_eq!(error.code, "required-property");
    }

    #[test]
    fn semantic_relationships_cover_owned_and_endpoint_families() {
        let model = CanonicalModel::from_full_json(&json!([
            {"@id":"a","@type":"Feature","declaredName":"a"},
            {"@id":"b","@type":"Feature","declaredName":"b"},
            {
                "@id":"tf","@type":"TypeFeaturing","owner":{"@id":"a"},
                "featureOfType":{"@id":"a"},"featuringType":{"@id":"b"},
                "isImplied":true
            },
            {
                "@id":"intersection","@type":"Intersecting","owner":{"@id":"a"},
                "intersectingType":{"@id":"b"}
            },
            {
                "@id":"membership","@type":"FeatureMembership","owner":{"@id":"a"},
                "ownedRelatedElement":{"@id":"b"}
            },
            {
                "@id":"binding","@type":"BindingConnector","owner":{"@id":"a"},
                "ownedRelationship":[{"@id":"m1"},{"@id":"m2"}]
            },
            {
                "@id":"m1","@type":"FeatureMembership","owner":{"@id":"binding"},
                "ownedRelatedElement":{"@id":"end1"}
            },
            {
                "@id":"m2","@type":"FeatureMembership","owner":{"@id":"binding"},
                "ownedRelatedElement":{"@id":"end2"}
            },
            {
                "@id":"end1","@type":"Feature","owningRelationship":{"@id":"m1"},
                "ownedRelationship":{"@id":"r1"}
            },
            {
                "@id":"end2","@type":"Feature","owningRelationship":{"@id":"m2"},
                "ownedRelationship":{"@id":"r2"}
            },
            {
                "@id":"r1","@type":"ReferenceSubsetting","owner":{"@id":"end1"},
                "referencedFeature":{"@id":"a"}
            },
            {
                "@id":"r2","@type":"ReferenceSubsetting","owner":{"@id":"end2"},
                "referencedFeature":{"@id":"b"}
            }
        ]));

        let relationships: BTreeMap<_, _> = model
            .semantic_relationships()
            .into_iter()
            .map(|relationship| (relationship.id.clone(), relationship))
            .collect();
        assert_eq!(relationships["tf"].sources, ["a"]);
        assert_eq!(relationships["tf"].targets, ["b"]);
        assert!(relationships["tf"].implied);
        assert_eq!(relationships["intersection"].sources, ["a"]);
        assert_eq!(relationships["intersection"].targets, ["b"]);
        assert_eq!(relationships["membership"].sources, ["a"]);
        assert_eq!(relationships["membership"].targets, ["b"]);
        assert_eq!(relationships["binding"].sources, ["a"]);
        assert_eq!(relationships["binding"].targets, ["b"]);
    }

    #[test]
    fn ownership_and_visibility_are_resolved_from_canonical_facts() {
        let model = CanonicalModel::from_full_json(&json!([
            {"@id":"pkg","@type":"Package","declaredName":"Pkg"},
            {"@id":"child","@type":"Package","declaredName":"Child","owner":{"@id":"pkg"}},
            {"@id":"private","@type":"PartDefinition","declaredName":"Private",
             "owner":{"@id":"pkg"},"visibility":"private"},
            {"@id":"public","@type":"PartDefinition","declaredName":"Public",
             "owner":{"@id":"pkg"},"visibility":"public"}
        ]));
        assert!(model.is_owned_by("child", "pkg"));
        assert!(model.is_visible_from("private", "pkg"));
        assert!(model.is_visible_from("private", "child"));
        assert!(!model.is_visible_from("private", "outside"));
        assert!(model.is_visible_from("public", "outside"));
    }

    #[test]
    fn from_full_json_str_light_matches_from_full_json_core_fields() {
        let payload = json!([
            {"@id":"pkg","@type":"Package","declaredName":"Pkg","qualifiedName":"Pkg","ownedRelationship":[{"@id":"m1"}]},
            {"@id":"m1","@type":"OwningMembership","owner":{"@id":"pkg"},"ownedRelatedElement":{"@id":"p1"},"isImplied":true},
            {"@id":"p1","@type":"PartDefinition","declaredName":"P1","qualifiedName":"Pkg::P1","owningRelationship":{"@id":"m1"}},
            {"@id":"t1","@type":"FeatureTyping","owner":{"@id":"p1"},"typedFeature":{"@id":"p1"},"type":{"@id":"pkg"}}
        ]);
        let full = CanonicalModel::from_full_json(&payload);
        let light = CanonicalModel::from_full_json_str_light(&payload.to_string()).unwrap();
        assert_eq!(full.elements.len(), light.elements.len());
        for (id, expected) in &full.elements {
            let actual = &light.elements[id];
            assert_eq!(actual.id, expected.id);
            assert_eq!(actual.metaclass, expected.metaclass);
            assert_eq!(actual.name, expected.name);
            assert_eq!(actual.qualified_name, expected.qualified_name);
            assert_eq!(actual.owner, expected.owner);
            assert_eq!(actual.owning_relationship, expected.owning_relationship);
            assert_eq!(actual.owned_relationships, expected.owned_relationships);
            assert_eq!(
                actual.owned_related_elements,
                expected.owned_related_elements
            );
            assert_eq!(actual.implied, expected.implied);
            assert_eq!(actual.synthetic, expected.synthetic);
            assert_eq!(
                actual.relationship_endpoints,
                expected.relationship_endpoints
            );
            assert_eq!(actual.full_json_map().as_ref(), &expected.full_json);
            assert!(actual.full_json.is_empty());
            assert!(actual.raw_full_json.is_some());
            assert!(actual.properties.is_empty());
            assert!(actual.references.is_empty());
        }
    }
}

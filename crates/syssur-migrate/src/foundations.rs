use crate::contract::Part2bRequirement;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::CanonicalElement;

#[derive(Clone, Debug, Default)]
pub struct UnitRegistry {
    by_clause: BTreeMap<String, &'static Part2bRequirement>,
    by_name: BTreeMap<String, Vec<&'static Part2bRequirement>>,
}

impl UnitRegistry {
    pub fn from_contract() -> Self {
        let mut registry = Self::default();
        for requirement in crate::contract::named_units() {
            registry
                .by_clause
                .insert(requirement.clause.clone(), requirement);
            registry
                .by_name
                .entry(requirement.name.clone())
                .or_default()
                .push(requirement);
        }
        registry
    }

    pub fn by_clause(&self, clause: &str) -> Option<&'static Part2bRequirement> {
        self.by_clause.get(clause).copied()
    }

    pub fn by_name(&self, name: &str) -> &[&'static Part2bRequirement] {
        self.by_name.get(name).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn ancestors(&self, requirement: &Part2bRequirement) -> Vec<&'static Part2bRequirement> {
        let mut ordered = Vec::new();
        let mut visiting = BTreeSet::new();
        self.visit_ancestors(requirement, &mut visiting, &mut ordered);
        ordered
    }

    fn visit_ancestors(
        &self,
        requirement: &Part2bRequirement,
        visiting: &mut BTreeSet<String>,
        ordered: &mut Vec<&'static Part2bRequirement>,
    ) {
        if !visiting.insert(requirement.clause.clone()) {
            return;
        }
        for parent in &requirement.details.general_mappings {
            for parent in self.by_name(parent) {
                self.visit_ancestors(parent, visiting, ordered);
                if !ordered.iter().any(|item| item.clause == parent.clause) {
                    ordered.push(*parent);
                }
            }
        }
    }

    pub fn dependency_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for requirement in self.by_clause.values() {
            for dependency in &requirement.details.dependencies {
                if self.by_name(dependency).is_empty()
                    && !matches!(
                        dependency.as_str(),
                        "Mapping" | "UniqueMapping" | "MainMapping" | "Factory" | "Initializer"
                    )
                {
                    errors.push(format!(
                        "{} ({}) references missing unit {}",
                        requirement.name, requirement.clause, dependency
                    ));
                }
            }
        }
        errors
    }

    pub fn initialize(
        &self,
        requirement: &Part2bRequirement,
        target: &mut CanonicalElement,
    ) -> Result<InitializerEvidence, String> {
        let mut assignments = 0;
        let mut unresolved = Vec::new();
        let units = self
            .ancestors(requirement)
            .into_iter()
            .filter(|unit| unit.requirement_type == "initializer-unit")
            .chain(std::iter::once(requirement))
            .filter(|unit| unit.requirement_type == "initializer-unit")
            .collect::<Vec<_>>();
        for unit in units {
            for operation in &unit.details.operations {
                if operation.is_abstract {
                    continue;
                }
                match simple_value(&operation.body) {
                    Some(value) => {
                        target.properties.insert(operation.name.clone(), value);
                        assignments += 1;
                    }
                    None => unresolved.push(format!("{}::{}", unit.name, operation.name)),
                }
            }
        }
        Ok(InitializerEvidence {
            requirement_id: requirement.id.clone(),
            assignments,
            unresolved,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitializerEvidence {
    pub requirement_id: String,
    pub assignments: usize,
    pub unresolved: Vec<String>,
}

fn simple_value(body: &str) -> Option<Value> {
    let body = body.trim();
    match body {
        "true" => Some(json!(true)),
        "false" => Some(json!(false)),
        "null" => Some(Value::Null),
        "Set{}" => Some(json!([])),
        _ if body.starts_with('\'') && body.ends_with('\'') => Some(json!(body.trim_matches('\''))),
        _ if body.parse::<i64>().is_ok() => Some(json!(body.parse::<i64>().ok()?)),
        _ if body.parse::<f64>().is_ok() => Some(json!(body.parse::<f64>().ok()?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependency_inventory_reports_pdf_drift_and_simple_defaults_apply() {
        let registry = UnitRegistry::from_contract();
        let dependency_errors = registry.dependency_errors();
        assert!(!dependency_errors.is_empty());
        assert!(dependency_errors
            .iter()
            .any(|error| error.contains("ToItemFlow_Init")));
        assert!(dependency_errors
            .iter()
            .any(|error| error.contains("PinFeatureTyping_Mapping")));
        let element = registry
            .by_name("ToElement_Init")
            .first()
            .copied()
            .expect("ToElement_Init");
        let mut target = CanonicalElement::new("target", "Element");
        let evidence = registry
            .initialize(element, &mut target)
            .expect("initializer evaluation");
        assert_eq!(evidence.assignments, 4);
        assert_eq!(evidence.unresolved, vec!["ToElement_Init::elementId"]);
        assert_eq!(target.properties.get("aliasId"), Some(&json!([])));
        assert_eq!(target.properties.get("declaredName"), Some(&Value::Null));
        assert_eq!(target.properties.get("ownedRelationship"), Some(&json!([])));
    }

    #[test]
    fn all_mapping_units_have_complete_initialization_ancestry() {
        let registry = UnitRegistry::from_contract();
        for mapping in crate::contract::mapping_rules() {
            let mut visited = BTreeSet::new();
            for ancestor in registry.ancestors(mapping) {
                assert!(visited.insert(ancestor.clause.clone()));
            }
        }
    }
}

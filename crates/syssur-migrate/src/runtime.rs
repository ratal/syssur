use crate::contract::Part2bRequirement;
use crate::v1_ir::{V1Element, V1Model};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{CanonicalElement, CanonicalModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MappingDispatch {
    Regular,
    Unique,
    Main,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingRuleDefinition {
    pub requirement_id: String,
    pub clause: String,
    pub name: String,
    pub dispatch: MappingDispatch,
    pub source_type: String,
    pub target_type: String,
    pub filter: Option<String>,
    pub general_mappings: Vec<String>,
    pub dependencies: Vec<String>,
    pub status: String,
}

impl MappingRuleDefinition {
    pub fn from_requirement(requirement: &Part2bRequirement) -> Option<Self> {
        let source_type = requirement.details.source_type.clone()?;
        let target_type = requirement.details.target_type.clone()?;
        let dispatch = match requirement.kind.as_str() {
            "main" => MappingDispatch::Main,
            "unique" => MappingDispatch::Unique,
            "regular" => MappingDispatch::Regular,
            _ => return None,
        };
        Some(Self {
            requirement_id: requirement.id.clone(),
            clause: requirement.clause.clone(),
            name: requirement.name.clone(),
            dispatch,
            source_type,
            target_type,
            filter: requirement.details.filters.clone(),
            general_mappings: requirement.details.general_mappings.clone(),
            dependencies: requirement.details.dependencies.clone(),
            status: requirement.status.clone(),
        })
    }

    pub fn source_matches(&self, source: &V1Element) -> bool {
        self.source_matches_exactly(source) || self.source_type == "Element"
    }

    pub fn source_matches_exactly(&self, source: &V1Element) -> bool {
        self.source_type.split("::").last() == Some(source.metaclass())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingInvocation {
    pub rule_id: String,
    pub rule_name: String,
    pub source_id: String,
    pub qualifier: Option<String>,
    pub target_id: String,
    pub fresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    NotApplicable { rule: String, source: String },
    AmbiguousMainMappings { source: String, rules: Vec<String> },
    MissingTargetMetaclass { rule: String },
    Evaluation { rule: String, message: String },
    Canonical { rule: String, message: String },
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotApplicable { rule, source } => {
                write!(formatter, "mapping {rule} is not applicable to {source}")
            }
            Self::AmbiguousMainMappings { source, rules } => write!(
                formatter,
                "ambiguous main mappings for {source}: {}",
                rules.join(", ")
            ),
            Self::MissingTargetMetaclass { rule } => {
                write!(formatter, "mapping {rule} has no target metaclass")
            }
            Self::Evaluation { rule, message } => {
                write!(formatter, "mapping {rule} evaluation failed: {message}")
            }
            Self::Canonical { rule, message } => write!(
                formatter,
                "mapping {rule} produced an invalid canonical target: {message}"
            ),
        }
    }
}

impl std::error::Error for RuntimeError {}

pub trait MappingEvaluator {
    fn initialize(
        &mut self,
        _initializer: &Part2bRequirement,
        _target: &mut CanonicalElement,
    ) -> Result<(), String> {
        Ok(())
    }

    fn accepts(
        &mut self,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        source: &V1Element,
        qualifier: Option<&str>,
    ) -> bool;

    fn populate(
        &mut self,
        runtime: &mut MappingRuntime,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        source: &V1Element,
        qualifier: Option<&str>,
        target: &mut CanonicalElement,
    ) -> Result<(), String>;

    fn create_factory(
        &mut self,
        runtime: &mut MappingRuntime,
        factory: &Part2bRequirement,
        parameters: &BTreeMap<String, Value>,
        target: &mut CanonicalElement,
    ) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct RuntimeScope {
    pub included_roots: Option<BTreeSet<String>>,
    pub excluded: BTreeSet<String>,
}

impl RuntimeScope {
    pub fn all() -> Self {
        Self {
            included_roots: None,
            excluded: BTreeSet::new(),
        }
    }

    pub fn roots(roots: impl IntoIterator<Item = String>) -> Self {
        Self {
            included_roots: Some(roots.into_iter().collect()),
            excluded: BTreeSet::new(),
        }
    }

    pub fn contains(&self, model: &V1Model, element: &V1Element) -> bool {
        if self.excluded.contains(&element.xmi_id) {
            return false;
        }
        let Some(included_roots) = &self.included_roots else {
            return true;
        };
        let mut current = Some(element);
        let mut visited = BTreeSet::new();
        while let Some(candidate) = current {
            if included_roots.contains(&candidate.xmi_id) {
                return true;
            }
            if !visited.insert(candidate.xmi_id.clone()) {
                break;
            }
            current = candidate
                .owner_id
                .as_deref()
                .and_then(|owner| model.get(owner));
        }
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MemoKey {
    rule: String,
    source: String,
    qualifier: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MappingRuntime {
    pub target: CanonicalModel,
    pub scope: Option<RuntimeScope>,
    memo: BTreeMap<MemoKey, String>,
    main_targets: BTreeMap<String, String>,
    invocations: Vec<MappingInvocation>,
    next_occurrence: u64,
}

impl MappingRuntime {
    pub fn new(target: CanonicalModel) -> Self {
        Self {
            target,
            scope: None,
            ..Self::default()
        }
    }

    pub fn with_scope(mut self, scope: RuntimeScope) -> Self {
        self.scope = Some(scope);
        self
    }

    pub fn invocations(&self) -> &[MappingInvocation] {
        &self.invocations
    }

    pub fn apply_initializer(
        &mut self,
        initializer: &Part2bRequirement,
        target: &mut CanonicalElement,
        evaluator: &mut impl MappingEvaluator,
    ) -> Result<(), RuntimeError> {
        evaluator
            .initialize(initializer, target)
            .map_err(|message| RuntimeError::Evaluation {
                rule: initializer.clause.clone(),
                message,
            })
    }

    pub fn target_for(
        &self,
        rule_clause: &str,
        source_id: &str,
        qualifier: Option<&str>,
    ) -> Option<&str> {
        self.memo
            .get(&MemoKey {
                rule: rule_clause.to_string(),
                source: source_id.to_string(),
                qualifier: qualifier.map(str::to_string),
            })
            .map(String::as_str)
    }

    pub fn target_json(&self, full: bool) -> Result<Value, String> {
        syssur_lang::interchange::canonical_to_interchange_json(&self.target, full)
    }

    pub fn target_xmi(&self) -> Result<String, String> {
        syssur_lang::interchange::export_xmi_from_canonical(&self.target)
    }

    pub fn get_mapped(
        &mut self,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        source: &V1Element,
        qualifier: Option<&str>,
        evaluator: &mut impl MappingEvaluator,
    ) -> Result<String, RuntimeError> {
        if !rule.source_matches(source)
            || self
                .scope
                .as_ref()
                .is_some_and(|scope| !scope.contains(source_model, source))
            || !evaluator.accepts(rule, source_model, source, qualifier)
        {
            return Err(RuntimeError::NotApplicable {
                rule: rule.clause.clone(),
                source: source.xmi_id.clone(),
            });
        }
        let key = MemoKey {
            rule: rule.clause.clone(),
            source: source.xmi_id.clone(),
            qualifier: qualifier.map(str::to_string),
        };
        if rule.dispatch != MappingDispatch::Regular {
            if let Some(target) = self.memo.get(&key) {
                self.invocations.push(MappingInvocation {
                    rule_id: rule.requirement_id.clone(),
                    rule_name: rule.name.clone(),
                    source_id: source.xmi_id.clone(),
                    qualifier: qualifier.map(str::to_string),
                    target_id: target.clone(),
                    fresh: false,
                });
                return Ok(target.clone());
            }
        }
        let target_id = self.next_target_id(rule, source, qualifier);
        let mut target = CanonicalElement::new(&target_id, &rule.target_type);
        target
            .properties
            .insert("elementId".into(), Value::String(target_id.clone()));
        target.name = if source.name.is_empty() {
            None
        } else {
            Some(source.name.clone())
        };
        let previous_ids = self
            .target
            .elements
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut placeholder = target.clone();
        placeholder.refresh_full_json();
        self.target.elements.insert(target_id.clone(), placeholder);
        if let Err(message) =
            evaluator.populate(self, rule, source_model, source, qualifier, &mut target)
        {
            for id in self
                .target
                .elements
                .keys()
                .filter(|id| !previous_ids.contains(*id))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.target.elements.remove(&id);
            }
            return Err(RuntimeError::Evaluation {
                rule: rule.clause.clone(),
                message,
            });
        }
        target.refresh_full_json();
        self.target.elements.insert(target_id.clone(), target);
        if let Some(violation) = self.target.validate().into_iter().next() {
            for id in self
                .target
                .elements
                .keys()
                .filter(|id| !previous_ids.contains(*id))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.target.elements.remove(&id);
            }
            return Err(RuntimeError::Canonical {
                rule: rule.clause.clone(),
                message: violation.to_string(),
            });
        }
        if rule.dispatch != MappingDispatch::Regular {
            self.memo.insert(key, target_id.clone());
        }
        self.invocations.push(MappingInvocation {
            rule_id: rule.requirement_id.clone(),
            rule_name: rule.name.clone(),
            source_id: source.xmi_id.clone(),
            qualifier: qualifier.map(str::to_string),
            target_id: target_id.clone(),
            fresh: true,
        });
        Ok(target_id)
    }

    pub fn get_mapped_collection<'a>(
        &mut self,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        sources: impl IntoIterator<Item = &'a V1Element>,
        qualifier: Option<&str>,
        evaluator: &mut impl MappingEvaluator,
    ) -> Result<Vec<String>, RuntimeError> {
        sources
            .into_iter()
            .map(|source| self.get_mapped(rule, source_model, source, qualifier, evaluator))
            .collect()
    }

    pub fn create_factory(
        &mut self,
        factory: &Part2bRequirement,
        parameters: &BTreeMap<String, Value>,
        evaluator: &mut impl MappingEvaluator,
    ) -> Result<String, RuntimeError> {
        let target_type = factory.details.target_type.as_deref().ok_or_else(|| {
            RuntimeError::MissingTargetMetaclass {
                rule: factory.clause.clone(),
            }
        })?;
        let identity = format!("factory:{}:{:016x}", factory.clause, self.next_occurrence);
        self.next_occurrence += 1;
        let target_id = stable_id(&identity);
        let mut target = CanonicalElement::new(&target_id, target_type);
        target
            .properties
            .insert("elementId".into(), Value::String(target_id.clone()));
        let previous_ids = self
            .target
            .elements
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut placeholder = target.clone();
        placeholder.refresh_full_json();
        self.target.elements.insert(target_id.clone(), placeholder);
        if let Err(message) = evaluator.create_factory(self, factory, parameters, &mut target) {
            for id in self
                .target
                .elements
                .keys()
                .filter(|id| !previous_ids.contains(*id))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.target.elements.remove(&id);
            }
            return Err(RuntimeError::Evaluation {
                rule: factory.clause.clone(),
                message,
            });
        }
        target.refresh_full_json();
        self.target.elements.insert(target_id.clone(), target);
        if let Some(violation) = self.target.validate().into_iter().next() {
            for id in self
                .target
                .elements
                .keys()
                .filter(|id| !previous_ids.contains(*id))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.target.elements.remove(&id);
            }
            return Err(RuntimeError::Canonical {
                rule: factory.clause.clone(),
                message: violation.to_string(),
            });
        }
        Ok(target_id)
    }

    pub fn run_main_mappings(
        &mut self,
        rules: &[MappingRuleDefinition],
        source_model: &V1Model,
        evaluator: &mut impl MappingEvaluator,
    ) -> Result<Vec<String>, RuntimeError> {
        let mut created = Vec::new();
        for source in source_model.elements.values() {
            if self
                .scope
                .as_ref()
                .is_some_and(|scope| !scope.contains(source_model, source))
            {
                continue;
            }
            let exact = rules
                .iter()
                .filter(|rule| {
                    rule.dispatch == MappingDispatch::Main
                        && rule.source_matches_exactly(source)
                        && evaluator.accepts(rule, source_model, source, None)
                })
                .collect::<Vec<_>>();
            let applicable = if exact.is_empty() {
                rules
                    .iter()
                    .filter(|rule| {
                        rule.dispatch == MappingDispatch::Main
                            && rule.source_matches(source)
                            && evaluator.accepts(rule, source_model, source, None)
                    })
                    .collect::<Vec<_>>()
            } else {
                exact
            };
            if applicable.len() > 1 {
                return Err(RuntimeError::AmbiguousMainMappings {
                    source: source.xmi_id.clone(),
                    rules: applicable.iter().map(|rule| rule.clause.clone()).collect(),
                });
            }
            let Some(rule) = applicable.first() else {
                continue;
            };
            if self.main_targets.contains_key(&source.xmi_id) {
                continue;
            }
            let target = self.get_mapped(rule, source_model, source, None, evaluator)?;
            self.main_targets
                .insert(source.xmi_id.clone(), target.clone());
            created.push(target);
        }
        Ok(created)
    }

    fn next_target_id(
        &mut self,
        rule: &MappingRuleDefinition,
        source: &V1Element,
        qualifier: Option<&str>,
    ) -> String {
        let occurrence = self.next_occurrence;
        self.next_occurrence += 1;
        stable_id(&format!(
            "{}:{}:{}:{}",
            rule.clause,
            source.xmi_id,
            qualifier.unwrap_or(""),
            occurrence
        ))
    }
}

fn stable_id(value: &str) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("p2b-{hash:016x}")
}

#[derive(Clone, Debug, Default)]
pub struct MappingRuleRegistry {
    by_clause: BTreeMap<String, MappingRuleDefinition>,
    by_name: BTreeMap<String, Vec<String>>,
}

impl MappingRuleRegistry {
    pub fn from_contract() -> Self {
        let mut registry = Self::default();
        for requirement in crate::contract::mapping_rules() {
            let Some(rule) = MappingRuleDefinition::from_requirement(requirement) else {
                continue;
            };
            registry
                .by_name
                .entry(rule.name.clone())
                .or_default()
                .push(rule.clause.clone());
            registry.by_clause.insert(rule.clause.clone(), rule);
        }
        registry
    }

    pub fn len(&self) -> usize {
        self.by_clause.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_clause.is_empty()
    }

    pub fn by_clause(&self, clause: &str) -> Option<&MappingRuleDefinition> {
        self.by_clause.get(clause)
    }

    pub fn by_name(&self, name: &str) -> Vec<&MappingRuleDefinition> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|clause| self.by_clause.get(clause))
            .collect()
    }

    pub fn rules(&self) -> impl Iterator<Item = &MappingRuleDefinition> {
        self.by_clause.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MigrateOptions;

    #[derive(Default)]
    struct TestEvaluator;

    impl MappingEvaluator for TestEvaluator {
        fn initialize(
            &mut self,
            initializer: &Part2bRequirement,
            target: &mut CanonicalElement,
        ) -> Result<(), String> {
            target.properties.insert(
                "initializer".into(),
                Value::String(initializer.name.clone()),
            );
            Ok(())
        }

        fn accepts(
            &mut self,
            rule: &MappingRuleDefinition,
            _source_model: &V1Model,
            _source: &V1Element,
            qualifier: Option<&str>,
        ) -> bool {
            rule.filter.as_deref() != Some("false") && qualifier != Some("reject")
        }

        fn populate(
            &mut self,
            _runtime: &mut MappingRuntime,
            rule: &MappingRuleDefinition,
            _source_model: &V1Model,
            source: &V1Element,
            qualifier: Option<&str>,
            target: &mut CanonicalElement,
        ) -> Result<(), String> {
            target
                .properties
                .insert("rule".into(), Value::String(rule.clause.clone()));
            target
                .properties
                .insert("source".into(), Value::String(source.xmi_id.clone()));
            if let Some(qualifier) = qualifier {
                target
                    .properties
                    .insert("qualifier".into(), Value::String(qualifier.into()));
            }
            Ok(())
        }

        fn create_factory(
            &mut self,
            _runtime: &mut MappingRuntime,
            factory: &Part2bRequirement,
            parameters: &BTreeMap<String, Value>,
            target: &mut CanonicalElement,
        ) -> Result<(), String> {
            target
                .properties
                .insert("factory".into(), Value::String(factory.clause.clone()));
            for (name, value) in parameters {
                target.properties.insert(name.clone(), value.clone());
            }
            Ok(())
        }
    }

    fn source_model() -> V1Model {
        crate::loader::load_v1_xml(
            "runtime.xmi",
            r#"
                <uml:Model
                    xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
                    xmlns:uml="http://www.omg.org/spec/UML/20161101"
                    xmi:type="uml:Model" xmi:id="root" name="Root">
                    <packagedElement xmi:type="uml:Class" xmi:id="first" name="First"/>
                    <packagedElement xmi:type="uml:Class" xmi:id="second" name="Second"/>
                </uml:Model>
            "#,
            &MigrateOptions::default(),
            false,
        )
        .expect("runtime source model")
    }

    fn rule(dispatch: MappingDispatch) -> MappingRuleDefinition {
        MappingRuleDefinition {
            requirement_id: "P2B-TEST".into(),
            clause: format!("7.test.{dispatch:?}"),
            name: "Test_Mapping".into(),
            dispatch,
            source_type: "Class".into(),
            target_type: "Definition".into(),
            filter: None,
            general_mappings: Vec::new(),
            dependencies: Vec::new(),
            status: "unsupported".into(),
        }
    }

    #[test]
    fn regular_mapping_creates_fresh_targets_and_unique_mapping_memoizes() {
        let model = source_model();
        let source = model.get("first").expect("source");
        let mut evaluator = TestEvaluator;
        let mut runtime = MappingRuntime::new(CanonicalModel::default());
        let regular = rule(MappingDispatch::Regular);
        let first = runtime
            .get_mapped(&regular, &model, source, None, &mut evaluator)
            .expect("first regular mapping");
        let second = runtime
            .get_mapped(&regular, &model, source, None, &mut evaluator)
            .expect("second regular mapping");
        assert_ne!(first, second);

        let unique = rule(MappingDispatch::Unique);
        let first = runtime
            .get_mapped(&unique, &model, source, None, &mut evaluator)
            .expect("first unique mapping");
        let second = runtime
            .get_mapped(&unique, &model, source, None, &mut evaluator)
            .expect("memoized unique mapping");
        assert_eq!(first, second);
        assert!(!runtime.invocations().last().expect("invocation").fresh);
        let qualified = runtime
            .get_mapped(&unique, &model, source, Some("qualified"), &mut evaluator)
            .expect("qualified mapping");
        assert_ne!(first, qualified);
    }

    #[test]
    fn deterministic_target_identity_is_repeatable_for_the_same_occurrence() {
        let model = source_model();
        let source = model.get("first").expect("source");
        let rule = rule(MappingDispatch::Regular);
        let mut first = MappingRuntime::new(CanonicalModel::default());
        let mut second = MappingRuntime::new(CanonicalModel::default());
        let mut evaluator = TestEvaluator;
        assert_eq!(
            first
                .get_mapped(&rule, &model, source, None, &mut evaluator)
                .expect("first runtime"),
            second
                .get_mapped(&rule, &model, source, None, &mut evaluator)
                .expect("second runtime")
        );
    }

    #[test]
    fn collection_preserves_order_and_scope_excludes_descendants() {
        let model = source_model();
        let mut evaluator = TestEvaluator;
        let rule = rule(MappingDispatch::Regular);
        let mut runtime = MappingRuntime::new(CanonicalModel::default());
        let order = runtime
            .get_mapped_collection(
                &rule,
                &model,
                [model.get("second").unwrap(), model.get("first").unwrap()],
                None,
                &mut evaluator,
            )
            .expect("collection mapping");
        assert_eq!(
            order
                .iter()
                .map(|id| {
                    runtime
                        .target
                        .read(id)
                        .expect("target")
                        .properties
                        .get("source")
                        .and_then(Value::as_str)
                })
                .collect::<Vec<_>>(),
            vec![Some("second"), Some("first")]
        );

        let mut scoped = MappingRuntime::new(CanonicalModel::default())
            .with_scope(RuntimeScope::roots(["elsewhere".to_string()]));
        assert!(matches!(
            scoped.get_mapped(
                &rule,
                &model,
                model.get("first").unwrap(),
                None,
                &mut evaluator
            ),
            Err(RuntimeError::NotApplicable { .. })
        ));
    }

    #[test]
    fn main_mappings_are_implicit_once_and_mutually_exclusive() {
        let model = source_model();
        let mut evaluator = TestEvaluator;
        let main = rule(MappingDispatch::Main);
        let mut runtime = MappingRuntime::new(CanonicalModel::default());
        let created = runtime
            .run_main_mappings(std::slice::from_ref(&main), &model, &mut evaluator)
            .expect("main mappings");
        assert_eq!(created.len(), 2);
        assert!(runtime
            .run_main_mappings(std::slice::from_ref(&main), &model, &mut evaluator)
            .expect("second main pass")
            .is_empty());

        let mut conflicting = MappingRuntime::new(CanonicalModel::default());
        let conflict = MappingRuleDefinition {
            clause: "7.test.conflict".into(),
            requirement_id: "P2B-CONFLICT".into(),
            ..main
        };
        assert!(matches!(
            conflicting.run_main_mappings(
                &[conflict, rule(MappingDispatch::Main)],
                &model,
                &mut evaluator
            ),
            Err(RuntimeError::AmbiguousMainMappings { .. })
        ));
    }

    #[test]
    fn contract_registry_factories_and_initializers_are_executable() {
        let registry = MappingRuleRegistry::from_contract();
        assert_eq!(registry.len(), 782);
        assert_eq!(
            registry
                .by_name("ChangeTriggerReferenceUsage_Mapping")
                .len(),
            2
        );
        let initializer = crate::contract::named_units()
            .find(|requirement| requirement.requirement_type == "initializer-unit")
            .expect("initializer");
        let factory = crate::contract::named_units()
            .find(|requirement| requirement.requirement_type == "factory-unit")
            .expect("factory");
        let mut runtime = MappingRuntime::new(CanonicalModel::default());
        let mut evaluator = TestEvaluator;
        let mut initialized = CanonicalElement::new(
            "target",
            initializer
                .details
                .target_type
                .as_deref()
                .expect("initializer target"),
        );
        runtime
            .apply_initializer(initializer, &mut initialized, &mut evaluator)
            .expect("initializer");
        assert_eq!(
            initialized
                .properties
                .get("initializer")
                .and_then(Value::as_str),
            Some(initializer.name.as_str())
        );
        let target = runtime
            .create_factory(
                factory,
                &BTreeMap::from([("value".to_string(), Value::String("x".into()))]),
                &mut evaluator,
            )
            .expect("factory");
        assert_eq!(
            runtime
                .target
                .read(&target)
                .expect("factory target")
                .properties
                .get("value")
                .and_then(Value::as_str),
            Some("x")
        );
    }
}

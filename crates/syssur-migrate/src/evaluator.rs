use crate::contract::{Part2bOperation, Part2bRequirement};
use crate::foundations::UnitRegistry;
use crate::runtime::{
    MappingDispatch, MappingEvaluator, MappingRuleDefinition, MappingRuleRegistry, MappingRuntime,
    RuntimeError,
};
use crate::v1_ir::{V1Element, V1Model, V1Value};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use syssur_model::CanonicalElement;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvaluationCompleteness {
    Complete,
    Partial(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationEvidence {
    pub owner: String,
    pub property: String,
    pub completeness: EvaluationCompleteness,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleEvidence {
    pub requirement_id: String,
    pub clause: String,
    pub name: String,
    pub operations: Vec<OperationEvidence>,
}

impl RuleEvidence {
    pub fn completeness(&self) -> EvaluationCompleteness {
        let incomplete = self
            .operations
            .iter()
            .filter_map(|operation| match &operation.completeness {
                EvaluationCompleteness::Complete => None,
                EvaluationCompleteness::Partial(reasons) => Some(reasons),
            })
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        if incomplete.is_empty() {
            EvaluationCompleteness::Complete
        } else {
            EvaluationCompleteness::Partial(incomplete)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransformationEvidence {
    pub rules: Vec<RuleEvidence>,
    pub rejected_filter_units: Vec<String>,
    pub missing_dependencies: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ContractTransformationResult {
    pub model: syssur_model::CanonicalModel,
    pub evidence: TransformationEvidence,
}

impl TransformationEvidence {
    pub fn complete_rule_count(&self) -> usize {
        self.rules
            .iter()
            .filter(|rule| rule.completeness() == EvaluationCompleteness::Complete)
            .count()
    }

    pub fn partial_rule_count(&self) -> usize {
        self.rules.len() - self.complete_rule_count()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum EvalValue {
    Json(Value),
    SourceIds(Vec<String>),
    TargetIds(Vec<String>),
}

impl EvalValue {
    fn into_json(self, collection: bool) -> Value {
        match self {
            Self::Json(value) => {
                if !collection || value.is_array() {
                    value
                } else {
                    Value::Array(vec![value])
                }
            }
            Self::SourceIds(ids) => {
                let values = ids.into_iter().map(Value::String).collect::<Vec<_>>();
                if collection || values.len() > 1 {
                    Value::Array(values)
                } else {
                    values.into_iter().next().unwrap_or(Value::Null)
                }
            }
            Self::TargetIds(ids) => {
                let values = ids
                    .into_iter()
                    .map(|id| json!({"@id": id}))
                    .collect::<Vec<_>>();
                if collection || values.len() > 1 {
                    Value::Array(values)
                } else {
                    values.into_iter().next().unwrap_or(Value::Null)
                }
            }
        }
    }

    fn append(&mut self, other: Self) {
        match (self, other) {
            (Self::SourceIds(left), Self::SourceIds(right)) => left.extend(right),
            (Self::TargetIds(left), Self::TargetIds(right)) => left.extend(right),
            (Self::Json(left), Self::Json(right)) => {
                if let (Some(left), Some(right)) = (left.as_array_mut(), right.as_array()) {
                    left.extend(right.clone());
                } else if let (Some(right),) = (right.as_array(),) {
                    let mut values = vec![std::mem::take(left)];
                    values.extend(right.clone());
                    *left = Value::Array(values);
                } else {
                    let left_value = std::mem::take(left);
                    let right_value = right;
                    *left = Value::Array(vec![left_value, right_value]);
                }
            }
            (left, right) => {
                let left_value = left.clone().into_json(true);
                let right_value = right.into_json(true);
                let mut values = left_value
                    .as_array()
                    .cloned()
                    .unwrap_or_else(|| vec![left_value]);
                values.extend(
                    right_value
                        .as_array()
                        .cloned()
                        .unwrap_or_else(|| vec![right_value]),
                );
                *left = Self::Json(Value::Array(values));
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
struct EvalEnvironment {
    variables: BTreeMap<String, EvalValue>,
    source_id: Option<String>,
}

pub struct ContractEvaluator {
    rules: MappingRuleRegistry,
    units: UnitRegistry,
    evidence: TransformationEvidence,
    active_mappings: std::collections::BTreeSet<String>,
    active_factories: std::collections::BTreeSet<String>,
}

pub fn transform_v1_to_canonical(
    source_model: &V1Model,
) -> Result<ContractTransformationResult, RuntimeError> {
    ContractEvaluator::from_contract().transform_canonical(source_model)
}

impl ContractEvaluator {
    pub fn from_contract() -> Self {
        Self {
            rules: MappingRuleRegistry::from_contract(),
            units: UnitRegistry::from_contract(),
            evidence: TransformationEvidence {
                missing_dependencies: UnitRegistry::from_contract().dependency_errors(),
                ..TransformationEvidence::default()
            },
            active_mappings: std::collections::BTreeSet::new(),
            active_factories: std::collections::BTreeSet::new(),
        }
    }

    pub fn evidence(&self) -> &TransformationEvidence {
        &self.evidence
    }

    pub fn transform(
        &mut self,
        source_model: &V1Model,
    ) -> Result<MappingRuntime, Vec<RuntimeError>> {
        let mut runtime = MappingRuntime::default();
        let rules = self
            .rules
            .rules()
            .filter(|rule| rule.dispatch == MappingDispatch::Main)
            .cloned()
            .collect::<Vec<_>>();
        runtime
            .run_main_mappings(&rules, source_model, self)
            .map_err(|error| vec![error])?;
        Ok(runtime)
    }

    pub fn transform_canonical(
        mut self,
        source_model: &V1Model,
    ) -> Result<ContractTransformationResult, RuntimeError> {
        let runtime = self.transform(source_model).map_err(|errors| {
            errors
                .into_iter()
                .next()
                .unwrap_or_else(|| RuntimeError::Evaluation {
                    rule: "Part2b".into(),
                    message: "contract transformation failed without diagnostics".into(),
                })
        })?;
        Ok(ContractTransformationResult {
            model: runtime.target,
            evidence: self.evidence,
        })
    }

    fn rule_evaluation(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        source: &V1Element,
        requirement: &'static Part2bRequirement,
        target: &mut CanonicalElement,
    ) -> Result<RuleEvidence, String> {
        let mut evidence = RuleEvidence {
            requirement_id: requirement.id.clone(),
            clause: requirement.clause.clone(),
            name: requirement.name.clone(),
            operations: Vec::new(),
        };
        let mut environment = EvalEnvironment {
            source_id: Some(source.xmi_id.clone()),
            ..EvalEnvironment::default()
        };
        environment.variables.insert(
            "from".into(),
            EvalValue::SourceIds(vec![source.xmi_id.clone()]),
        );
        environment.variables.insert(
            "src".into(),
            EvalValue::SourceIds(vec![source.xmi_id.clone()]),
        );

        let ancestors = self.units.ancestors(requirement);
        for initializer in ancestors
            .iter()
            .filter(|unit| unit.requirement_type == "initializer-unit")
        {
            let initializer_evidence = self
                .units
                .initialize(initializer, target)
                .map_err(|error| error.to_string())?;
            if initializer_evidence.unresolved.is_empty() {
                continue;
            }
            for unresolved in initializer_evidence.unresolved {
                evidence.operations.push(OperationEvidence {
                    owner: initializer.name.clone(),
                    property: unresolved,
                    completeness: EvaluationCompleteness::Partial(vec![
                        "initializer body is outside the supported literal subset".into(),
                    ]),
                });
            }
        }
        target
            .properties
            .insert("elementId".into(), Value::String(target.id.clone()));

        for unit in ancestors.into_iter().chain(std::iter::once(requirement)) {
            if unit.requirement_type == "initializer-unit"
                || unit.requirement_type == "factory-unit"
            {
                continue;
            }
            self.evaluate_operations(
                runtime,
                source_model,
                unit,
                target,
                &mut environment,
                &mut evidence,
            )?;
        }
        Ok(evidence)
    }

    fn evaluate_operations(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        requirement: &'static Part2bRequirement,
        target: &mut CanonicalElement,
        environment: &mut EvalEnvironment,
        evidence: &mut RuleEvidence,
    ) -> Result<(), String> {
        for operation in &requirement.details.operations {
            if operation.is_abstract || operation.name == "create" {
                continue;
            }
            let (mut value, completeness) = self.evaluate_expression(
                runtime,
                source_model,
                requirement,
                operation,
                environment,
                None,
            )?;
            if operation.body.contains("self.oclAsType")
                || operation.body.contains("self.annotation()")
            {
                if let Some(previous) = target.properties.get(&operation.name).cloned() {
                    let mut inherited = EvalValue::Json(previous);
                    inherited.append(value);
                    value = inherited;
                }
            }
            let collection = operation.signature.contains("[0..*]")
                || operation.signature.contains("[1..*]")
                || matches!(
                    operation.name.as_str(),
                    "ownedRelationship"
                        | "ownedRelatedElement"
                        | "ownedFeatureMembership"
                        | "ownedMemberFeature"
                        | "ownedMemberParameter"
                        | "annotation"
                );
            let json_value = value.into_json(collection);
            if operation.name == "declaredName" {
                target.name = json_value.as_str().map(str::to_string);
            }
            target.properties.insert(operation.name.clone(), json_value);
            evidence.operations.push(OperationEvidence {
                owner: requirement.name.clone(),
                property: operation.name.clone(),
                completeness,
            });
        }
        Ok(())
    }

    fn evaluate_factory_unit(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        requirement: &'static Part2bRequirement,
        parameters: &BTreeMap<String, Value>,
        target: &mut CanonicalElement,
    ) -> Result<RuleEvidence, String> {
        let mut evidence = RuleEvidence {
            requirement_id: requirement.id.clone(),
            clause: requirement.clause.clone(),
            name: requirement.name.clone(),
            operations: Vec::new(),
        };
        let mut environment = EvalEnvironment::default();
        for (name, value) in parameters {
            environment
                .variables
                .insert(name.clone(), EvalValue::Json(value.clone()));
        }
        for initializer in self
            .units
            .ancestors(requirement)
            .into_iter()
            .filter(|unit| unit.requirement_type == "initializer-unit")
            .chain(std::iter::once(requirement))
        {
            if initializer.requirement_type == "initializer-unit" {
                let result = self.units.initialize(initializer, target)?;
                for unresolved in result.unresolved {
                    evidence.operations.push(OperationEvidence {
                        owner: initializer.name.clone(),
                        property: unresolved,
                        completeness: EvaluationCompleteness::Partial(vec![
                            "initializer body is outside the supported literal subset".into(),
                        ]),
                    });
                }
            }
        }
        target
            .properties
            .insert("elementId".into(), Value::String(target.id.clone()));
        self.evaluate_operations(
            runtime,
            source_model,
            requirement,
            target,
            &mut environment,
            &mut evidence,
        )?;
        Ok(evidence)
    }

    fn evaluate_expression(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        _requirement: &Part2bRequirement,
        operation: &Part2bOperation,
        environment: &mut EvalEnvironment,
        qualifier: Option<&str>,
    ) -> Result<(EvalValue, EvaluationCompleteness), String> {
        let expression = strip_expression_prefix(&operation.body);
        if expression.is_empty() {
            return Ok((
                EvalValue::Json(Value::Null),
                EvaluationCompleteness::Partial(vec!["empty mapping body".into()]),
            ));
        }
        if let Some(value) = simple_value(expression) {
            return Ok((EvalValue::Json(value), EvaluationCompleteness::Complete));
        }
        if let Some(value) = simple_collection_value(expression) {
            return Ok((value, EvaluationCompleteness::Complete));
        }
        if let Some((condition, then_branch, else_branch)) = split_if_expression(expression) {
            let condition =
                self.evaluate_condition(condition, source_model, environment, qualifier);
            let branch = match condition {
                Some(true) => then_branch,
                Some(false) => else_branch,
                None => {
                    let mut combined = self.evaluate_expression(
                        runtime,
                        source_model,
                        _requirement,
                        &Part2bOperation {
                            body: then_branch.to_string(),
                            ..operation.clone()
                        },
                        environment,
                        qualifier,
                    )?;
                    let alternate = self.evaluate_expression(
                        runtime,
                        source_model,
                        _requirement,
                        &Part2bOperation {
                            body: else_branch.to_string(),
                            ..operation.clone()
                        },
                        environment,
                        qualifier,
                    )?;
                    combined.0.append(alternate.0);
                    if let EvaluationCompleteness::Partial(reason) = &mut combined.1 {
                        reason.push(format!("unresolved condition: {condition:?}"));
                    } else {
                        combined.1 = EvaluationCompleteness::Partial(vec![format!(
                            "unresolved condition: {condition:?}"
                        )]);
                    }
                    return Ok(combined);
                }
            };
            return self.evaluate_expression(
                runtime,
                source_model,
                _requirement,
                &Part2bOperation {
                    body: branch.to_string(),
                    ..operation.clone()
                },
                environment,
                qualifier,
            );
        }
        if let Some((name, value_expression, tail)) = split_let_expression(expression) {
            let value_operation = Part2bOperation {
                body: value_expression.to_string(),
                ..operation.clone()
            };
            let (value, value_completeness) = self.evaluate_expression(
                runtime,
                source_model,
                _requirement,
                &value_operation,
                environment,
                qualifier,
            )?;
            environment.variables.insert(name.to_string(), value);
            let (value, tail_completeness) = self.evaluate_expression(
                runtime,
                source_model,
                _requirement,
                &Part2bOperation {
                    body: tail.to_string(),
                    ..operation.clone()
                },
                environment,
                qualifier,
            )?;
            return Ok((
                value,
                combine_incomplete(value_completeness, tail_completeness),
            ));
        }
        if let Some((left, right)) = split_top_level(expression, "+") {
            let left_operation = Part2bOperation {
                body: left.to_string(),
                ..operation.clone()
            };
            let right_operation = Part2bOperation {
                body: right.to_string(),
                ..operation.clone()
            };
            let (left, left_status) = self.evaluate_expression(
                runtime,
                source_model,
                _requirement,
                &left_operation,
                environment,
                qualifier,
            )?;
            let (right, right_status) = self.evaluate_expression(
                runtime,
                source_model,
                _requirement,
                &right_operation,
                environment,
                qualifier,
            )?;
            let text = format!(
                "{}{}",
                scalar_text(&left.clone().into_json(false)),
                scalar_text(&right.clone().into_json(false))
            );
            let incomplete = combine_incomplete(left_status, right_status);
            return Ok((EvalValue::Json(Value::String(text)), incomplete));
        }
        if let Some(value) = resolve_source_value(expression, source_model, environment) {
            return Ok((value, EvaluationCompleteness::Complete));
        }
        if let Some(value) = resolve_parameter(expression, environment) {
            return Ok((value, EvaluationCompleteness::Complete));
        }
        if let Some(enum_value) = enum_literal(expression) {
            return Ok((
                EvalValue::Json(Value::String(enum_value)),
                EvaluationCompleteness::Complete,
            ));
        }
        if let Some(value) = evaluate_helper_expression(expression, source_model, environment) {
            return Ok(value);
        }

        let calls = extract_calls(expression);
        if calls.is_empty() {
            return Ok((
                EvalValue::Json(Value::String(expression.to_string())),
                EvaluationCompleteness::Partial(vec![format!(
                    "unsupported OCL expression: {expression}"
                )]),
            ));
        }
        let mut targets = Vec::new();
        let mut reasons = Vec::new();
        for call in calls {
            match call.kind {
                CallKind::Mapping => {
                    let Some(candidates) =
                        self.resolve_candidates(&call, source_model, environment, qualifier)
                    else {
                        reasons.push(format!("cannot resolve source for {}", call.name));
                        continue;
                    };
                    for source in candidates {
                        match self.evaluate_mapping_call(
                            runtime,
                            source_model,
                            &call.name,
                            &source,
                            call.qualifier.as_deref(),
                        ) {
                            Ok(mut ids) => targets.append(&mut ids),
                            Err(error) => reasons.push(error),
                        }
                    }
                }
                CallKind::Factory => {
                    match self.evaluate_factory_call(runtime, source_model, &call, environment) {
                        Ok(id) => targets.push(id),
                        Err(error) => reasons.push(error),
                    }
                }
            }
        }
        targets.sort();
        targets.dedup();
        reasons.extend(partial_expression_reasons(expression));
        let completeness = if reasons.is_empty() {
            EvaluationCompleteness::Complete
        } else {
            EvaluationCompleteness::Partial(reasons)
        };
        Ok((EvalValue::TargetIds(targets), completeness))
    }

    fn resolve_candidates(
        &self,
        call: &ExtractedCall,
        source_model: &V1Model,
        environment: &EvalEnvironment,
        _qualifier: Option<&str>,
    ) -> Option<Vec<String>> {
        let first = call.arguments.first().map(String::as_str).unwrap_or("from");
        if let Some(EvalValue::SourceIds(ids)) =
            resolve_source_value(first, source_model, environment)
        {
            let elements = ids
                .into_iter()
                .filter(|id| {
                    source_model.get(id).is_some_and(|element| {
                        self.rules
                            .by_name(&call.name)
                            .iter()
                            .any(|rule| rule.source_matches(element))
                    })
                })
                .collect::<Vec<_>>();
            if !elements.is_empty() {
                return Some(elements);
            }
        }
        let rule_types = self
            .rules
            .by_name(&call.name)
            .into_iter()
            .map(|rule| rule.source_type.as_str())
            .collect::<Vec<_>>();
        let environment_source = environment
            .source_id
            .as_deref()
            .and_then(|id| source_model.get(id));
        let candidates = environment_source
            .into_iter()
            .flat_map(|source| source.children_ids.iter())
            .filter_map(|id| source_model.get(id).map(|element| (id, element)))
            .filter(|(_, element)| {
                rule_types
                    .iter()
                    .any(|expected| source_type_matches(element, expected))
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        (!candidates.is_empty()).then_some(candidates)
    }

    fn evaluate_mapping_call(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        name: &str,
        source_id: &str,
        qualifier: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let source = source_model
            .get(source_id)
            .ok_or_else(|| format!("missing source element {source_id}"))?;
        let rules = self
            .rules
            .by_name(name)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let mut errors = Vec::new();
        for rule in rules {
            if !rule.source_matches(source) || !self.accepts(&rule, source_model, source, qualifier)
            {
                continue;
            }
            return runtime
                .get_mapped(&rule, source_model, source, qualifier, self)
                .map(|id| vec![id])
                .map_err(|error| error.to_string());
        }
        errors.push(format!(
            "mapping dependency {name} is not applicable to {}",
            source.metaclass()
        ));
        Err(errors.join("; "))
    }

    fn evaluate_factory_call(
        &mut self,
        runtime: &mut MappingRuntime,
        source_model: &V1Model,
        call: &ExtractedCall,
        environment: &EvalEnvironment,
    ) -> Result<String, String> {
        let units = self.units.by_name(&call.name);
        let factory = units
            .iter()
            .copied()
            .find(|unit| unit.requirement_type == "factory-unit")
            .ok_or_else(|| format!("missing factory {}", call.name))?;
        if self.active_factories.contains(&factory.clause) {
            return Err(format!("recursive factory call {}", factory.clause));
        }
        let parameter_names = factory
            .details
            .operations
            .iter()
            .find(|operation| operation.name == "create")
            .map(|operation| parameter_names(&operation.signature))
            .unwrap_or_default();
        let mut parameters = BTreeMap::new();
        for (index, name) in parameter_names.into_iter().enumerate() {
            let Some(expression) = call.arguments.get(index) else {
                parameters.insert(name, Value::Null);
                continue;
            };
            let value = resolve_source_value(expression, source_model, environment)
                .or_else(|| resolve_parameter(expression, environment))
                .unwrap_or_else(|| EvalValue::Json(argument_value(expression)));
            parameters.insert(name, value.into_json(false));
        }
        runtime
            .create_factory(factory, &parameters, self)
            .map_err(|error| error.to_string())
    }

    fn evaluate_condition(
        &self,
        condition: &str,
        source_model: &V1Model,
        environment: &EvalEnvironment,
        _qualifier: Option<&str>,
    ) -> Option<bool> {
        let normalized = condition.split_whitespace().collect::<Vec<_>>().join(" ");
        let condition = trim_outer_parentheses(&normalized);
        if condition == "true" {
            return Some(true);
        }
        if condition == "false" {
            return Some(false);
        }
        if let Some((left, right)) = split_top_level(condition, " or ") {
            let left = self.evaluate_condition(left, source_model, environment, None);
            let right = self.evaluate_condition(right, source_model, environment, None);
            return left.zip(right).map(|(left, right)| left || right);
        }
        if let Some((left, right)) = split_top_level(condition, " and ") {
            let left = self.evaluate_condition(left, source_model, environment, None);
            let right = self.evaluate_condition(right, source_model, environment, None);
            return left.zip(right).map(|(left, right)| left && right);
        }
        if let Some(rest) = condition.strip_prefix("not ") {
            return self
                .evaluate_condition(rest, source_model, environment, None)
                .map(|value| !value);
        }
        if let Some((left, right, equal)) = [
            split_top_level(condition, "<>").map(|(left, right)| (left, right, false)),
            split_top_level(condition, "=").map(|(left, right)| (left, right, true)),
        ]
        .into_iter()
        .flatten()
        .next()
        {
            let left = compare_value(left.trim(), source_model, environment)?;
            let right = compare_value(right.trim(), source_model, environment)?;
            return Some(if equal { left == right } else { left != right });
        }
        for (function, _) in [
            ("Helper.hasStereotypeApplied", true),
            ("hasStereotypeApplied", true),
        ] {
            let Some(arguments) = function_arguments(condition, function) else {
                continue;
            };
            let element = arguments
                .first()
                .and_then(|argument| {
                    source_value_ids(argument, source_model, environment)
                        .into_iter()
                        .next()
                })
                .and_then(|id| source_model.get(&id));
            let stereotype = arguments.get(1).and_then(|value| quoted_value(value));
            return Some(match (element, stereotype) {
                (Some(element), Some(stereotype)) => element
                    .has_stereotype(stereotype.rsplit("::").next().unwrap_or(stereotype).trim()),
                _ => false,
            });
        }
        if let Some((base, type_name)) = ocl_type_check(condition) {
            let matches = source_value_ids(base, source_model, environment)
                .into_iter()
                .any(|id| {
                    source_model
                        .get(&id)
                        .is_some_and(|element| source_type_matches(element, type_name))
                });
            return Some(matches);
        }
        if condition.contains("oclIsUndefined()") {
            let base = condition
                .split(".oclIsUndefined")
                .next()
                .unwrap_or(condition);
            let ids = source_value_ids(base, source_model, environment);
            return Some(ids.is_empty());
        }
        if condition.contains("->isEmpty()") {
            let base = condition.split("->isEmpty").next().unwrap_or(condition);
            return Some(source_value_ids(base, source_model, environment).is_empty());
        }
        if condition.contains("->notEmpty()") {
            let base = condition.split("->notEmpty").next().unwrap_or(condition);
            return Some(!source_value_ids(base, source_model, environment).is_empty());
        }
        None
    }
}

fn evaluate_helper_expression(
    expression: &str,
    source_model: &V1Model,
    environment: &EvalEnvironment,
) -> Option<(EvalValue, EvaluationCompleteness)> {
    let name = expression.strip_prefix("Helper.")?;
    let open = name.find('(')?;
    let function = &name[..open];
    let arguments = function_arguments(expression, &format!("Helper.{function}"))?;
    let scalar_argument = || {
        arguments.first().and_then(|argument| {
            resolve_source_value(argument, source_model, environment)
                .or_else(|| resolve_parameter(argument, environment))
                .map(|value| value.into_json(false))
        })
    };
    match function {
        "getID" | "createUUID" => {
            let id = arguments
                .first()
                .and_then(|argument| {
                    source_value_ids(argument, source_model, environment)
                        .into_iter()
                        .next()
                })
                .or_else(|| environment.source_id.clone())
                .unwrap_or_default();
            Some((
                EvalValue::Json(Value::String(id)),
                EvaluationCompleteness::Complete,
            ))
        }
        "getKerMLParameterDirectionKind"
        | "getKerMLFeatureDirectionKind"
        | "getFlowDirectionKind" => {
            let value = scalar_argument()?;
            let direction = value.as_str().unwrap_or("in");
            let mapped = match direction.trim_matches('\'').to_ascii_lowercase().as_str() {
                "out" | "return" => "out",
                "inout" => "inout",
                "none" => "in",
                _ => "in",
            };
            Some((
                EvalValue::Json(Value::String(mapped.into())),
                EvaluationCompleteness::Complete,
            ))
        }
        "getKerMLVisibilityKind" => {
            let value = scalar_argument()?;
            let visibility = value.as_str().unwrap_or("public");
            let mapped = match visibility.to_ascii_lowercase().as_str() {
                "private" => "private",
                "protected" => "protected",
                "package" => "private",
                _ => "public",
            };
            Some((
                EvalValue::Json(Value::String(mapped.into())),
                EvaluationCompleteness::Complete,
            ))
        }
        "getScalarValueType" => {
            let id = arguments.first().and_then(|argument| {
                source_value_ids(argument, source_model, environment)
                    .into_iter()
                    .next()
            })?;
            let primitive = source_model.get(&id).and_then(|element| {
                element
                    .type_primitive
                    .clone()
                    .or_else(|| (!element.name.is_empty()).then(|| element.name.clone()))
            });
            Some((
                EvalValue::Json(primitive.map_or(Value::Null, Value::String)),
                EvaluationCompleteness::Complete,
            ))
        }
        "getTagValue"
        | "getTagValueAsString"
        | "getTagValueAsElement"
        | "getTagValueAsElementColl"
        | "getTagValueAsStringColl" => {
            let source_ids = source_value_ids(arguments.first()?, source_model, environment);
            let source = source_model.get(source_ids.first()?)?;
            let stereotype = quoted_value(arguments.get(1)?)?
                .rsplit("::")
                .next()
                .unwrap_or(arguments.get(1)?);
            let tag = quoted_value(arguments.get(2)?)?;
            let application = source.stereotype(stereotype);
            let references = application
                .and_then(|application| application.ref_tags.get(tag))
                .cloned()
                .unwrap_or_default();
            if matches!(
                function,
                "getTagValueAsElement" | "getTagValueAsElementColl"
            ) && !references.is_empty()
            {
                return Some((
                    EvalValue::SourceIds(references),
                    EvaluationCompleteness::Complete,
                ));
            }
            let value = application
                .and_then(|application| application.tags.get(tag))
                .cloned();
            let collection = function.ends_with("Coll");
            Some((
                EvalValue::Json(match (value, collection) {
                    (Some(value), true) => Value::Array(
                        value
                            .split_whitespace()
                            .map(|item| Value::String(item.into()))
                            .collect(),
                    ),
                    (Some(value), false) => Value::String(value),
                    (None, true) => Value::Array(Vec::new()),
                    (None, false) => Value::Null,
                }),
                EvaluationCompleteness::Complete,
            ))
        }
        "getMultiplicityRangeByName" => Some((
            EvalValue::Json(Value::String(
                quoted_value(arguments.first()?)
                    .unwrap_or(arguments.first()?)
                    .to_string(),
            )),
            EvaluationCompleteness::Partial(vec![format!(
                "multiplicity library lookup {} is not resolved to a target element",
                arguments.first()?
            )]),
        )),
        _ => None,
    }
}

impl MappingEvaluator for ContractEvaluator {
    fn initialize(
        &mut self,
        initializer: &Part2bRequirement,
        target: &mut CanonicalElement,
    ) -> Result<(), String> {
        let _result = self.units.initialize(initializer, target)?;
        target
            .properties
            .insert("elementId".into(), Value::String(target.id.clone()));
        Ok(())
    }

    fn accepts(
        &mut self,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        source: &V1Element,
        qualifier: Option<&str>,
    ) -> bool {
        if !rule.blocked_markers().is_empty() {
            self.record_filter_rejection(rule);
            return false;
        }
        let accepted = match &rule.filter {
            None => true,
            Some(filter) => {
                let expression = filter
                    .split_once("verified:")
                    .map(|(_, expression)| expression.trim())
                    .unwrap_or(filter.trim());
                self.evaluate_condition(
                    expression,
                    source_model,
                    &default_environment(source),
                    qualifier,
                )
                .unwrap_or(false)
            }
        };
        if !accepted {
            self.record_filter_rejection(rule);
        }
        accepted
    }

    fn populate(
        &mut self,
        runtime: &mut MappingRuntime,
        rule: &MappingRuleDefinition,
        source_model: &V1Model,
        source: &V1Element,
        qualifier: Option<&str>,
        target: &mut CanonicalElement,
    ) -> Result<(), String> {
        let requirement = self
            .units
            .by_clause(&rule.clause)
            .ok_or_else(|| format!("missing contract unit {}", rule.clause))?;
        let active_key = format!(
            "{}:{}:{}",
            rule.clause,
            source.xmi_id,
            qualifier.unwrap_or("")
        );
        if !self.active_mappings.insert(active_key.clone()) {
            return Err(format!("recursive mapping call {}", rule.clause));
        }
        let result = self.rule_evaluation(runtime, source_model, source, requirement, target);
        self.active_mappings.remove(&active_key);
        let result = result?;
        self.record_evidence(result);
        Ok(())
    }

    fn create_factory(
        &mut self,
        runtime: &mut MappingRuntime,
        factory: &Part2bRequirement,
        parameters: &BTreeMap<String, Value>,
        target: &mut CanonicalElement,
    ) -> Result<(), String> {
        // Factory bodies do not name a source element. Populate nested factories through an
        // empty model; any parameter element remains an explicit JSON reference.
        let source_model = V1Model {
            source_filename: "factory-parameters".into(),
            detected_dialect: crate::SourceDialect::OmgXmi,
            root_ids: Vec::new(),
            elements: BTreeMap::new(),
            diagrams: Vec::new(),
            skipped: Vec::new(),
        };
        let contract_factory = self
            .units
            .by_clause(&factory.clause)
            .ok_or_else(|| format!("missing factory contract unit {}", factory.clause))?;
        if !self
            .active_factories
            .insert(contract_factory.clause.clone())
        {
            return Err(format!(
                "recursive factory call {}",
                contract_factory.clause
            ));
        }
        let evidence = self.evaluate_factory_unit(
            runtime,
            &source_model,
            contract_factory,
            parameters,
            target,
        );
        self.active_factories.remove(&contract_factory.clause);
        let evidence = evidence?;
        self.record_evidence(evidence);
        Ok(())
    }
}

impl ContractEvaluator {
    fn record_filter_rejection(&mut self, rule: &MappingRuleDefinition) {
        if !self
            .evidence
            .rejected_filter_units
            .iter()
            .any(|clause| clause == &rule.clause)
        {
            self.evidence
                .rejected_filter_units
                .push(rule.clause.clone());
        }
    }

    fn record_evidence(&mut self, evidence: RuleEvidence) {
        if !self
            .evidence
            .rules
            .iter()
            .any(|row| row.clause == evidence.clause)
        {
            self.evidence.rules.push(evidence);
        }
    }
}

impl MappingRuleDefinition {
    fn blocked_markers(&self) -> &[String] {
        static EMPTY: Vec<String> = Vec::new();
        let Some(requirement) = crate::contract::part2b_contract()
            .requirements
            .iter()
            .find(|requirement| requirement.clause == self.clause)
        else {
            return &EMPTY;
        };
        &requirement.details.blocked_markers
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CallKind {
    Mapping,
    Factory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExtractedCall {
    name: String,
    kind: CallKind,
    arguments: Vec<String>,
    qualifier: Option<String>,
}

fn extract_calls(expression: &str) -> Vec<ExtractedCall> {
    let mut calls = Vec::new();
    let mut index = 0;
    while index < expression.len() {
        let mapping = expression[index..]
            .find(".getMapped(")
            .map(|offset| (index + offset, true));
        let mapping_collection = expression[index..]
            .find(".getMappedColl(")
            .map(|offset| (index + offset, true));
        let factory = expression[index..]
            .find(".create(")
            .map(|offset| (index + offset, false));
        let Some((marker, is_mapping)) = [mapping, mapping_collection, factory]
            .into_iter()
            .flatten()
            .min_by_key(|(offset, _)| *offset)
        else {
            break;
        };
        let before = &expression[index..marker];
        let start = before
            .rfind(|character: char| {
                !(character.is_ascii_alphanumeric() || character == '_' || character == ':')
            })
            .map(|offset| offset + 1)
            .unwrap_or(0);
        let name = expression[index + start..marker]
            .rsplit("::")
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let open = expression[marker + 1..]
            .find('(')
            .map(|value| marker + 1 + value);
        let Some(open) = open else {
            break;
        };
        let Some(close) = matching_delimiter(expression, open, '(', ')') else {
            break;
        };
        let arguments = split_arguments(&expression[open + 1..close]);
        let qualifier = if is_mapping && arguments.len() > 1 {
            Some(arguments[1..].join(","))
        } else {
            None
        };
        if !name.is_empty() {
            calls.push(ExtractedCall {
                name,
                kind: if is_mapping {
                    CallKind::Mapping
                } else {
                    CallKind::Factory
                },
                arguments,
                qualifier,
            });
        }
        index = close + 1;
    }
    calls
}

fn source_type_matches(element: &V1Element, expected: &str) -> bool {
    let expected = expected.rsplit("::").next().unwrap_or(expected).trim();
    let actual = element.metaclass();
    if expected == actual || expected == "Element" {
        return true;
    }
    match expected {
        "NamedElement" => !matches!(
            actual,
            "Element" | "Relationship" | "Comment" | "ParameterMembership"
        ),
        "Classifier" => matches!(
            actual,
            "Class"
                | "Association"
                | "AssociationClass"
                | "DataType"
                | "PrimitiveType"
                | "Enumeration"
                | "Signal"
                | "Interface"
                | "Actor"
                | "UseCase"
                | "Artifact"
                | "Component"
                | "Node"
        ),
        "Type" => matches!(
            actual,
            "Class"
                | "Association"
                | "AssociationClass"
                | "DataType"
                | "PrimitiveType"
                | "Enumeration"
                | "Signal"
                | "Interface"
        ),
        "TypedElement" => matches!(
            actual,
            "Property"
                | "Port"
                | "Parameter"
                | "Pin"
                | "InputPin"
                | "OutputPin"
                | "ValuePin"
                | "ActionInputPin"
                | "ActivityParameterNode"
                | "ExpansionNode"
                | "ObjectNode"
                | "InstanceSpecification"
        ),
        "MultiplicityElement" => matches!(
            actual,
            "Property"
                | "Port"
                | "Parameter"
                | "Pin"
                | "InputPin"
                | "OutputPin"
                | "ValuePin"
                | "Operation"
                | "ConnectorEnd"
        ),
        "Behavior" => matches!(
            actual,
            "Activity" | "StateMachine" | "Interaction" | "OpaqueBehavior" | "FunctionBehavior"
        ),
        "ActivityNode" => matches!(
            actual,
            "Action"
                | "Pin"
                | "InputPin"
                | "OutputPin"
                | "ValuePin"
                | "ActionInputPin"
                | "ActivityParameterNode"
                | "InitialNode"
                | "ActivityFinalNode"
                | "FlowFinalNode"
                | "DecisionNode"
                | "MergeNode"
                | "ForkNode"
                | "JoinNode"
                | "ControlFlow"
                | "ObjectFlow"
                | "CallBehaviorAction"
                | "CallOperationAction"
                | "OpaqueAction"
                | "AcceptEventAction"
                | "SendSignalAction"
                | "StructuredActivityNode"
                | "LoopNode"
                | "SequenceNode"
        ),
        "Action" => actual.ends_with("Action") || actual.ends_with("Node"),
        "Pin" => matches!(
            actual,
            "Pin" | "InputPin" | "OutputPin" | "ValuePin" | "ActionInputPin"
        ),
        "Feature" => matches!(actual, "Property" | "Port" | "ConnectorEnd"),
        "BehavioralFeature" => matches!(actual, "Operation" | "Reception"),
        "DirectedRelationship" => matches!(
            actual,
            "Generalization"
                | "Dependency"
                | "Abstraction"
                | "Realization"
                | "InformationFlow"
                | "Include"
                | "Extend"
                | "Transition"
        ),
        "Relationship" => {
            !element.kind_label().contains("Element")
                && matches!(
                    actual,
                    "Association"
                        | "AssociationClass"
                        | "Connector"
                        | "Dependency"
                        | "Abstraction"
                        | "Realization"
                        | "InformationFlow"
                        | "Generalization"
                        | "Include"
                        | "Extend"
                        | "Transition"
                        | "ControlFlow"
                        | "ObjectFlow"
                        | "Message"
                )
        }
        _ => false,
    }
}

trait KindLabel {
    fn kind_label(&self) -> String;
}

impl KindLabel for V1Element {
    fn kind_label(&self) -> String {
        self.metaclass().to_string()
    }
}

fn default_environment(source: &V1Element) -> EvalEnvironment {
    let mut environment = EvalEnvironment {
        source_id: Some(source.xmi_id.clone()),
        ..EvalEnvironment::default()
    };
    environment.variables.insert(
        "from".into(),
        EvalValue::SourceIds(vec![source.xmi_id.clone()]),
    );
    environment.variables.insert(
        "src".into(),
        EvalValue::SourceIds(vec![source.xmi_id.clone()]),
    );
    environment
}

fn strip_expression_prefix(body: &str) -> &str {
    let body = body.trim();
    for marker in [". Set{", ". Set{ ", ". Sequence{"] {
        if let Some(index) = body.find(marker) {
            return body[index + 2..].trim();
        }
    }
    body
}

fn simple_value(body: &str) -> Option<Value> {
    let body = trim_outer_parentheses(body.trim());
    match body {
        "true" => Some(Value::Bool(true)),
        "false" => Some(Value::Bool(false)),
        "null" | "invalid" => Some(Value::Null),
        "Set{}" | "OrderedSet{}" | "Sequence{}" => Some(Value::Array(Vec::new())),
        _ if body.starts_with('\'') && body.ends_with('\'') => {
            Some(Value::String(unescape_ocl_string(body)?))
        }
        _ if body.parse::<i64>().is_ok() => Some(json!(body.parse::<i64>().ok()?)),
        _ if body.parse::<f64>().is_ok() => Some(json!(body.parse::<f64>().ok()?)),
        _ => None,
    }
}

fn simple_collection_value(body: &str) -> Option<EvalValue> {
    let body = trim_outer_parentheses(body.trim());
    let inner = [
        body.strip_prefix("Set{"),
        body.strip_prefix("OrderedSet{"),
        body.strip_prefix("Sequence{"),
    ]
    .into_iter()
    .flatten()
    .next()?
    .strip_suffix('}')?;
    let items = split_arguments(inner);
    let values = items
        .into_iter()
        .map(|item| {
            simple_value(&item)
                .or_else(|| enum_literal(&item).map(Value::String))
                .ok_or(())
        })
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some(EvalValue::Json(Value::Array(values)))
}

fn enum_literal(body: &str) -> Option<String> {
    let body = trim_outer_parentheses(body.trim());
    let name = body.rsplit("::").next()?.trim();
    (body.contains("Kind::") || body.contains("DirectionKind::")).then(|| {
        name.strip_prefix("_'")
            .and_then(|value| value.strip_suffix('\''))
            .unwrap_or_else(|| name.trim_matches('\''))
            .to_string()
    })
}

fn quoted_value(value: &str) -> Option<&str> {
    let value = value.trim();
    (value.starts_with('\'') && value.ends_with('\'')).then(|| &value[1..value.len() - 1])
}

fn unescape_ocl_string(value: &str) -> Option<String> {
    let inner = quoted_value(value)?;
    Some(inner.replace("''", "'").replace("\\n", "\n"))
}

fn trim_outer_parentheses(mut value: &str) -> &str {
    loop {
        let trimmed = value.trim();
        if !(trimmed.starts_with('(') && trimmed.ends_with(')')) {
            return trimmed;
        }
        if matching_delimiter(trimmed, 0, '(', ')') == Some(trimmed.len() - 1) {
            value = &trimmed[1..trimmed.len() - 1];
        } else {
            return trimmed;
        }
    }
}

fn split_if_expression(expression: &str) -> Option<(&str, &str, &str)> {
    let expression = expression.trim();
    if !expression.starts_with("if ") {
        return None;
    }
    let then = find_keyword_top_level(expression, "then", 3)?;
    let else_at = find_keyword_top_level(expression, "else", then + 4)?;
    let endif = find_keyword_top_level(expression, "endif", else_at + 4)?;
    Some((
        expression[3..then].trim(),
        expression[then + 4..else_at].trim(),
        expression[else_at + 4..endif].trim(),
    ))
}

fn split_let_expression(expression: &str) -> Option<(&str, &str, &str)> {
    let expression = expression.trim();
    if !expression.starts_with("let ") {
        return None;
    }
    let in_at = find_keyword_top_level(expression, "in", 4)?;
    let assignment = expression[4..in_at].trim();
    let equal = find_character_top_level(assignment, '=')?;
    let declaration = assignment[..equal].trim();
    let name = declaration
        .split_once(':')
        .map(|(name, _)| name)
        .unwrap_or(declaration)
        .trim();
    Some((
        name,
        assignment[equal + 1..].trim(),
        expression[in_at + 2..].trim(),
    ))
}

fn find_keyword_top_level(value: &str, keyword: &str, from: usize) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut depth_paren = 0usize;
    let mut depth_brace = 0usize;
    let mut index = from;
    while index + keyword.len() <= bytes.len() {
        match bytes[index] {
            b'(' => depth_paren += 1,
            b')' => depth_paren = depth_paren.saturating_sub(1),
            b'{' => depth_brace += 1,
            b'}' => depth_brace = depth_brace.saturating_sub(1),
            _ => {}
        }
        if depth_paren == 0
            && depth_brace == 0
            && value[index..].starts_with(keyword)
            && (index == 0 || !bytes[index - 1].is_ascii_alphanumeric())
            && (index + keyword.len() == bytes.len()
                || !bytes[index + keyword.len()].is_ascii_alphanumeric())
        {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn find_character_top_level(value: &str, wanted: char) -> Option<usize> {
    let mut depth = 0usize;
    for (index, character) in value.char_indices() {
        match character {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            _ if character == wanted && depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

fn split_top_level<'a>(value: &'a str, separator: &str) -> Option<(&'a str, &'a str)> {
    let bytes = value.as_bytes();
    let mut depth = 0usize;
    let mut index = 0;
    while index + separator.len() <= bytes.len() {
        match bytes[index] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && value[index..].starts_with(separator) {
            return Some((&value[..index], &value[index + separator.len()..]));
        }
        index += 1;
    }
    None
}

fn matching_delimiter(value: &str, open: usize, left: char, right: char) -> Option<usize> {
    let mut depth = 0usize;
    for (index, character) in value.char_indices().skip_while(|(index, _)| *index < open) {
        if character == left {
            depth += 1;
        } else if character == right {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

fn split_arguments(arguments: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    for (index, character) in arguments.char_indices() {
        match character {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                result.push(arguments[start..index].trim().to_string());
                start = index + 1;
            }
            _ => {}
        }
    }
    let tail = arguments[start..].trim();
    if !tail.is_empty() {
        result.push(tail.to_string());
    }
    result
}

fn function_arguments(expression: &str, function: &str) -> Option<Vec<String>> {
    let start = expression.find(function)?;
    let open = expression[start + function.len()..].find('(')? + start + function.len();
    let close = matching_delimiter(expression, open, '(', ')')?;
    Some(split_arguments(&expression[open + 1..close]))
}

fn parameter_names(signature: &str) -> Vec<String> {
    let Some(open) = signature.find('(') else {
        return Vec::new();
    };
    let Some(close) = matching_delimiter(signature, open, '(', ')') else {
        return Vec::new();
    };
    split_arguments(&signature[open + 1..close])
        .into_iter()
        .filter_map(|argument| {
            argument.split_once(':').map(|(name, _)| {
                name.trim()
                    .strip_prefix("in ")
                    .unwrap_or(name.trim())
                    .trim()
                    .to_string()
            })
        })
        .collect()
}

fn resolve_parameter(expression: &str, environment: &EvalEnvironment) -> Option<EvalValue> {
    environment
        .variables
        .get(trim_outer_parentheses(expression.trim()))
        .cloned()
        .and_then(|value| (!matches!(value, EvalValue::SourceIds(_))).then_some(value))
        .or_else(|| {
            environment
                .variables
                .get(trim_outer_parentheses(expression.trim()))
                .cloned()
        })
}

fn resolve_source_value(
    expression: &str,
    source_model: &V1Model,
    environment: &EvalEnvironment,
) -> Option<EvalValue> {
    let expression = trim_outer_parentheses(expression.trim());
    if let Some(base) = expression
        .strip_prefix("Set{")
        .and_then(|value| value.strip_suffix('}'))
    {
        let values = split_arguments(base);
        if values.is_empty() {
            return Some(EvalValue::Json(Value::Array(Vec::new())));
        }
    }
    let ids = source_value_ids(expression, source_model, environment);
    if !ids.is_empty() {
        return Some(EvalValue::SourceIds(ids));
    }
    let mut value_expression = expression;
    while let Some((base, _)) = value_expression
        .strip_suffix("->first()")
        .map(|base| (base, ()))
    {
        value_expression = base;
    }
    let (base, property) = value_expression.rsplit_once('.')?;
    let base_ids = source_value_ids(base, source_model, environment);
    let element = base_ids.first().and_then(|id| source_model.get(id))?;
    source_scalar(element, property).map(EvalValue::Json)
}

fn source_value_ids(
    expression: &str,
    source_model: &V1Model,
    environment: &EvalEnvironment,
) -> Vec<String> {
    let mut expression = trim_outer_parentheses(expression.trim());
    if let Some(base) = expression.strip_suffix("->first()") {
        let mut ids = source_value_ids(base, source_model, environment);
        ids.truncate(1);
        return ids;
    }
    if let Some(base) = expression.strip_suffix("->asSet()") {
        expression = base;
    }
    if let Some(index) = expression.find("->select(") {
        let base = source_value_ids(&expression[..index], source_model, environment);
        let tail = &expression[index + "->select".len()..];
        let expected = tail
            .find("oclIsKindOf(")
            .or_else(|| tail.find("oclIsTypeOf("))
            .and_then(|offset| {
                function_arguments(&tail[offset..], "oclIsKindOf")
                    .or_else(|| function_arguments(&tail[offset..], "oclIsTypeOf"))
            })
            .and_then(|arguments| arguments.first().cloned());
        return base
            .into_iter()
            .filter(|id| {
                expected.as_deref().is_none_or(|expected| {
                    source_model
                        .get(id)
                        .is_some_and(|element| source_type_matches(element, expected))
                })
            })
            .collect();
    }
    if let Some(dot) = expression.rfind(".get(") {
        if let Some(close) = expression[dot + 5..].find(')') {
            if let Ok(index) = expression[dot + 5..dot + 5 + close].trim().parse::<usize>() {
                return source_value_ids(&expression[..dot], source_model, environment)
                    .get(index)
                    .cloned()
                    .into_iter()
                    .collect();
            }
        }
    }
    if let Some((base, property)) = expression.rsplit_once('.') {
        let ids = source_value_ids(base, source_model, environment);
        return ids
            .into_iter()
            .flat_map(|id| {
                source_model
                    .get(&id)
                    .map(|element| source_references(element, property))
                    .unwrap_or_default()
            })
            .collect();
    }
    environment
        .variables
        .get(expression)
        .and_then(|value| match value {
            EvalValue::SourceIds(ids) => Some(ids.clone()),
            _ => None,
        })
        .unwrap_or_else(|| {
            source_model
                .get(expression)
                .map(|element| vec![element.xmi_id.clone()])
                .unwrap_or_default()
        })
}

fn source_scalar(element: &V1Element, property: &str) -> Option<Value> {
    let string = match property {
        "name" | "declaredName" => Some(element.name.clone()),
        "elementId" | "xmiId" => Some(element.xmi_id.clone()),
        "body" => element
            .comment_body
            .clone()
            .or_else(|| element.body_text.clone()),
        "visibility" => Some(element.visibility.clone()),
        "lower" => element.lower.clone(),
        "upper" => element.upper.clone(),
        "defaultValue" => element.default_value.clone(),
        "guard" => element.guard_expr.clone(),
        "effect" => element.effect_text.clone(),
        "messageSort" => element.message_sort.clone(),
        "language" => element.attributes.get("language").cloned(),
        _ => element.attributes.get(property).cloned(),
    };
    if let Some(string) = string {
        if matches!(property, "lower" | "upper") {
            return string
                .parse::<i64>()
                .ok()
                .map(Value::from)
                .or(Some(Value::String(string)));
        }
        return Some(Value::String(string));
    }
    match property {
        "isAbstract" => Some(Value::Bool(element.is_abstract)),
        "isConjugated" => Some(Value::Bool(element.is_conjugated)),
        "isService" => Some(Value::Bool(element.is_service)),
        "isComposite" => Some(Value::Bool(
            element.aggregation == crate::v1_ir::AggregationKind::Composite,
        )),
        _ => None,
    }
}

fn source_references(element: &V1Element, property: &str) -> Vec<String> {
    match property {
        "owner" => element.owner_id.clone().into_iter().collect(),
        "ownedElement" | "ownedMember" | "ownedEnd" => element.children_ids.clone(),
        "type" => element.type_ref.clone().into_iter().collect(),
        "source" | "client" => {
            if element.client_ids.is_empty() {
                element.source_id.clone().into_iter().collect()
            } else {
                element.client_ids.clone()
            }
        }
        "target" | "supplier" => {
            if element.supplier_ids.is_empty() {
                element.target_id.clone().into_iter().collect()
            } else {
                element.supplier_ids.clone()
            }
        }
        "general" => element.general_ids.clone(),
        "memberEnd" | "member" => element.member_end_ids.clone(),
        "classifier" => element.classifier_ids.clone(),
        "conveyed" => element.conveyed_ids.clone(),
        "represented" => element.represented_ids.clone(),
        "annotatedElement" => element.annotated_ids.clone(),
        "covered" => element.covered_ids.clone(),
        "event" => element.trigger_event_id.clone().into_iter().collect(),
        "behavior" => element.behavior_ref_id.clone().into_iter().collect(),
        "signal" => element.signal_ref_id.clone().into_iter().collect(),
        "represent" | "represents" => element.represents_id.clone().into_iter().collect(),
        "sendEvent" => element.send_event_id.clone().into_iter().collect(),
        "receiveEvent" => element.receive_event_id.clone().into_iter().collect(),
        "specification" => element
            .properties
            .get(property)
            .into_iter()
            .flatten()
            .filter_map(|value| match value {
                V1Value::Owned(id) | V1Value::Reference { target: id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect(),
        _ => element
            .properties
            .get(property)
            .into_iter()
            .flatten()
            .filter_map(|value| match value {
                V1Value::Owned(id) | V1Value::Reference { target: id, .. } => Some(id.clone()),
                V1Value::Literal(value) if value.starts_with('#') => {
                    Some(value.trim_start_matches('#').to_string())
                }
                _ => None,
            })
            .collect(),
    }
}

fn ocl_type_check(expression: &str) -> Option<(&str, &str)> {
    let (base, suffix) = expression.split_once(".oclIs")?;
    let open = suffix.find('(')?;
    let close = suffix[open + 1..].find(')')? + open + 1;
    let type_name = suffix[open + 1..close]
        .trim()
        .strip_prefix("UML::")
        .unwrap_or(suffix[open + 1..close].trim());
    Some((base, type_name))
}

fn compare_value(
    expression: &str,
    source_model: &V1Model,
    environment: &EvalEnvironment,
) -> Option<Value> {
    if let Some(value) = simple_value(expression) {
        return Some(value);
    }
    if let Some(enum_value) = enum_literal(expression) {
        return Some(Value::String(enum_value));
    }
    if let Some(EvalValue::Json(value)) =
        resolve_source_value(expression, source_model, environment)
    {
        return Some(value);
    }
    let ids = source_value_ids(expression, source_model, environment);
    (!ids.is_empty()).then(|| Value::String(ids[0].clone()))
}

fn argument_value(expression: &str) -> Value {
    simple_value(expression)
        .or_else(|| enum_literal(expression).map(Value::String))
        .unwrap_or_else(|| Value::String(expression.trim().to_string()))
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Null => String::new(),
        _ => value.to_string(),
    }
}

fn combine_incomplete(
    first: EvaluationCompleteness,
    second: EvaluationCompleteness,
) -> EvaluationCompleteness {
    let mut reasons = Vec::new();
    if let EvaluationCompleteness::Partial(mut first) = first {
        reasons.append(&mut first);
    }
    if let EvaluationCompleteness::Partial(mut second) = second {
        reasons.append(&mut second);
    }
    if reasons.is_empty() {
        EvaluationCompleteness::Complete
    } else {
        EvaluationCompleteness::Partial(reasons)
    }
}

fn partial_expression_reasons(expression: &str) -> Vec<String> {
    [
        (
            "Helper.",
            "helper operation is not represented by a target lookup",
        ),
        (
            "->collect",
            "collection collect navigation is structurally approximated",
        ),
        (
            "->select",
            "collection select navigation is structurally approximated",
        ),
        (
            "->reject",
            "collection reject navigation is structurally approximated",
        ),
        (
            "->forAll",
            "collection universal quantifier is structurally approximated",
        ),
        (
            "->exists",
            "collection existential quantifier is structurally approximated",
        ),
        ("->append", "ordered append semantics are not preserved"),
        ("OrderedSet", "ordered-set semantics are not preserved"),
        ("Sequence{", "sequence semantics are not preserved"),
        (
            "self.oclAsType",
            "mapping self-state inheritance is structurally approximated",
        ),
        (
            "allInstances",
            "metamodel all-instances lookup is unresolved",
        ),
        ("->any(", "metamodel collection lookup is unresolved"),
    ]
    .into_iter()
    .filter(|(marker, _)| expression.contains(marker))
    .map(|(marker, reason)| format!("{reason}: {marker}"))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MigrateOptions;

    fn model() -> V1Model {
        crate::loader::load_v1_xml(
            "contract.xmi",
            r#"
                <uml:Model
                    xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
                    xmlns:uml="http://www.omg.org/spec/UML/20161101"
                    xmi:type="uml:Model" xmi:id="root" name="Root">
                    <packagedElement xmi:type="uml:Package" xmi:id="pkg" name="Pkg">
                        <packagedElement xmi:type="uml:Class" xmi:id="block" name="Vehicle">
                            <ownedAttribute xmi:type="uml:Property" xmi:id="mass"
                                name="mass" type="integer"/>
                        </packagedElement>
                    </packagedElement>
                </uml:Model>
            "#,
            &MigrateOptions::default(),
            false,
        )
        .expect("contract source")
    }

    #[test]
    fn contract_evaluator_executes_simple_mapping_operations_and_factories() {
        let source_model = model();
        let source = source_model.get("mass").expect("property");
        let mut evaluator = ContractEvaluator::from_contract();
        let registry = MappingRuleRegistry::from_contract();
        let rule = registry
            .by_name("DefaultValue_Mapping")
            .into_iter()
            .next()
            .expect("property mapping")
            .clone();
        let mut runtime = MappingRuntime::default();
        let target = runtime
            .get_mapped(&rule, &source_model, source, None, &mut evaluator)
            .expect("contract mapping");
        assert!(runtime.target.read(&target).is_some());
        assert!(!evaluator.evidence().rules.is_empty());

        let factory = crate::contract::factory_units()
            .find(|factory| factory.name == "LiteralString_Factory")
            .expect("factory");
        let created = runtime
            .create_factory(
                factory,
                &BTreeMap::from([("string".to_string(), Value::String("hello".to_string()))]),
                &mut evaluator,
            )
            .expect("factory target");
        assert_eq!(
            runtime
                .target
                .read(&created)
                .expect("created factory")
                .metaclass,
            "LiteralString"
        );
    }

    #[test]
    fn stereotype_filters_are_evaluated_from_source_metadata() {
        let source_model = crate::loader::load_v1_xml(
            "stereotype.xmi",
            r#"
                <xmi:XMI
                    xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
                    xmlns:uml="http://www.omg.org/spec/UML/20161101"
                    xmlns:Blocks="http://SysML/Blocks">
                    <uml:Model xmi:type="uml:Model" xmi:id="root" name="Root">
                        <packagedElement xmi:type="uml:Class" xmi:id="block" name="Vehicle"/>
                    </uml:Model>
                    <Blocks:Block xmi:id="app" base_Class="block"/>
                </xmi:XMI>
            "#,
            &MigrateOptions::default(),
            false,
        )
        .expect("stereotyped source");
        let source = source_model.get("block").expect("class");
        assert!(source.has_stereotype("block"));
        let rule = MappingRuleRegistry::from_contract()
            .rules()
            .find(|rule| {
                rule.name.contains("Block")
                    && rule
                        .filter
                        .as_deref()
                        .is_some_and(|filter| filter.contains("hasStereotypeApplied"))
                    && rule.source_type == "Class"
            })
            .expect("block filter rule")
            .clone();
        let mut evaluator = ContractEvaluator::from_contract();
        assert!(evaluator.accepts(&rule, &source_model, source, None));
    }

    #[test]
    fn extracted_calls_handle_nested_mapping_and_factory_dependencies() {
        let expression = "Set{One_Mapping.getMapped(from), Two_Factory.create('x'), Three_Mapping.getMappedColl(from.owner)}";
        let calls = extract_calls(expression);
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].name, "One_Mapping");
        assert_eq!(calls[1].name, "Two_Factory");
        assert_eq!(calls[2].arguments, vec!["from.owner"]);
    }

    #[test]
    fn helper_and_collection_wrappers_cannot_erase_partial_evidence() {
        let reasons = partial_expression_reasons(
            "Helper.actionOwnedRelationship(from)->append(ParameterMembership_Mapping.getMapped(from))",
        );
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains("helper operation"))
        );
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains("ordered append"))
        );
    }

    #[test]
    fn every_initializer_and_factory_unit_executes_through_the_contract_runtime() {
        let mut evaluator = ContractEvaluator::from_contract();
        for initializer in crate::contract::initializer_units() {
            let target_type = initializer
                .details
                .target_type
                .as_deref()
                .expect("initializer target");
            let mut target = CanonicalElement::new(initializer.clause.clone(), target_type);
            evaluator
                .initialize(initializer, &mut target)
                .unwrap_or_else(|error| panic!("{}: {error}", initializer.clause));
        }

        for factory in crate::contract::factory_units() {
            let parameters = factory
                .details
                .operations
                .iter()
                .find(|operation| operation.name == "create")
                .map(|operation| parameter_names(&operation.signature))
                .unwrap_or_default()
                .into_iter()
                .map(|name| (name, Value::String("argument".into())))
                .collect();
            let mut runtime = MappingRuntime::default();
            runtime
                .create_factory(factory, &parameters, &mut evaluator)
                .unwrap_or_else(|error| panic!("{}: {error}", factory.clause));
        }
        assert_eq!(
            evaluator
                .evidence()
                .rules
                .iter()
                .filter(|rule| rule.name.ends_with("_Factory"))
                .count(),
            43
        );
    }

    #[test]
    fn every_mapping_operation_is_executable_or_records_partial_evidence() {
        let mut evaluator = ContractEvaluator::from_contract();
        let mut source_models = BTreeMap::new();
        for requirement in crate::contract::mapping_rules() {
            let source_type = requirement
                .details
                .source_type
                .as_deref()
                .expect("mapping source");
            let source_model = source_models
                .entry(source_type.to_string())
                .or_insert_with(|| synthetic_source_model(source_type));
            let source = if source_type == "Model" {
                source_model.get("source-model").expect("model source")
            } else {
                source_model
                    .get("source-element")
                    .unwrap_or_else(|| panic!("{} source {source_type}", requirement.clause))
            };
            let rule =
                MappingRuleDefinition::from_requirement(requirement).expect("mapping definition");
            let mut target = CanonicalElement::new(
                format!("target-{}", requirement.clause),
                rule.target_type.clone(),
            );
            let mut runtime = MappingRuntime::default();
            evaluator
                .populate(&mut runtime, &rule, source_model, source, None, &mut target)
                .unwrap_or_else(|error| panic!("{}: {error}", requirement.clause));
        }
        let mapping_clauses = crate::contract::mapping_rules()
            .map(|requirement| requirement.clause.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let evaluated_mapping_rules = evaluator
            .evidence()
            .rules
            .iter()
            .filter(|rule| mapping_clauses.contains(&rule.clause))
            .count();
        assert_eq!(evaluated_mapping_rules, 782);
        assert!(evaluator.evidence().complete_rule_count() < evaluator.evidence().rules.len());
    }

    #[test]
    fn public_contract_transform_produces_a_valid_canonical_parameter_target() {
        let source_model = crate::loader::load_v1_xml(
            "parameter.xmi",
            r#"
                <uml:Model
                    xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
                    xmlns:uml="http://www.omg.org/spec/UML/20161101"
                    xmi:type="uml:Model" xmi:id="root" name="Root">
                    <ownedParameter xmi:type="uml:Parameter" xmi:id="parameter"
                        name="input" direction="in"/>
                </uml:Model>
            "#,
            &MigrateOptions::default(),
            false,
        )
        .expect("parameter model");
        let result = transform_v1_to_canonical(&source_model).expect("canonical transform");
        assert!(result.model.validate().is_empty());
        let parameter = result
            .model
            .elements
            .values()
            .find(|element| {
                element.metaclass == "ReferenceUsage" && element.name.as_deref() == Some("input")
            })
            .expect("mapped parameter");
        assert_eq!(
            parameter
                .properties
                .get("direction")
                .and_then(Value::as_str),
            Some("in")
        );
        assert!(
            result
                .evidence
                .rules
                .iter()
                .any(|rule| rule.name == "Parameter_Mapping")
        );
    }

    fn synthetic_source_model(source_type: &str) -> V1Model {
        let child = if source_type == "Model" {
            String::new()
        } else {
            format!(
                "<packagedElement xmi:type=\"uml:{source_type}\" xmi:id=\"source-element\" name=\"Source\"/>"
            )
        };
        let options = MigrateOptions {
            skip_tool_profiles: false,
            ..MigrateOptions::default()
        };
        crate::loader::load_v1_xml(
            &format!("{source_type}.xmi"),
            &format!(
                r#"<uml:Model
                    xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
                    xmlns:uml="http://www.omg.org/spec/UML/20161101"
                    xmi:type="uml:Model" xmi:id="source-model" name="Root">
                    {child}
                </uml:Model>"#
            ),
            &options,
            false,
        )
        .expect("synthetic source")
    }
}

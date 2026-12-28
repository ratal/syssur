use std::collections::{BTreeMap, BTreeSet};

use sysmlv2_model::check::IMPLEMENTED_NORMATIVE_SEMANTIC_RULES;
use sysmlv2_syntax::check::IMPLEMENTED_NORMATIVE_VALIDATION_RULES;
use syssur_lang::SysmlEngine;
use syssur_model::{DiagnosticSeverity, RelationshipKind};

const PHASE4_CASES: &str =
    include_str!("../../../tools/omg-conformance/semantic_phase4_cases.json");

fn with_unique_root_package(source: &str, name: &str) -> String {
    let Some(package) = source.find("package ") else {
        return source.to_string();
    };
    let name_start = package + "package ".len();
    let name_end = source[name_start..]
        .find(|character: char| !character.is_alphanumeric() && character != '_')
        .map_or(source.len(), |offset| name_start + offset);
    format!(
        "{}package {name}{}",
        &source[..package],
        &source[name_end..]
    )
}

fn registered_normative_rules() -> BTreeSet<&'static str> {
    IMPLEMENTED_NORMATIVE_VALIDATION_RULES
        .iter()
        .chain(IMPLEMENTED_NORMATIVE_SEMANTIC_RULES)
        .copied()
        .collect()
}

#[test]
fn registered_part2a_rules_have_positive_and_violating_fixtures() {
    let registry: serde_json::Value = serde_json::from_str(PHASE4_CASES).unwrap();
    let cases = registry["cases"].as_array().unwrap();
    let mut rules = BTreeSet::new();
    let mut positive_files = BTreeMap::new();
    let mut violating_files = BTreeMap::new();
    assert_eq!(cases.len(), 52, "Phase 4 exact-rule census changed");

    for (index, case) in cases.iter().enumerate() {
        let rule = case["rule"].as_str().unwrap();
        let extension = case["dialect"].as_str().unwrap_or("sysml");
        assert!(
            matches!(extension, "sysml" | "kerml"),
            "{rule}: unknown fixture dialect {extension}"
        );
        assert!(rules.insert(rule), "duplicate Phase 4 rule {rule}");
        assert!(
            case["requirement_ids"]
                .as_array()
                .is_some_and(|ids| !ids.is_empty()),
            "{rule}: no Part 2a requirement address"
        );

        let positive = case["positive"].as_str().unwrap();
        let violating = case["violating"].as_str().unwrap();
        assert_ne!(positive, violating, "{rule}: fixtures are not independent");
        positive_files.insert(
            format!("positive_{index:02}.{extension}"),
            positive.replacen("package P", &format!("package Phase4Positive{index:02}"), 1),
        );
        violating_files.insert(
            format!("violating_{index:02}.{extension}"),
            violating.replacen(
                "package P",
                &format!("package Phase4Violating{index:02}"),
                1,
            ),
        );
    }

    let positive_diagnostics = SysmlEngine::parse_workspace(&positive_files)
        .graph
        .diagnostics;
    let violating_diagnostics = SysmlEngine::parse_workspace(&violating_files)
        .graph
        .diagnostics;
    for (index, case) in cases.iter().enumerate() {
        let rule = case["rule"].as_str().unwrap();
        let extension = case["dialect"].as_str().unwrap_or("sysml");
        let positive_file = format!("positive_{index:02}.{extension}");
        let violating_file = format!("violating_{index:02}.{extension}");
        let positive_for_case: Vec<_> = positive_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.span.file == positive_file)
            .collect();
        assert!(
            positive_for_case
                .iter()
                .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error),
            "{rule}: positive fixture is not legal: {positive_for_case:?}"
        );
        assert!(
            positive_for_case
                .iter()
                .all(|diagnostic| diagnostic.rule.as_deref() != Some(rule)),
            "{rule}: positive fixture emitted the target diagnostic: {positive_for_case:?}"
        );
        assert!(
            violating_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == violating_file)
                .filter_map(|diagnostic| diagnostic.rule.as_deref())
                .any(|observed| observed == rule),
            "{rule}: violating fixture did not emit the exact registered rule: {:#?}",
            violating_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == violating_file)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn registered_rules_without_exact_inventory_dispatch_probe_fixtures() {
    let registry: serde_json::Value = serde_json::from_str(PHASE4_CASES).unwrap();
    let exact_rules: BTreeSet<&str> = registry["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| case["rule"].as_str().unwrap())
        .collect();
    let probes = registry["dispatch_probes"].as_array().unwrap();
    let mut positive_files = BTreeMap::new();
    let mut violating_files = BTreeMap::new();
    let mut probe_rules = BTreeSet::new();
    assert_eq!(probes.len(), 50, "Phase 4 dispatch probe census changed");

    for (index, probe) in probes.iter().enumerate() {
        let rule = probe["rule"].as_str().unwrap();
        let extension = probe["dialect"].as_str().unwrap();
        assert!(probe_rules.insert(rule), "duplicate Phase 4 probe {rule}");
        assert!(
            !exact_rules.contains(rule),
            "{rule}: dispatch probe duplicates exact-inventory evidence"
        );
        assert!(
            probe.get("requirement_ids").is_none(),
            "{rule}: unsupported probe was labeled as requirement evidence"
        );
        assert_ne!(
            probe["positive"], probe["violating"],
            "{rule}: fixtures are not independent"
        );
        positive_files.insert(
            format!("probe_positive_{index:02}.{extension}"),
            with_unique_root_package(
                probe["positive"].as_str().unwrap(),
                &format!("Phase4ProbePositive{index:02}"),
            ),
        );
        violating_files.insert(
            format!("probe_violating_{index:02}.{extension}"),
            with_unique_root_package(
                probe["violating"].as_str().unwrap(),
                &format!("Phase4ProbeViolating{index:02}"),
            ),
        );
    }
    let registered = registered_normative_rules();
    let expected_probes: BTreeSet<&str> = registered
        .iter()
        .filter(|rule| !exact_rules.contains(**rule))
        .copied()
        .collect();
    assert_eq!(
        probe_rules, expected_probes,
        "dispatch probes must cover exactly the registered rules without exact Part 2a requirement IDs"
    );

    let positive_diagnostics = SysmlEngine::parse_workspace(&positive_files)
        .graph
        .diagnostics;
    let violating_diagnostics = SysmlEngine::parse_workspace(&violating_files)
        .graph
        .diagnostics;
    for (index, probe) in probes.iter().enumerate() {
        let rule = probe["rule"].as_str().unwrap();
        let extension = probe["dialect"].as_str().unwrap();
        let positive_file = format!("probe_positive_{index:02}.{extension}");
        let violating_file = format!("probe_violating_{index:02}.{extension}");
        assert!(
            positive_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == positive_file)
                .all(|diagnostic| diagnostic.rule.as_deref() != Some(rule)),
            "{rule}: positive fixture emitted the target diagnostic: {:#?}",
            positive_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == positive_file)
                .collect::<Vec<_>>()
        );
        assert!(
            positive_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == positive_file)
                .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error),
            "{rule}: positive fixture is not legal: {:#?}",
            positive_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == positive_file)
                .collect::<Vec<_>>()
        );
        assert!(
            violating_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == violating_file)
                .any(|diagnostic| diagnostic.rule.as_deref() == Some(rule)),
            "{rule}: violating fixture did not emit the exact registered rule: {:#?}",
            violating_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.span.file == violating_file)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn clause_84_semantic_families_are_observable_from_the_canonical_model() {
    let files = BTreeMap::from([(
        "clause84.sysml".to_string(),
        r#"package Clause84 {
    enum def Mode { enum idle; enum active; }
    attribute def Measure { attribute value : ScalarValues::Real; }
    item def Item;
    part def Component;
    port def Port;
    connection def Link;
    interface def Interface;
    allocation def Allocation;
    flow def Flow;
    action def Action;
    state def State;
    calc def Calculation;
    constraint def Constraint;
    requirement def Requirement;
    case def Case;
    analysis def Analysis;
    verification def Verification;
    use case def UseCase;
    view def View;
    metadata def Metadata;

    part base : Component;
    part subset : Component subsets base;
    part typed : Component;
    part def BaseComponent {
        part inherited : Component;
    }
    part def RedefiningComponent specializes BaseComponent {
        part redefined : Component redefines inherited;
    }
    connection link : Link connect base to typed;
}"#
        .to_string(),
    )]);

    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        !parsed
            .canonical
            .diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.severity == "error" }),
        "{:?}",
        parsed.canonical.diagnostics
    );
    let metaclasses: BTreeSet<_> = parsed
        .canonical
        .elements
        .values()
        .filter(|element| {
            element
                .source_span
                .as_ref()
                .is_some_and(|span| span.file == "clause84.sysml")
        })
        .map(|element| element.metaclass.as_str())
        .collect();
    for required in [
        "EnumerationDefinition",
        "AttributeDefinition",
        "ItemDefinition",
        "PartDefinition",
        "PortDefinition",
        "ConnectionDefinition",
        "InterfaceDefinition",
        "AllocationDefinition",
        "FlowDefinition",
        "ActionDefinition",
        "StateDefinition",
        "CalculationDefinition",
        "ConstraintDefinition",
        "RequirementDefinition",
        "CaseDefinition",
        "AnalysisCaseDefinition",
        "VerificationCaseDefinition",
        "UseCaseDefinition",
        "ViewDefinition",
        "MetadataDefinition",
    ] {
        assert!(
            metaclasses.contains(required),
            "missing Clause 8.4 metaclass {required}; got {metaclasses:?}"
        );
    }

    let canonical = parsed.canonical.semantic_relationships();
    for metaclass in [
        "FeatureTyping",
        "Subsetting",
        "Redefinition",
        "BindingConnector",
    ] {
        assert!(
            canonical
                .iter()
                .any(|relationship| relationship.metaclass == metaclass),
            "canonical semantic projection omitted {metaclass}"
        );
    }
    for relationship in canonical.iter().filter(|relationship| {
        matches!(
            relationship.metaclass.as_str(),
            "FeatureTyping" | "Subsetting" | "Redefinition"
        )
    }) {
        let source = relationship
            .sources
            .iter()
            .find_map(|id| parsed.canonical.elements.get(id)?.qualified_name.clone());
        let target = relationship
            .targets
            .iter()
            .find_map(|id| parsed.canonical.elements.get(id)?.qualified_name.clone());
        if let (Some(source), Some(target)) = (source, target) {
            let kind = match relationship.metaclass.as_str() {
                "FeatureTyping" => RelationshipKind::FeatureTyping,
                "Subsetting" => RelationshipKind::Subsetting,
                "Redefinition" => RelationshipKind::Redefinition,
                _ => unreachable!(),
            };
            assert!(
                parsed.graph.semantic.relationships.iter().any(|consumer| {
                    consumer.kind == kind && consumer.source == source && consumer.target == target
                }),
                "consumer graph did not receive canonical {} {} -> {}",
                relationship.metaclass,
                source,
                target
            );
        }
    }
}

#[test]
fn invalid_clause_84_semantics_preserve_normative_rule_identity() {
    let files = BTreeMap::from([(
        "invalid.sysml".to_string(),
        "package Invalid { part broken : MissingDefinition; part target; part bad redefines MissingFeature; }\n"
            .to_string(),
    )]);
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        parsed
            .canonical
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule_id.as_deref() == Some("reference-unresolved")),
        "{:?}",
        parsed.canonical.diagnostics
    );
    assert!(
        parsed.canonical.diagnostics.iter().all(|diagnostic| {
            diagnostic.element_id.is_some()
                && diagnostic.source_span.as_ref().is_some_and(|span| {
                    span.file == "invalid.sysml" && span.start.is_some() && span.end.is_some()
                })
        }),
        "semantic diagnostics lost element or source identity: {:?}",
        parsed.canonical.diagnostics
    );

    let invalid_redefinition = BTreeMap::from([(
        "redefinition.sysml".to_string(),
        "package InvalidRedefinition { part def Component; part base : Component; part bad : Component redefines base; }\n".to_string(),
    )]);
    let parsed = SysmlEngine::parse_workspace(&invalid_redefinition);
    assert!(
        parsed.canonical.diagnostics.iter().any(|diagnostic| {
            diagnostic.rule_id.as_deref() == Some("validateRedefinitionFeaturingTypes")
        }),
        "{:?}",
        parsed.canonical.diagnostics
    );
}

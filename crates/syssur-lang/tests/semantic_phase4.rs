use std::collections::{BTreeMap, BTreeSet};

use syssur_lang::SysmlEngine;
use syssur_model::RelationshipKind;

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

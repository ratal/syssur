use std::collections::BTreeMap;
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, DiagramScene, NodeMeta,
    SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{ElementId, ViewKind};

fn build_package_scene(file: &str, src: &str, pkg: &str) -> DiagramScene {
    let mut files = BTreeMap::new();
    files.insert(file.to_string(), src.to_string());
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let scope = ViewScope::AdHocRoot(ElementId::new(pkg));
    build_scene_for_scope(
        &graph,
        &scope,
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        pkg,
    )
}

fn find_meta<'a>(scene: &'a DiagramScene, label: &str) -> &'a NodeMeta {
    let (key, _node) = scene
        .layout
        .nodes
        .iter()
        .find(|(_, n)| n.label == label)
        .unwrap_or_else(|| panic!("missing node '{label}' in scene"));
    scene
        .meta
        .get(key)
        .unwrap_or_else(|| panic!("missing meta for '{label}'"))
}

#[test]
fn package_general_view_displays_doc_compartments_on_part_def_and_usages_without_duplicating_def_doc(
) {
    let scene = build_package_scene(
        "docs_test.sysml",
        r#"
package DocsTest {
    part def Sensor {
        doc /* Primary sensor definition. */
    }
    part topSensor : Sensor {
        doc /* Top-level sensor usage doc. */
        part subUnit {
            doc /* Nested part usage doc. */
        }
    }
    part plainSensor : Sensor;
}
"#,
        "DocsTest",
    );

    let sensor_meta = find_meta(&scene, "Sensor");
    assert_eq!(
        sensor_meta.doc.as_deref(),
        Some("Primary sensor definition.")
    );
    assert!(sensor_meta.attributes.iter().any(|a| a == "## doc"));
    assert!(sensor_meta
        .attributes
        .iter()
        .any(|a| a == "Primary sensor definition."));

    let top_meta = find_meta(&scene, "topSensor");
    assert_eq!(top_meta.doc.as_deref(), Some("Top-level sensor usage doc."));
    assert!(top_meta.attributes.iter().any(|a| a == "## doc"));
    assert!(top_meta
        .attributes
        .iter()
        .any(|a| a == "Top-level sensor usage doc."));

    let sub_meta = find_meta(&scene, "subUnit");
    assert_eq!(sub_meta.doc.as_deref(), Some("Nested part usage doc."));
    assert!(sub_meta.attributes.iter().any(|a| a == "## doc"));
    assert!(sub_meta
        .attributes
        .iter()
        .any(|a| a == "Nested part usage doc."));

    let plain_meta = find_meta(&scene, "plainSensor");
    assert_eq!(plain_meta.doc, None);
    assert!(!plain_meta.attributes.iter().any(|a| a == "## doc"));

    let svg = export_svg(&scene, &SvgOptions::default());
    assert!(svg.contains("Primary sensor definition."));
    assert!(svg.contains("Top-level sensor usage doc."));
    assert!(svg.contains("Nested part usage doc."));
}

#[test]
fn analysis_plan_nested_objective_doc_renders_without_duplication() {
    let scene = build_package_scene(
        "AnalysisTest.sysml",
        r#"
package AnalysisTest {
    part def V { m; }
    part vv : V;
    requirement def AnalysisObjective {
        doc /* Target mass budget objective. */
    }
    analysis def AnalysisPlan {
        subject v : V;
        objective {
            doc /* Minimize total assembly mass. */
        }
    }
    analysis def DetailedPlan {
        doc /* Top-level detailed plan doc. */
        objective obj {
            doc /* Nested objective doc text. */
        }
    }
}
"#,
        "AnalysisTest",
    );

    let obj_meta = find_meta(&scene, "AnalysisObjective");
    assert_eq!(
        obj_meta.doc.as_deref(),
        Some("Target mass budget objective.")
    );
    assert!(!obj_meta.attributes.iter().any(|a| a == "## doc"));

    let plan_meta = find_meta(&scene, "AnalysisPlan");
    assert!(plan_meta.attributes.iter().any(|a| a == "objective"));
    assert!(plan_meta
        .attributes
        .iter()
        .any(|a| a == "  Minimize total assembly mass."));
    assert!(
        !plan_meta.attributes.iter().any(|a| a == "## doc"),
        "nested objective doc must not be duplicated into ## doc: {:?}",
        plan_meta.attributes
    );

    let detailed_meta = find_meta(&scene, "DetailedPlan");
    assert!(detailed_meta
        .attributes
        .iter()
        .any(|a| a == "  Nested objective doc text."));
    assert!(detailed_meta.attributes.iter().any(|a| a == "## doc"));
    assert!(detailed_meta
        .attributes
        .iter()
        .any(|a| a == "Top-level detailed plan doc."));

    let svg = export_svg(&scene, &SvgOptions::default());
    assert!(svg.contains("Target mass budget objective."));
    assert!(svg.contains("Minimize total assembly mass."));
    assert!(svg.contains("Top-level detailed plan doc."));
    assert!(svg.contains("Nested objective doc text."));
}

#[test]
fn generic_behavioral_port_view_and_use_case_defs_display_doc() {
    let scene = build_package_scene(
        "AllDocs.sysml",
        r#"
package AllDocs {
    calc def PowerCalc {
        doc /* Compute electrical power. */
    }
    item def Fuel {
        doc /* Jet-A1 fuel specification. */
    }
    port def DataPort {
        doc /* Bidirectional telemetry port. */
    }
    action def StartEngine {
        doc /* Crank and ignite turbine. */
    }
    state def Running {
        doc /* Nominal steady-state operation. */
    }
    view def StructView {
        doc /* High-level structural overview. */
    }
    use case def FlyMission {
        doc /* Execute complete flight profile. */
    }
}
"#,
        "AllDocs",
    );

    for (label, expected) in [
        ("PowerCalc", "Compute electrical power."),
        ("Fuel", "Jet-A1 fuel specification."),
        ("DataPort", "Bidirectional telemetry port."),
        ("StartEngine", "Crank and ignite turbine."),
        ("Running", "Nominal steady-state operation."),
        ("StructView", "High-level structural overview."),
    ] {
        let meta = find_meta(&scene, label);
        assert_eq!(meta.doc.as_deref(), Some(expected), "{label} doc");
        assert!(
            meta.attributes.iter().any(|a| a == "## doc"),
            "{label} missing ## doc: {:?}",
            meta.attributes
        );
        assert!(
            meta.attributes.iter().any(|a| a == expected),
            "{label} missing doc line: {:?}",
            meta.attributes
        );
    }

    let uc_meta = find_meta(&scene, "FlyMission");
    assert_eq!(
        uc_meta.doc.as_deref(),
        Some("Execute complete flight profile.")
    );
    assert!(!uc_meta.attributes.iter().any(|a| a == "## doc"));

    let svg = export_svg(&scene, &SvgOptions::default());
    for expected in [
        "Compute electrical power.",
        "Jet-A1 fuel specification.",
        "Bidirectional telemetry port.",
        "Crank and ignite turbine.",
        "Nominal steady-state operation.",
        "High-level structural overview.",
        "Execute complete flight profile.",
    ] {
        assert!(svg.contains(expected), "SVG missing '{expected}'");
    }
}

#[test]
fn requirement_and_concern_nested_constraints_concerns_and_frames_display_doc() {
    let scene = build_package_scene(
        "ReqConcernDocs.sysml",
        r#"
package ReqConcernDocs {
    concern def ThermalSafety {
        doc /* Prevent overheating hazards. */
        require constraint maxTemp {
            doc /* Surface stays below 60 C. */
        }
    }
    requirement def SystemReq {
        doc /* Top-level system requirement. */
        require constraint latency {
            doc /* Response time under 50 ms. */
        }
        frame concern inlineConcern {
            doc /* Framed safety concern note. */
        }
        concern nestedConcern {
            doc /* Nested concern doc text. */
        }
        requirement subReq {
            doc /* Nested sub-requirement doc. */
        }
    }
}
"#,
        "ReqConcernDocs",
    );

    let concern_def = find_meta(&scene, "ThermalSafety");
    assert_eq!(
        concern_def.doc.as_deref(),
        Some("Prevent overheating hazards.")
    );
    assert!(
        concern_def
            .attributes
            .iter()
            .any(|a| a == "require maxTemp: Surface stays below 60 C."),
        "concern def attrs: {:?}",
        concern_def.attributes
    );

    let req_def = find_meta(&scene, "SystemReq");
    assert_eq!(
        req_def.doc.as_deref(),
        Some("Top-level system requirement.")
    );
    assert!(
        req_def
            .attributes
            .iter()
            .any(|a| a == "require latency: Response time under 50 ms."),
        "req attrs: {:?}",
        req_def.attributes
    );
    assert!(
        req_def
            .attributes
            .iter()
            .any(|a| a == "  Framed safety concern note."),
        "req frame doc attrs: {:?}",
        req_def.attributes
    );

    let nested_concern = find_meta(&scene, "nestedConcern");
    assert_eq!(
        nested_concern.doc.as_deref(),
        Some("Nested concern doc text.")
    );

    let sub_req = find_meta(&scene, "subReq");
    assert_eq!(sub_req.doc.as_deref(), Some("Nested sub-requirement doc."));

    let svg = export_svg(&scene, &SvgOptions::default());
    for expected in [
        "Prevent overheating hazards.",
        "Surface stays below 60 C.",
        "Top-level system requirement.",
        "Response time under 50 ms.",
        "Framed safety concern note.",
        "Nested concern doc text.",
        "Nested sub-requirement doc.",
    ] {
        assert!(svg.contains(expected), "SVG missing '{expected}'");
    }
}

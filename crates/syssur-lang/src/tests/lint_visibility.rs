use super::*;

#[test]
fn evaluates_violated_requirement_and_reports_semantic_diagnostics() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../../examples/rover-system/power.sysml").replace("12.0", "8.0"),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../../examples/rover-system/vehicle.sysml").into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        parsed
            .graph
            .verdicts
            .iter()
            .any(|v| v.status == VerificationStatus::Violated),
        "expected Violated verdict when maxPowerKW=8.0 < 10.0, got: {:?}",
        parsed.graph.verdicts
    );

    let mut broken = BTreeMap::new();
    broken.insert(
        "bad.sysml".into(),
        "package Bad { part x : NonExistentPartDef; }\n".into(),
    );
    let bad_parsed = SysmlEngine::parse_workspace(&broken);
    assert!(
        !bad_parsed.graph.diagnostics.is_empty(),
        "expected semantic diagnostic for unresolved type"
    );
}

#[test]
fn visibility_projection_blackbox_mixed_deny_and_verifier_diff() {
    use crate::visibility::{
        is_verification_only_diff, policy_filtered_graph, project_file_for_policy, FileProjection,
    };
    use syssur_model::policy::{LocalPolicy, PackageVisibility, Role};

    let mut files = BTreeMap::new();
    let oem_src = r#"package OemCore {
    port def CanPort;
    part def BmsController {
        in port canIn : CanPort;
        part internalFilter;
        attribute secretGain = 42;
    }
}
package TopSecret {
    part def ClassifiedAlgo;
}
"#;
    files.insert("mixed.sysml".to_string(), oem_src.to_string());
    let parsed = SysmlEngine::parse_workspace(&files);

    // Policy: OemCore=BlackBox, TopSecret=Deny -> mixed file projects ONLY OemCore public interface
    let policy = LocalPolicy::new(Role::Editor, PackageVisibility::WhiteBox)
        .with_package_rule("OemCore", PackageVisibility::BlackBox)
        .with_package_rule("TopSecret", PackageVisibility::Deny);

    match project_file_for_policy(&parsed.graph, "mixed.sysml", &policy) {
        FileProjection::BlackBox(summary) => {
            assert!(summary.contains("part def BmsController"));
            assert!(summary.contains("in port canIn : CanPort"));
            assert!(!summary.contains("internalFilter"));
            assert!(!summary.contains("secretGain"));
            assert!(!summary.contains("TopSecret"));
            assert!(!summary.contains("ClassifiedAlgo"));
        }
        other => panic!("expected BlackBox projection, got {other:?}"),
    }

    let filtered = policy_filtered_graph(&files, &BTreeMap::new(), &parsed.graph, &policy);
    assert!(filtered
        .part_defs
        .values()
        .any(|p| p.name == "BmsController"));
    assert!(!filtered
        .part_defs
        .values()
        .any(|p| p.name == "ClassifiedAlgo"));

    // Verifier-only diff check: adding a requirement is allowed; changing a part def is rejected.
    let base = "package P {\n    part def Controller;\n}\n";
    let verif_ok = "package P {\n    part def Controller;\n    requirement def SafeReq;\n}\n";
    let arch_bad = "package P {\n    part def Controller;\n    part def RogueModule;\n}\n";
    assert!(is_verification_only_diff("p.sysml", base, verif_ok));
    assert!(!is_verification_only_diff("p.sysml", base, arch_bad));
}

//! Domain engineering analysis unit tests (migrated from `syssur-lang`).

use std::collections::BTreeMap;
use syssur_lang::units;
use syssur_model::DiagnosticSeverity;

fn parse_and_analyze_map(files: &BTreeMap<String, String>) -> syssur_lang::WorkspaceParseResult {
    crate::parse_and_analyze(files)
}

#[test]
fn evaluates_expressions_units_and_interval_solver() {
    let mut files = BTreeMap::new();
    files.insert(
        "calc.sysml".into(),
        r#"package CalcDemo {
    private import ScalarValues::*;
    private import SI::*;
    attribute lengthM : Real = 2.5;
    attribute limitM : Real;
    requirement MaxLen {
        require constraint { limitM <= 5.0 and limitM >= 1.0 }
    }
}"#
        .into(),
    );

    let qty = crate::eval::evaluate_expression(&files, &BTreeMap::new(), None, "10 [mm] + 2 [cm]");
    assert!(qty.error.is_none(), "quantity eval failed: {:?}", qty);
    assert!(
        qty.value.contains("0.03") || qty.value.contains("30"),
        "unexpected quantity value: {:?}",
        qty
    );

    let scoped = crate::eval::evaluate_expression(
        &files,
        &BTreeMap::new(),
        Some("CalcDemo"),
        "lengthM * 4.0",
    );
    assert!(scoped.error.is_none(), "scoped eval failed: {:?}", scoped);
    assert!(
        scoped.value.contains("10"),
        "unexpected scoped value: {:?}",
        scoped
    );

    let converted = units::convert_unit_quantity(100.0, "degC", "K").unwrap();
    assert!((converted - 373.15).abs() < 1e-6);
    assert!(units::convert_unit_quantity(1.0, "mm", "kg").is_err());

    let verified = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), false);
    assert_eq!(verified.constraints.len(), 1);
    assert!(
        !verified.narrowed_ranges.is_empty()
            || verified.undecided + verified.satisfied + verified.violated == 1
    );
}

#[test]
fn iso26262_asil_matrix_and_decomposition_rules_match_standard() {
    use crate::safety::{
        compute_asil, is_valid_asil_decomposition, AsilLevel, Controllability as C, Exposure as E,
        Severity as S,
    };

    let sevs = [(S::S0, 0), (S::S1, 1), (S::S2, 2), (S::S3, 3)];
    let exps = [(E::E0, 0), (E::E1, 1), (E::E2, 2), (E::E3, 3), (E::E4, 4)];
    let ctrls = [(C::C0, 0), (C::C1, 1), (C::C2, 2), (C::C3, 3)];

    for (s, sv) in sevs {
        for (e, ev) in exps {
            for (c, cv) in ctrls {
                let expected = if sv == 0 || ev == 0 || cv == 0 {
                    AsilLevel::Qm
                } else {
                    match sv + ev + cv {
                        10 => AsilLevel::D,
                        9 => AsilLevel::C,
                        8 => AsilLevel::B,
                        7 => AsilLevel::A,
                        _ => AsilLevel::Qm,
                    }
                };
                assert_eq!(
                    compute_asil(s, e, c),
                    expected,
                    "mismatch for {s:?} {e:?} {c:?}"
                );
            }
        }
    }

    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::B,
        AsilLevel::B
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::C,
        AsilLevel::A
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::A,
        AsilLevel::C
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::C,
        AsilLevel::B,
        AsilLevel::A
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::B,
        AsilLevel::A,
        AsilLevel::A
    ));
    assert!(!is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::B,
        AsilLevel::A
    ));
    assert!(!is_valid_asil_decomposition(
        AsilLevel::C,
        AsilLevel::A,
        AsilLevel::A
    ));
}

#[test]
fn iso26262_library_parses_user_hara_model_and_lints_violations() {
    use crate::safety::{extract_hara_rows, run_iso26262_lint, AsilLevel};

    let mut files = BTreeMap::new();
    files.insert(
        "aeb_hara.sysml".into(),
        r#"package AebHARA {
    private import AutomotiveSafety::ISO26262::*;
    private import SI::s;

    part aebItem : ItemDefinition {
        attribute :>> itemVersion = "1.0";
    }

    #malfunction occurrence mUnintendedBrake : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::UnintendedActivation;
        attribute :>> affectedFunction = "AEB Emergency Deceleration";
    }

    occurrence sitHighway : OperationalSituation {
        attribute :>> drivingScenario = "Highway cruise 120 km/h with following traffic";
        attribute :>> exposure = Exposure::E4;
    }

    #hazardousEvent occurrence heUnintendedHighwayBrake : HazardousEvent {
        @Asil { level = ASIL::ASIL_D; }
        ref :>> malfunction = mUnintendedBrake;
        ref :>> situation = sitHighway;
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #safetyGoal requirement <'SG-01'> preventUnintendedBraking : SafetyGoal {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.04 [s];
        attribute :>> safeState = "Inhibit AEB torque request and alert driver";
        attribute :>> mitigatedHazard = "heUnintendedHighwayBrake";
    }

    #fsr requirement <'FSR-01'> redundantPlausibilityCheck : FunctionalSafetyRequirement {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> parentGoal = "SG-01";
    }

    #tsr requirement <'TSR-01a'> radarChannelPlausibility : TechnicalSafetyRequirement {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_B;
            independent = true;
        }
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> parentFsr = "FSR-01";
    }
}
"#
        .into(),
    );

    let parsed = parse_and_analyze_map(&files);
    let err_or_warn: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "valid ISO 26262 model should produce 0 errors/warnings, got: {err_or_warn:?}"
    );

    let rows = extract_hara_rows(&parsed.graph);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.event_name, "heUnintendedHighwayBrake");
    assert_eq!(row.computed_asil, Some(AsilLevel::D));
    assert_eq!(row.declared_asil, Some(AsilLevel::D));
    assert_eq!(
        row.safety_goal_name.as_deref(),
        Some("[SG-01] preventUnintendedBraking")
    );
    assert_eq!(row.ftti.as_deref(), Some("0.04 [s]"));
    assert_eq!(
        row.safe_state.as_deref(),
        Some("Inhibit AEB torque request and alert driver")
    );
    assert_eq!(
        row.derived_fsrs,
        vec!["[FSR-01] redundantPlausibilityCheck"]
    );
    assert_eq!(row.derived_tsrs, vec!["[TSR-01a] radarChannelPlausibility"]);

    // Faulty model exercises all 4 ISO 26262 lint rules
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "bad_hara.sysml".into(),
        r#"package BadHARA {
    private import AutomotiveSafety::ISO26262::*;

    occurrence heWrongAsil : HazardousEvent {
        attribute severity = Severity::S3;
        attribute exposure = Exposure::E4;
        attribute controllability = Controllability::C3;
        attribute asil = ASIL::ASIL_B;
    }

    requirement <'SG-99'> incompleteGoal : SafetyGoal {
        attribute asil = ASIL::ASIL_C;
    }

    part badSplit {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let bad = parse_and_analyze_map(&bad_files);
    let safety_diags = run_iso26262_lint(&bad.graph);
    let rules: Vec<_> = safety_diags
        .iter()
        .filter_map(|d| d.rule.as_deref())
        .collect();
    assert!(rules.contains(&"iso26262-asil-mismatch"), "{rules:?}");
    assert!(rules.contains(&"iso26262-missing-safety-goal"), "{rules:?}");
    assert!(
        rules.contains(&"iso26262-safety-goal-incomplete"),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso26262-invalid-decomposition"),
        "{rules:?}"
    );
}

#[test]
fn smt_verifies_valid_asil_decomposition_and_qualified_downstream_voter() {
    let mut files = BTreeMap::new();
    files.insert(
        "aeb_smt.sysml".into(),
        r#"package AebSmtPass {
    private import AutomotiveSafety::ISO26262::*;

    port def FramePort;
    part def RadarChannel {
        @Asil { level = ASIL::ASIL_B; }
        port targetOut : FramePort;
    }
    part def CameraChannel {
        @Asil { level = ASIL::ASIL_B; }
        port targetOut : FramePort;
    }
    part def AebController {
        @Asil { level = ASIL::ASIL_D; }
        port radarIn : ~FramePort;
        port cameraIn : ~FramePort;
    }
    part def System {
        part radar : RadarChannel {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "radar";
                elementB = "camera";
                independent = true;
            }
        }
        part camera : CameraChannel;
        part controller : AebController;
        connect radar.targetOut to controller.radarIn;
        connect camera.targetOut to controller.cameraIn;
    }
}
"#
        .into(),
    );

    let rep = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), true);
    assert!(
        rep.constraints.is_empty(),
        "synthetic ASIL constraints must not leak into user constraints: {:?}",
        rep.constraints
    );
    assert_eq!(rep.asil_decompositions.len(), 1);
    let proof = &rep.asil_decompositions[0];
    assert!(proof.algebraic_valid, "algebraic should pass: {proof:?}");
    assert!(proof.independence.verified, "FFI should pass: {proof:?}");
    assert!(proof.overall_valid, "overall proof should pass: {proof:?}");
    assert!(
        proof
            .independence
            .ffi_justifications
            .iter()
            .any(|j| j.contains("controller") && j.contains("qualified")),
        "expected downstream controller qualification note: {:?}",
        proof.independence.ffi_justifications
    );
}

#[test]
fn smt_detects_invalid_decomposition_and_synthesizes_underconstrained_witness() {
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "invalid_split.sysml".into(),
        r#"package BadSplit {
    private import AutomotiveSafety::ISO26262::*;
    part p {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let bad_rep = crate::eval::verify_workspace_with_solver(&bad_files, &BTreeMap::new(), true);
    assert_eq!(bad_rep.asil_decompositions.len(), 1);
    let bad = &bad_rep.asil_decompositions[0];
    assert!(!bad.algebraic_valid);
    assert_eq!(bad.algebraic_status, "Violated");
    assert!(!bad.overall_valid);

    let mut synth_files = BTreeMap::new();
    synth_files.insert(
        "synth_split.sysml".into(),
        r#"package SynthSplit {
    private import AutomotiveSafety::ISO26262::*;
    part p {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let synth_rep = crate::eval::verify_workspace_with_solver(&synth_files, &BTreeMap::new(), true);
    assert_eq!(synth_rep.asil_decompositions.len(), 1);
    let synth = &synth_rep.asil_decompositions[0];
    assert!(synth.algebraic_valid, "expected valid synthesis: {synth:?}");
    assert_eq!(synth.algebraic_status, "Synthesized");
    assert!(
        !synth.witnesses.is_empty()
            && synth
                .witnesses
                .iter()
                .any(|(_, v)| v.contains("3") || v.contains("ASIL C") || v.contains("4")),
        "expected synthesized witness >= 3 / ASIL C: {:?}",
        synth.witnesses
    );
}

#[test]
fn smt_verifies_recursive_multilevel_requirement_decomposition() {
    let make_doc = |tsr_b_asil: &str| {
        format!(
            r#"package MultiLevelAsil {{
    private import AutomotiveSafety::ISO26262::*;

    part def Arch {{
        part p1a;
        part p1b;
        part p2;
    }}

    #safetyGoal requirement <'SG-1'> sgMain : SafetyGoal {{
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.05;
        attribute :>> safeState = "Stop";
    }}

    #fsr requirement <'FSR-A'> fsrA : FunctionalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> parentGoal = "SG-1";
    }}

    #fsr requirement <'FSR-B'> fsrB : FunctionalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> allocatedElement = "p2";
        attribute :>> parentGoal = "SG-1";
    }}

    #tsr requirement <'TSR-1a'> tsr1a : TechnicalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_A;
        attribute :>> decomposedFrom = ASIL::ASIL_B;
        attribute :>> allocatedElement = "p1a";
        attribute :>> parentFsr = "FSR-A";
    }}

    #tsr requirement <'TSR-1b'> tsr1b : TechnicalSafetyRequirement {{
        attribute :>> asil = ASIL::{tsr_b_asil};
        attribute :>> decomposedFrom = ASIL::ASIL_B;
        attribute :>> allocatedElement = "p1b";
        attribute :>> parentFsr = "FSR-A";
    }}
}}
"#
        )
    };

    let mut ok_files = BTreeMap::new();
    ok_files.insert("ok.sysml".into(), make_doc("ASIL_A"));
    let ok_rep = crate::eval::verify_workspace_with_solver(&ok_files, &BTreeMap::new(), true);
    assert_eq!(ok_rep.asil_decompositions.len(), 2);
    assert!(
        ok_rep.asil_decompositions.iter().all(|d| d.overall_valid),
        "all multi-level decompositions should pass: {:?}",
        ok_rep.asil_decompositions
    );

    let mut fail_files = BTreeMap::new();
    fail_files.insert("fail.sysml".into(), make_doc("QM"));
    let fail_rep = crate::eval::verify_workspace_with_solver(&fail_files, &BTreeMap::new(), true);
    assert_eq!(fail_rep.asil_decompositions.len(), 2);
    assert!(
        fail_rep
            .asil_decompositions
            .iter()
            .all(|d| !d.overall_valid),
        "QM nested leaf must invalidate both FSR-A and SG-1: {:?}",
        fail_rep.asil_decompositions
    );
}

#[test]
fn smt_ffi_catches_structural_violations_and_honors_ffi_annotation() {
    let run = |src: &str| {
        let mut f = BTreeMap::new();
        f.insert("ffi.sysml".into(), src.to_string());
        crate::eval::verify_workspace_with_solver(&f, &BTreeMap::new(), false)
    };

    // 1. Same element violation
    let same = run(r#"package SameElem {
    private import AutomotiveSafety::ISO26262::*;
    part def Sys {
        part ch1 {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "ch1";
                elementB = "ch1";
            }
        }
    }
}"#);
    assert!(!same.asil_decompositions[0].independence.verified);

    // 2. Nested containment violation
    let nested = run(r#"package NestedElem {
    private import AutomotiveSafety::ISO26262::*;
    part def Sys {
        part outer {
            part inner;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "outer";
                elementB = "inner";
            }
        }
    }
}"#);
    assert!(!nested.asil_decompositions[0].independence.verified);

    // 3. Unisolated direct connection
    let direct = run(r#"package DirectConn {
    private import AutomotiveSafety::ISO26262::*;
    port def Sig;
    part def Sys {
        part a {
            port p : Sig;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "a";
                elementB = "b";
            }
        }
        part b { port p : ~Sig; }
        connect a.p to b.p;
    }
}"#);
    assert!(!direct.asil_decompositions[0].independence.verified);

    // 4. Shared upstream CCF -> fails without @FreedomFromInterference, passes with it
    let ccf_bad = run(r#"package CcfBad {
    private import AutomotiveSafety::ISO26262::*;
    port def Pwr;
    part def Sys {
        part pwr { port outP : Pwr; }
        part chA {
            port inP : ~Pwr;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
            }
        }
        part chB { port inP : ~Pwr; }
        connect pwr.outP to chA.inP;
        connect pwr.outP to chB.inP;
    }
}"#);
    assert!(!ccf_bad.asil_decompositions[0].independence.verified);
    assert!(ccf_bad.asil_decompositions[0]
        .independence
        .findings
        .iter()
        .any(|f| f.contains("CCF")));

    let ccf_good = run(r#"package CcfGood {
    private import AutomotiveSafety::ISO26262::*;
    port def Pwr;
    part def Sys {
        part pwr {
            @FreedomFromInterference {
                mechanism = "Dual isolated regulators with current limiters";
            }
            port outP : Pwr;
        }
        part chA {
            port inP : ~Pwr;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
            }
        }
        part chB { port inP : ~Pwr; }
        connect pwr.outP to chA.inP;
        connect pwr.outP to chB.inP;
    }
}"#);
    assert!(
        ccf_good.asil_decompositions[0].overall_valid,
        "CCF justified by @FreedomFromInterference should pass: {:?}",
        ccf_good.asil_decompositions[0]
    );
}

#[test]
fn safety_analysis_derives_hybrid_fmeca_rpn_ap_and_residual_fit() {
    use crate::safety_analysis::{
        compute_action_priority, format_fmea_csv, format_fmea_markdown, generate_fmea,
        ActionPriority,
    };

    assert_eq!(compute_action_priority(9, 4, 2), ActionPriority::High);
    assert_eq!(compute_action_priority(9, 2, 2), ActionPriority::Medium);
    assert_eq!(compute_action_priority(3, 2, 2), ActionPriority::Low);

    let mut files = BTreeMap::new();
    files.insert(
        "hybrid_fmea.sysml".into(),
        r#"package HybridFmea {
    private import AutomotiveSafety::ISO26262::*;

    port def DataPort;
    action def ComputeCmd;

    part def Actuator {
        @Asil { level = ASIL::ASIL_D; }
        port cmdIn : ~DataPort;
        perform action drive : ComputeCmd {
            @FailureMode {
                mode = "Spurious valve activation";
                category = FailureModeCategory::UnintendedActivation;
                cause = "Driver FET short";
                localEffect = "Valve opens uncommanded";
                detection = "Current sense monitor";
                severity = 10;
                occurrenceRating = 4;
                detectionRating = 3;
                fitRate = 100.0;
                diagnosticCoverage = 0.98;
                relatedHazard = "HE-10";
            }
        }
    }

    part def Sensor {
        @Asil { level = ASIL::ASIL_C; }
        port dataOut : DataPort;
    }

    part def System {
        part sensor : Sensor;
        part actuator : Actuator;
        connect sensor.dataOut to actuator.cmdIn;
    }

    #hazardousEvent occurrence <'HE-10'> heSpurious : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    part sys : System;
}
"#
        .into(),
    );

    let parsed = parse_and_analyze_map(&files);
    let rep = generate_fmea(&parsed.graph);
    assert_eq!(
        rep.rows.len(),
        2,
        "expected 1 explicit + 1 inferred row: {:?}",
        rep.rows
    );
    let explicit = rep.rows.iter().find(|r| !r.inferred).expect("explicit row");
    assert_eq!(explicit.rpn, Some(120));
    assert_eq!(explicit.action_priority, Some(ActionPriority::High));
    let rf = explicit.residual_fit.expect("residual fit");
    assert!((rf - 2.0).abs() < 1e-6, "100 * (1 - 0.98) = 2.0, got {rf}");

    let inferred = rep.rows.iter().find(|r| r.inferred).expect("inferred row");
    assert_eq!(inferred.element_name, "sensor");
    assert!(
        inferred
            .local_effect
            .as_deref()
            .is_some_and(|e| e.contains("actuator")),
        "expected downstream effect propagation: {:?}",
        inferred.local_effect
    );

    let csv = format_fmea_csv(&rep);
    assert!(csv.contains("Spurious valve activation"));
    let md = format_fmea_markdown(&rep);
    assert!(md.contains("| FMEA-001 |"));
}

#[test]
fn safety_analysis_derives_fta_gates_mcs_pmhf_and_exports() {
    use crate::safety_analysis::{
        format_fta_mermaid, format_fta_open_psa_xml, format_fta_svg, generate_fta, FtaGateKind,
        FtaNodeKind, DEFAULT_MISSION_HOURS,
    };

    let mut files = BTreeMap::new();
    files.insert(
        "fta_model.sysml".into(),
        r#"package FtaModel {
    private import AutomotiveSafety::ISO26262::*;

    port def Sig;

    part def ChannelA {
        @Asil { level = ASIL::ASIL_B; }
        @FailureMode {
            mode = "ChA erroneous output";
            fitRate = 100.0;
            diagnosticCoverage = 0.90;
            relatedHazard = "HE-01";
        }
        port outP : Sig;
    }

    part def ChannelB {
        @Asil { level = ASIL::ASIL_B; }
        @FailureMode {
            mode = "ChB erroneous output";
            fitRate = 100.0;
            diagnosticCoverage = 0.90;
            relatedHazard = "HE-01";
        }
        port outP : Sig;
    }

    part def Voter {
        @Asil { level = ASIL::ASIL_D; }
        @FailureMode {
            mode = "Voter lockstep fault";
            fitRate = 200.0;
            diagnosticCoverage = 0.99;
            relatedHazard = "HE-01";
        }
        port inA : ~Sig;
        port inB : ~Sig;
    }

    part def RedundantSys {
        part chA : ChannelA {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
                independent = true;
            }
        }
        part chB : ChannelB;
        part voter : Voter;
        connect chA.outP to voter.inA;
        connect chB.outP to voter.inB;
    }

    #hazardousEvent occurrence <'HE-01'> heTop : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    part sys : RedundantSys;
}
"#
        .into(),
    );

    let parsed = parse_and_analyze_map(&files);
    let fta = generate_fta(&parsed.graph, DEFAULT_MISSION_HOURS);
    assert_eq!(fta.trees.len(), 1);
    let tree = &fta.trees[0];
    assert_eq!(
        tree.spf_count, 1,
        "voter should be 1 SPF: {:?}",
        tree.minimal_cut_sets
    );
    assert_eq!(
        tree.dpf_count, 1,
        "(chA AND chB) should be 1 DPF: {:?}",
        tree.minimal_cut_sets
    );
    let pmhf = tree.computed_pmhf_fit.expect("PMHF computed");
    assert!(
        pmhf > 1.99 && pmhf < 2.1,
        "expected ~2.001 FIT (2.0 from voter + ~0.001 from chA*chB), got {pmhf}"
    );
    assert_eq!(tree.pmhf_meets_target, Some(true));

    fn has_gate(n: &crate::safety_analysis::FtaNode, gk: FtaGateKind) -> bool {
        matches!(n.kind, FtaNodeKind::Gate(g) if g == gk)
            || n.children.iter().any(|c| has_gate(c, gk))
    }
    assert!(has_gate(&tree.root, FtaGateKind::And));
    assert!(has_gate(&tree.root, FtaGateKind::Or));

    let mmd = format_fta_mermaid(tree);
    assert!(mmd.starts_with("flowchart TD"));
    let svg = format_fta_svg(tree);
    assert!(svg.contains("<svg") && svg.contains("</svg>") && svg.contains("AND"));
    let xml = format_fta_open_psa_xml(tree);
    assert!(
        xml.contains("<opsa-mef>") && xml.contains("<define-fault-tree") && xml.contains("<and>")
    );
}

#[test]
fn iso21434_risk_matrix_attack_potential_and_cal_match_standard() {
    use crate::cyber::{
        compute_cal, compute_risk_value, AttackPotential, CalLevel, FeasibilityLevel, ImpactLevel,
    };

    let high_ap = AttackPotential {
        elapsed_time: 1,
        expertise: 3,
        knowledge: 3,
        window: 1,
        equipment: 0,
    };
    assert_eq!(high_ap.total(), 8);
    assert_eq!(high_ap.feasibility(), FeasibilityLevel::High);

    let vlow_ap = AttackPotential {
        elapsed_time: 19,
        expertise: 8,
        knowledge: 7,
        window: 10,
        equipment: 7,
    };
    assert_eq!(vlow_ap.total(), 51);
    assert_eq!(vlow_ap.feasibility(), FeasibilityLevel::VeryLow);

    assert_eq!(
        compute_risk_value(ImpactLevel::Severe, FeasibilityLevel::High),
        5
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Severe, FeasibilityLevel::Medium),
        4
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Major, FeasibilityLevel::High),
        4
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Negligible, FeasibilityLevel::High),
        1
    );

    assert_eq!(
        compute_cal(ImpactLevel::Severe, FeasibilityLevel::High),
        CalLevel::Cal4
    );
    assert_eq!(
        compute_cal(ImpactLevel::Major, FeasibilityLevel::High),
        CalLevel::Cal3
    );
    assert_eq!(
        compute_cal(ImpactLevel::Major, FeasibilityLevel::Medium),
        CalLevel::Cal2
    );
    assert_eq!(
        compute_cal(ImpactLevel::Negligible, FeasibilityLevel::Low),
        CalLevel::Qm
    );
}

#[test]
fn iso21434_tara_attack_paths_safety_bridge_and_lint_rules_work() {
    use crate::cyber::{
        format_attack_tree_mermaid, format_attack_tree_svg, format_compliance_markdown,
        format_tara_csv, format_tara_markdown, generate_attack_paths, generate_compliance_report,
        generate_tara, run_iso21434_lint, CalLevel, ImpactLevel,
    };

    let mut files = BTreeMap::new();
    files.insert(
        "tara.sysml".into(),
        r#"package ConnectedTaraDemo {
    private import AutomotiveSafety::ISO26262::*;
    private import AutomotiveCybersecurity::ISO21434::*;

    port def WanPort;
    port def BusPort;

    part def Tcu {
        @Asset { assetName = "tcu"; entryPoint = true; }
        port wanOut : WanPort;
    }
    part def Gateway {
        @Asset { assetName = "gateway"; }
        @CyberControl {
            mechanism = "SecOC Firewall";
            mitigatedCwe = "CWE-345";
            riskReduction = 2;
        }
        port inWan : ~WanPort;
        port outBus : BusPort;
    }
    part def BrakeEcu {
        @Asil { level = ASIL::ASIL_D; }
        @Asset { assetName = "brakeEcu"; linkedSafetyItem = "HE-99"; }
        port inBus : ~BusPort;
    }
    part def Veh {
        part tcu : Tcu;
        part gateway : Gateway;
        part brakeEcu : BrakeEcu;
        connect tcu.wanOut to gateway.inWan;
        connect gateway.outBus to brakeEcu.inBus;
    }
    part veh : Veh;

    #hazardousEvent occurrence <'HE-99'> heBrakeAttack : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #safetyGoal requirement <'SG-99'> sgBrake : SafetyGoal {
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.05;
        attribute :>> safeState = "Inhibit spoofed torque";
        attribute :>> mitigatedHazard = "HE-99";
    }

    #damageScenario occurrence <'DS-99'> dsBrake : DamageScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> linkedHazard = "HE-99";
    }

    #threatScenario occurrence <'TS-99'> tsCanSpoof : ThreatScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> targetDamage = "DS-99";
        attribute :>> stride = StrideCategory::Tampering;
        attribute :>> uneceR155 = UneceR155Category::CommunicationChannels_4_3_2;
        attribute :>> cweId = "CWE-345";
        attribute :>> elapsedTime = ElapsedTime::LessThanOneWeek;
        attribute :>> expertise = ExpertiseLevel::Proficient;
        attribute :>> knowledge = KnowledgeLevel::Restricted;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Easy;
        attribute :>> equipment = EquipmentLevel::Standard;
        attribute :>> treatment = RiskTreatment::Reduce;
    }

    #attackPath occurrence <'AP-99'> apSpoof : AttackPath {
        attribute :>> targetThreat = "TS-99";
        attribute :>> cweId = "CWE-345";
        attribute :>> gate = AttackGateKind::AND;
    }
}
"#
        .into(),
    );

    let parsed = parse_and_analyze_map(&files);
    let errs: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(
        errs.is_empty(),
        "expected 0 errors/warnings on ConnectedTaraDemo: {errs:?}"
    );

    let tara = generate_tara(&parsed.graph);
    assert!(tara.assets.len() >= 3);
    let ts99 = tara
        .threats
        .iter()
        .find(|t| t.name.contains("TS-99"))
        .expect("TS-99 threat");
    assert_eq!(ts99.impact.safety, ImpactLevel::Severe);
    assert_eq!(ts99.safety_asil, Some(crate::safety::AsilLevel::D));
    assert_eq!(ts99.risk_value, 5);
    assert_eq!(ts99.cal, CalLevel::Cal4);
    assert!(
        ts99.residual_risk < ts99.risk_value,
        "expected SecOC Firewall to reduce risk"
    );

    let paths = generate_attack_paths(&parsed.graph);
    assert!(
        paths
            .multi_hop_paths
            .iter()
            .any(|p| p.hops == vec!["tcu", "gateway", "brakeEcu"]),
        "expected multi-hop path tcu -> gateway -> brakeEcu: {:?}",
        paths.multi_hop_paths
    );
    assert!(!paths.trees.is_empty());
    assert!(format_attack_tree_mermaid(&paths.trees[0]).starts_with("flowchart TD"));
    assert!(format_attack_tree_svg(&paths.trees[0]).contains("<svg"));
    assert!(format_tara_csv(&tara).contains("CWE-345"));
    assert!(format_tara_markdown(&tara).contains("| TS-001 |"));

    let comp = generate_compliance_report(&parsed.graph);
    assert!(comp.categories_addressed >= 1);
    assert!(format_compliance_markdown(&comp).contains("UNECE R155"));

    // Faulty model exercises ISO 21434 lint rules
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "bad_cyber.sysml".into(),
        r#"package BadCyber {
    private import AutomotiveCybersecurity::ISO21434::*;
    #threatScenario occurrence tsUnmitigated : ThreatScenario {
        attribute :>> targetAsset = "ecu";
        attribute :>> stride = StrideCategory::Spoofing;
        attribute :>> safetyImpact = ImpactLevel::Severe;
        attribute :>> feasibility = FeasibilityLevel::High;
    }
}
"#
        .into(),
    );
    let bad = parse_and_analyze_map(&bad_files);
    let rules: Vec<_> = run_iso21434_lint(&bad.graph)
        .into_iter()
        .filter_map(|d| d.rule)
        .collect();
    assert!(
        rules.contains(&"iso21434-unmitigated-high-risk".to_string()),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso21434-missing-treatment".to_string()),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso21434-missing-cwe-or-r155".to_string()),
        "{rules:?}"
    );
}

#[test]
fn mbple_variability_extraction_csp_blocking_z3_and_materialization() {
    use crate::variability::{
        autocomplete_configuration, evaluate_configuration, extract_variability_model,
        format_variability_csv, format_variability_markdown, materialize_configuration_sysml,
        verify_configuration_with_z3, workspace_has_variability, VariationDiscipline,
    };

    let mut files = BTreeMap::new();
    let src = r#"
package VehicleLine {
    private import ScalarValues::*;
    private import Variability::MBPLE::*;

    part def PowertrainUnit;
    part def ElectricDrive :> PowertrainUnit;
    part def HybridDrive :> PowertrainUnit;
    part def ThermalDrive :> PowertrainUnit;

    part def EnergyStorageUnit;
    part def BatteryPack :> EnergyStorageUnit;
    part def HybridPack :> EnergyStorageUnit;
    part def FuelTank :> EnergyStorageUnit;

    part def BrakingUnit;
    part def RegenBraking :> BrakingUnit;
    part def HydraulicBraking :> BrakingUnit;

    enum def DriveModeChoice {
        enum Eco;
        enum Sport;
    }

    part def VehicleProductLine {
        @Excludes {
            pointA = "powertrain";
            variantA = "electricDrive";
            pointB = "energyStorage";
            variantB = "fuelTank";
            rationale = "Pure EV has no combustion fuel tank.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "electricDrive";
            requirePoint = "braking";
            requireVariant = "regenBraking";
            rationale = "EV mandates regenerative braking.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "hybridDrive";
            requirePoint = "energyStorage";
            requireVariant = "hybridPack";
        }
        @Excludes {
            pointA = "powertrain";
            variantA = "thermalDrive";
            pointB = "energyStorage";
            variantB = "batteryPack";
        }

        variation part powertrain : PowertrainUnit {
            variant part electricDrive : ElectricDrive;
            variant part hybridDrive : HybridDrive;
            variant part thermalDrive : ThermalDrive;
        }
        variation part energyStorage : EnergyStorageUnit {
            variant part batteryPack : BatteryPack;
            variant part hybridPack : HybridPack;
            variant part fuelTank : FuelTank;
        }
        variation part braking : BrakingUnit {
            variant part regenBraking : RegenBraking;
            variant part hydraulicBraking : HydraulicBraking;
        }
        variation attribute driveMode : String {
            variant attribute eco : String = "Eco";
            variant attribute sport : String = "Sport";
        }

        assert constraint evStorage { powertrain == powertrain.electricDrive implies energyStorage == energyStorage.batteryPack }
    }

    part evSedan : VehicleProductLine {
        part :>> powertrain : ElectricDrive;
        part :>> energyStorage : BatteryPack;
        part :>> braking : RegenBraking;
        attribute :>> driveMode = "Eco";
    }
}
"#;
    files.insert("product_line.sysml".to_string(), src.to_string());

    let parsed = parse_and_analyze_map(&files);
    let err_or_warn: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "MBPLE workspace must parse without errors/warnings: {err_or_warn:?}"
    );
    assert!(workspace_has_variability(&parsed.graph));

    let model = extract_variability_model(&parsed.graph);
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "powertrain" && p.variants.len() == 3),
        "points: {:?}",
        model.points
    );
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "energyStorage" && p.variants.len() == 3),
        "points: {:?}",
        model.points
    );
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "driveMode" && p.discipline == VariationDiscipline::Parameters),
        "expected driveMode parameter variation: {:?}",
        model.points
    );
    assert!(
        model.constraints.len() >= 5,
        "expected @Excludes, @Requires, and assert constraint: {:?}",
        model.constraints
    );
    assert_eq!(model.configurations.len(), 1);
    assert_eq!(
        model.configurations[0]
            .selections
            .get("powertrain")
            .map(String::as_str),
        Some("electricDrive")
    );

    // Selecting electricDrive must block fuelTank & hybridPack & hydraulicBraking in real time.
    let mut partial = BTreeMap::new();
    partial.insert("powertrain".to_string(), "electricDrive".to_string());
    let eval_partial = evaluate_configuration(&model, &partial);
    assert!(eval_partial.is_consistent);
    assert!(!eval_partial.is_complete);
    assert!(
        eval_partial
            .blocked_choices
            .iter()
            .any(|b| b.point_name == "energyStorage" && b.variant_name == "fuelTank"),
        "fuelTank must be blocked when electricDrive is active: {:?}",
        eval_partial.blocked_choices
    );
    assert!(
        eval_partial
            .blocked_choices
            .iter()
            .any(|b| b.point_name == "braking" && b.variant_name == "hydraulicBraking"),
        "hydraulicBraking must be blocked when electricDrive requires regenBraking: {:?}",
        eval_partial.blocked_choices
    );

    // Auto-complete partial selection with hybridDrive.
    let mut partial_hybrid = BTreeMap::new();
    partial_hybrid.insert("powertrain".to_string(), "hybridDrive".to_string());
    let completed = autocomplete_configuration(&model, &partial_hybrid)
        .expect("hybridDrive partial config must auto-complete");
    assert_eq!(
        completed.get("energyStorage").map(String::as_str),
        Some("hybridPack")
    );

    // Verify valid configuration with Z3 / interval bridge -> SAT
    let sat_rep = verify_configuration_with_z3(&model, &completed);
    assert!(
        sat_rep.sat_status.starts_with("SAT"),
        "expected SAT status, got: {sat_rep:?}"
    );

    // Verify conflicting configuration -> UNSAT
    let mut conflict = BTreeMap::new();
    conflict.insert("powertrain".to_string(), "electricDrive".to_string());
    conflict.insert("energyStorage".to_string(), "fuelTank".to_string());
    let unsat_rep = verify_configuration_with_z3(&model, &conflict);
    assert_eq!(unsat_rep.sat_status, "UNSAT");
    assert!(!unsat_rep.unsat_reasons.is_empty());

    // Materialize into SysML v2 and re-parse with 0 errors/warnings
    let mat_block =
        materialize_configuration_sysml(&model, "customEv", "VehicleProductLine", &completed);
    let last_brace = src.rfind('}').unwrap();
    let updated_src = format!("{}\n{}\n}}", &src[..last_brace], mat_block);
    files.insert("product_line.sysml".to_string(), updated_src);
    let reparsed = parse_and_analyze_map(&files);
    let re_errs: Vec<_> = reparsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        re_errs.is_empty(),
        "materialized SysML v2 must parse cleanly: {re_errs:?}\nBlock:\n{mat_block}"
    );

    let csv = format_variability_csv(&model, &eval_partial, &partial);
    assert!(csv.contains("powertrain,electricDrive,true,Selected"));
    assert!(csv.contains("energyStorage,fuelTank,false,Blocked"));
    let md = format_variability_markdown(&model, &eval_partial, &partial);
    assert!(md.contains("MBPLE Configuration Matrix"));
    assert!(md.contains("evSedan"));
}

#[test]
fn suspect_links_baseline_transitive_propagation_ack_reflag_and_lint() {
    use crate::suspect::{
        analyze_suspect_links, compute_element_snapshot, format_suspect_csv,
        format_suspect_markdown, plan_acknowledge_edits, plan_baseline_edits, plan_reflag_edits,
        run_suspect_lint, SuspectLinkKind, SuspectStatus,
    };
    use syssur_model::SuspectImpact;

    let initial_src = r#"
package TraceChain {
    private import ScalarValues::*;
    private import RequirementDerivation::*;
    private import ModelingMetadata::*;

    part def BrakeUnit;
    part def AbstractController {
        doc /* Generic braking control interface */
    }
    part brakeCtrl : BrakeUnit {
        satisfy reqSub;
    }

    #refinement dependency brakeRefined to AbstractController;
    part brakeRefined : AbstractController {
        doc /* Refined 200Hz ABS controller */
    }

    requirement <'REQ-01'> reqSystem {
        doc /* Stop distance must stay under 35m. */
        attribute maxTimeS : Real = 1.0;
    }

    requirement <'REQ-01.1'> reqSub {
        doc /* Brake actuator response requirement. */
        attribute maxLatencyMs : Real = 50.0;
    }

    #derivation connection {
        end #original ::> reqSystem;
        end #derive ::> reqSub;
    }

    verification def BrakeTest {
        objective {
            verify reqSub;
        }
    }
}
"#;

    let mut files = BTreeMap::new();
    files.insert("chain.sysml".to_string(), initial_src.to_string());

    let parsed = parse_and_analyze_map(&files);
    let err_or_warn: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "initial workspace errs: {err_or_warn:?}"
    );

    // 1. Formatting invariance check
    let reformatted_src =
        initial_src.replace("    attribute maxTimeS", "        attribute maxTimeS");
    let mut fmt_files = BTreeMap::new();
    fmt_files.insert("chain.sysml".to_string(), reformatted_src);
    let fmt_parsed = parse_and_analyze_map(&fmt_files);
    let req_sys_id = syssur_model::ElementId::new("TraceChain::reqSystem");
    assert_eq!(
        compute_element_snapshot(&parsed.graph, &req_sys_id).fingerprint,
        compute_element_snapshot(&fmt_parsed.graph, &req_sys_id).fingerprint
    );

    // 2. Unbaselined workspace -> Unbaselined statuses and 0 suspect lint warnings
    let rep_unbaselined = analyze_suspect_links(&parsed.graph);
    assert_eq!(
        rep_unbaselined.links.len(),
        4,
        "expected Derive, Refine, Satisfy, Verify: {:?}",
        rep_unbaselined.links
    );
    assert_eq!(rep_unbaselined.unbaselined_count, 4);
    assert!(run_suspect_lint(&parsed.graph).is_empty());

    // 3. Initialize baseline -> clean SysML v2 edits, 0 errors/warnings, all Clean
    let baseline_edits =
        plan_baseline_edits(&files, &parsed.graph, "alice", "2026-12-13T10:00:00Z");
    assert!(!baseline_edits.is_empty());
    for (f, content) in baseline_edits {
        files.insert(f, content);
    }
    let baselined = parse_and_analyze_map(&files);
    let base_errs: Vec<_> = baselined
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        base_errs.is_empty(),
        "baselined SysML v2 must have 0 errors/warnings: {base_errs:?}\n{}",
        files["chain.sysml"]
    );
    let rep_clean = analyze_suspect_links(&baselined.graph);
    assert_eq!(
        rep_clean.clean_count, 4,
        "expected 4 clean links: {rep_clean:?}"
    );
    assert_eq!(rep_clean.total_suspect_count(), 0);

    // 4. Modify upstream reqSystem -> DirectSuspect on Derive, TransitiveSuspect on Satisfy & Verify
    let modified_src = files["chain.sysml"].replace(
        "/* Stop distance must stay under 35m. */",
        "/* Stop distance must stay under 28m. */",
    );
    files.insert("chain.sysml".to_string(), modified_src);
    let drifted = parse_and_analyze_map(&files);
    let rep_drift = analyze_suspect_links(&drifted.graph);
    assert_eq!(
        rep_drift.direct_suspect_count, 1,
        "drift rep: {rep_drift:?}"
    );
    assert_eq!(
        rep_drift.transitive_suspect_count, 2,
        "expected Satisfy & Verify transitive: {rep_drift:?}"
    );

    let derive_link = rep_drift
        .links
        .iter()
        .find(|l| l.kind == SuspectLinkKind::Derive)
        .unwrap()
        .clone();
    assert_eq!(derive_link.status, SuspectStatus::DirectSuspect);
    assert!(derive_link.diffs.iter().any(|d| d.field == "doc"));

    let satisfy_link = rep_drift
        .links
        .iter()
        .find(|l| l.kind == SuspectLinkKind::Satisfy)
        .unwrap()
        .clone();
    assert_eq!(satisfy_link.status, SuspectStatus::TransitiveSuspect);
    assert_eq!(satisfy_link.hops, 2);
    assert_eq!(
        drifted
            .graph
            .suspect_elements
            .get(&syssur_model::ElementId::new("TraceChain::reqSub"))
            .copied(),
        Some(SuspectImpact::Direct)
    );
    assert_eq!(
        drifted
            .graph
            .suspect_elements
            .get(&syssur_model::ElementId::new("TraceChain::brakeCtrl"))
            .copied(),
        Some(SuspectImpact::Transitive)
    );

    let lint_diags = run_suspect_lint(&drifted.graph);
    assert_eq!(lint_diags.len(), 3);
    assert!(lint_diags
        .iter()
        .all(|d| d.rule.as_deref() == Some("suspect-link")));

    let csv = format_suspect_csv(&rep_drift);
    assert!(csv.contains("Direct Suspect") && csv.contains("Transitive Suspect"));
    let md = format_suspect_markdown(&rep_drift);
    assert!(md.contains("Suspect Links Report"));

    // 5. Acknowledge direct + transitive suspect links -> re-parses cleanly & returns to Clean
    let suspect_ids: Vec<String> = rep_drift
        .links
        .iter()
        .filter(|l| l.status.is_suspect())
        .map(|l| l.id.clone())
        .collect();
    let ack_edits = plan_acknowledge_edits(
        &files,
        &drifted.graph,
        &suspect_ids,
        "bob",
        "2026-12-13T11:00:00Z",
        "Verified 28m margin is satisfied",
    );
    for (f, content) in ack_edits {
        files.insert(f, content);
    }
    let acked = parse_and_analyze_map(&files);
    let ack_errs: Vec<_> = acked
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        ack_errs.is_empty(),
        "acknowledged SysML v2 must have 0 errors/warnings: {ack_errs:?}\n{}",
        files["chain.sysml"]
    );
    let rep_acked = analyze_suspect_links(&acked.graph);
    assert_eq!(
        rep_acked.total_suspect_count(),
        0,
        "after ack: {rep_acked:?}"
    );
    assert!(acked.graph.suspect_elements.is_empty());

    // 6. Re-flag direct link restores DirectSuspect + downstream TransitiveSuspect
    let reflag_edits =
        plan_reflag_edits(&files, &acked.graph, std::slice::from_ref(&derive_link.id));
    for (f, content) in reflag_edits {
        files.insert(f, content);
    }
    let reflagged = parse_and_analyze_map(&files);
    let rep_reflagged = analyze_suspect_links(&reflagged.graph);
    assert_eq!(rep_reflagged.direct_suspect_count, 1);
}

#[test]
fn req_engineering_numbering_uniqueness_glossary_and_formalization() {
    use crate::req_engineering::{
        analyze_requirements, format_req_analysis_csv, format_req_analysis_markdown,
        next_requirement_id, plan_add_glossary_term, plan_assign_missing_ids,
        plan_fix_duplicate_ids, plan_insert_formalized_constraint, GlossaryEntry, GlossarySource,
        IdUniquenessStatus, QualityFindingKind,
    };

    let src = r#"
package ReqEngDemo {
    private import ScalarValues::*;
    private import RequirementsEngineering::*;

    @IdScheme {
        prefix = "SYS";
        padWidth = 3;
        separator = "-";
        hierarchical = true;
    }

    @GlossaryTerm {
        termName = "puissance moteur";
        aliases = "motor power, continuous power";
        termDefinition = "Continuous mechanical power output at shaft";
        bindsTo = "pt.maxPowerKW";
        unitSymbol = "kW";
        category = "Powertrain";
    }

    part def Powertrain {
        attribute maxPowerKW : Real;
        attribute operatingTempC : Real;
    }

    requirement def <'SYS-001'> MotorPowerReq {
        doc /* Le groupe motopropulseur doit fournir une puissance moteur d'au moins 12 kW. */
        subject pt : Powertrain;
        requirement childLatencyReq {
            doc /* The controller shall respond within 50 ms. */
        }
    }

    requirement def <'SYS-001'> DuplicateIdReq {
        doc /* The system should be fast and sufficient for normal operation. */
    }

    requirement def ThermalRangeReq {
        doc /* The powertrain shall maintain operating temp between 20 and 60 °C. */
        subject pt : Powertrain;
    }
}
"#;
    let mut files = BTreeMap::new();
    files.insert("reqs.sysml".to_string(), src.to_string());

    let parsed = parse_and_analyze_map(&files);
    // Active uniqueness control must raise `req-duplicate-id` Error with Quick-Fix!
    let dup_diag = parsed
        .graph
        .diagnostics
        .iter()
        .find(|d| d.rule.as_deref() == Some("req-duplicate-id"))
        .expect("duplicate short_id must trigger req-duplicate-id error");
    assert_eq!(dup_diag.severity, syssur_model::DiagnosticSeverity::Error);
    assert!(
        !dup_diag.fixes.is_empty(),
        "req-duplicate-id must provide a Quick-Fix"
    );

    let rep = analyze_requirements(&parsed.graph);
    assert_eq!(rep.duplicate_id_count, 1);
    assert_eq!(rep.missing_id_count, 2);

    // Next ID for child of SYS-001 must be hierarchical SYS-001.1
    let pkg_id = syssur_model::ElementId::new("ReqEngDemo");
    let parent_id = syssur_model::ElementId::new("ReqEngDemo::MotorPowerReq");
    assert_eq!(
        next_requirement_id(&parsed.graph, Some(&pkg_id), Some(&parent_id)),
        "SYS-001.1"
    );

    // Check French glossary match + quantitative formalization (`pt.maxPowerKW >= 12.0`)
    let power_item = rep
        .items
        .iter()
        .find(|i| i.name == "MotorPowerReq")
        .expect("MotorPowerReq item");
    assert!(
        power_item
            .matched_glossary_terms
            .iter()
            .any(|t| t == "puissance moteur"),
        "expected glossary match: {:?}",
        power_item.matched_glossary_terms
    );
    let power_sug = power_item
        .suggestions
        .first()
        .expect("expected >= 12.0 kW suggestion")
        .clone();
    assert_eq!(power_sug.lhs, "pt.maxPowerKW");
    assert_eq!(power_sug.operator, ">=");
    assert!(power_sug
        .sysml_snippet
        .contains("require constraint { pt.maxPowerKW >= 12.0 }"));

    // Check INCOSE ambiguity findings on DuplicateIdReq
    let amb_item = rep
        .items
        .iter()
        .find(|i| i.name == "DuplicateIdReq")
        .expect("DuplicateIdReq item");
    assert!(amb_item.quality_score < 80);
    assert!(amb_item
        .findings
        .iter()
        .any(|f| f.kind == QualityFindingKind::AmbiguousTerm));

    // Check range formalization on ThermalRangeReq
    let therm_item = rep
        .items
        .iter()
        .find(|i| i.name == "ThermalRangeReq")
        .expect("ThermalRangeReq item");
    let therm_sug = therm_item
        .suggestions
        .first()
        .expect("expected 20..60 range suggestion")
        .clone();
    assert!(
        therm_sug.sysml_snippet.contains(">= 20.0") && therm_sug.sysml_snippet.contains("<= 60.0"),
        "range snippet: {}",
        therm_sug.sysml_snippet
    );

    // Apply: assign missing IDs, fix duplicate IDs, insert formalized constraint, add glossary term
    for (f, c) in plan_assign_missing_ids(&files, &parsed.graph) {
        files.insert(f, c);
    }
    let after_missing = parse_and_analyze_map(&files);
    for (f, c) in plan_fix_duplicate_ids(&files, &after_missing.graph) {
        files.insert(f, c);
    }
    let after_dups = parse_and_analyze_map(&files);
    let rep_unique = analyze_requirements(&after_dups.graph);
    assert_eq!(
        rep_unique.duplicate_id_count, 0,
        "duplicates fixed: {rep_unique:?}"
    );
    assert_eq!(
        rep_unique.missing_id_count, 0,
        "missing IDs assigned: {rep_unique:?}"
    );
    assert!(rep_unique
        .items
        .iter()
        .all(|i| i.id_status == IdUniquenessStatus::Unique));
    // First SYS-001 preserved, child assigned SYS-001.1
    assert_eq!(
        rep_unique
            .items
            .iter()
            .find(|i| i.name == "MotorPowerReq")
            .and_then(|i| i.short_id.as_deref()),
        Some("SYS-001")
    );
    assert_eq!(
        rep_unique
            .items
            .iter()
            .find(|i| i.name == "childLatencyReq")
            .and_then(|i| i.short_id.as_deref()),
        Some("SYS-001.1")
    );

    // Insert formalized constraint on MotorPowerReq and add new @GlossaryTerm
    for (f, c) in
        plan_insert_formalized_constraint(&files, &after_dups.graph, &parent_id, &power_sug)
    {
        files.insert(f, c);
    }
    let after_formal = parse_and_analyze_map(&files);
    let new_term = GlossaryEntry {
        term: "stopping distance".to_string(),
        aliases: vec!["distance d'arrêt".to_string()],
        definition: "Total vehicle deceleration distance to standstill".to_string(),
        binds_to: "stopDistanceM".to_string(),
        unit: "m".to_string(),
        category: "Braking".to_string(),
        source: GlossarySource::Metadata,
        element_id: None,
    };
    for (f, c) in plan_add_glossary_term(&files, &after_formal.graph, &pkg_id, &new_term) {
        files.insert(f, c);
    }
    let final_parsed = parse_and_analyze_map(&files);
    let final_errs: Vec<_> = final_parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        final_errs.is_empty(),
        "final req_engineering workspace must have 0 errors/warnings: {final_errs:?}\n{}",
        files["reqs.sysml"]
    );
    let final_rep = analyze_requirements(&final_parsed.graph);
    assert!(final_rep
        .glossary
        .iter()
        .any(|g| g.term == "stopping distance"));
    assert!(format_req_analysis_csv(&final_rep).contains("SYS-001"));
    assert!(format_req_analysis_markdown(&final_rep).contains("Requirements Engineering"));
}

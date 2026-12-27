use super::*;

#[test]
fn prepared_stdlib_cache_key_invalidates_every_revision_input() {
    let sources = [
        (
            "Kernel Libraries/ScalarValues.kerml",
            "package ScalarValues;",
        ),
        ("Systems Library/Parts.sysml", "package Parts;"),
    ];
    let base = stdlib_content_key_for(
        sources.iter().map(|(name, source)| (*name, *source)),
        "release-a",
        1,
        b"toolkit-a",
    );

    let changed_source = [
        (
            "Kernel Libraries/ScalarValues.kerml",
            "package ScalarValues { }",
        ),
        ("Systems Library/Parts.sysml", "package Parts;"),
    ];
    assert_ne!(
        base,
        stdlib_content_key_for(
            changed_source.iter().map(|(name, source)| (*name, *source)),
            "release-a",
            1,
            b"toolkit-a",
        ),
        "library source changes must invalidate prepared cache"
    );
    assert_ne!(
        base,
        stdlib_content_key_for(
            sources.iter().map(|(name, source)| (*name, *source)),
            "release-b",
            1,
            b"toolkit-a",
        ),
        "specification revision changes must invalidate prepared cache"
    );
    assert_ne!(
        base,
        stdlib_content_key_for(
            sources.iter().map(|(name, source)| (*name, *source)),
            "release-a",
            2,
            b"toolkit-a",
        ),
        "specification content changes must invalidate prepared cache"
    );
    assert_ne!(
        base,
        stdlib_content_key_for(
            sources.iter().map(|(name, source)| (*name, *source)),
            "release-a",
            1,
            b"toolkit-b",
        ),
        "toolkit lock changes must invalidate prepared cache"
    );
}

#[test]
fn parses_ptc_25_04_31_simple_vehicle_model_against_stdlib() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    assert!(
        parse_source(&src).diagnostics.is_empty(),
        "expected 0 syntax parse errors on ptc-25-04-31.sysml"
    );
    let mut files = BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src);
    let parsed = SysmlEngine::parse_workspace(&files);
    let model_diags = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !d.is_lint)
        .count();
    assert!(
        model_diags <= 30,
        "expected <= 30 genuine model diagnostics after stdlib load (down from 252), got {model_diags}"
    );
    for pkg in [
        "ISQ",
        "SI",
        "Quantities",
        "Views",
        "ModelingMetadata",
        "ShapeItems",
        "TradeStudies",
        "VerificationCases",
        "RiskMetadata",
        "Time::DateTime",
    ] {
        let needle = format!("unresolved reference `{pkg}");
        assert!(
            !parsed
                .graph
                .diagnostics
                .iter()
                .any(|d| d.message.contains(&needle)),
            "unexpected unresolved stdlib reference to {pkg}"
        );
    }
    assert!(!parsed.graph.part_defs.is_empty());
    assert!(parsed
        .graph
        .top_level_parts
        .keys()
        .any(|id| id.short_name() == "vehicle_b"));
    assert!(parsed
        .graph
        .states
        .keys()
        .any(|id| id.short_name() == "vehicleStates"));
    assert!(parsed
        .graph
        .views
        .keys()
        .any(|id| id.short_name() == "vehiclePartsTree_Safety"));
    assert!(!parsed.graph.requirements.is_empty());
}

#[test]
fn extracts_ptc_25_04_31_domain_libraries_and_causation() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut files = BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src);
    files.insert(
        "cause.sysml".into(),
        r#"package HazardModel {
private import CauseAndEffect::*;
occurrence powerLoss;
occurrence controllerBrownout;
#causation connection {
    end #cause ::> powerLoss;
    end #effect ::> controllerBrownout;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;

    // §9.7 Geometry (ShapeItems::Box on vehicle_b: 4800 x 1840 x 1350 mm)
    let box_geom = parsed
        .geometry_items
        .values()
        .find(|g| g.shape_kind == ShapeKind::Box && g.length_um == Some(4_800_000))
        .expect("expected 4800 mm Box geometry on vehicle_b");
    assert_eq!(box_geom.width_um, Some(1_840_000));
    assert_eq!(box_geom.height_um, Some(1_350_000));

    // §9.3 Metadata (@Risk, @StatusInfo, @Rationale, #mop, #moe)
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "Risk" && !m.properties.is_empty()),
        "expected @Risk metadata annotation with properties"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "StatusInfo" && m.properties.contains_key("status")),
        "expected @StatusInfo metadata annotation"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "Rationale" && m.properties.contains_key("text")),
        "expected @Rationale metadata annotation"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.is_prefix && m.metaclass == "mop"),
        "expected #mop prefix metadata"
    );

    // §9.5 Cause & Effect + §9.6 Requirement Derivation + #refinement
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Derivation),
        "expected #derivation connection in ptc-25-04-31"
    );
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Refinement),
        "expected #refinement dependency in ptc-25-04-31"
    );
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Causation
                && c.source_path == "powerLoss"
                && c.target_path == "controllerBrownout"),
        "expected #causation connection powerLoss -> controllerBrownout"
    );

    // §9.4 TradeStudies::TradeStudy
    let ts = parsed
        .trade_studies
        .values()
        .find(|t| t.name == "engineTradeOffAnalysis")
        .expect("expected engineTradeOffAnalysis TradeStudy");
    assert_eq!(ts.alternatives.len(), 2);
    assert!(ts
        .alternatives
        .iter()
        .any(|a| a.name == "vehicle_b_engine4cyl" && a.attributes.contains_key("engine.mass")));
}

#[test]
fn stdlib_catalog_external_libs_units_and_interchange_round_trip() {
    // Catalog covers all 94 OMG stdlib files plus Syssur domain libraries
    let catalog = stdlib_catalog();
    let omg_count = catalog
        .iter()
        .filter(|e| e.category != LibraryCategory::SyssurDomain)
        .count();
    assert_eq!(omg_count, 94, "expected 94 bundled OMG stdlib files");
    assert!(
        catalog
            .iter()
            .any(|e| e.category == LibraryCategory::SyssurDomain
                && e.package_name == "AutomotiveSafety"),
        "expected AutomotiveSafety in SyssurDomain catalog"
    );
    let risk_src = stdlib_source("RiskMetadata").expect("RiskMetadata stdlib source");
    let syms = parse_library_symbols("RiskMetadata", risk_src, LibraryCategory::Domain);
    assert!(
        syms.iter().any(|s| s.name == "Risk"
            && s.normative_uuid
                == interchange::normative_library_uuid("RiskMetadata::Risk", false)),
        "expected normative OMG UUID v5 for RiskMetadata::Risk"
    );

    // External custom library mounting resolves user imports cleanly
    let mut ext = BTreeMap::new();
    ext.insert(
        "company_lib.sysml".into(),
        "library package CompanyLib { part def TelemetryRadio; }".into(),
    );
    let mut user = BTreeMap::new();
    user.insert(
        "robot.sysml".into(),
        r#"package MyRobot {
private import CompanyLib::*;
part def Robot {
    part radio : TelemetryRadio;
}
}"#
        .into(),
    );
    let res = SysmlEngine::parse_workspace_with_libraries(&user, &ext);
    let errors: Vec<_> = res
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "expected 0 errors with external lib: {errors:?}"
    );

    // §9.8 Unit conversion helpers
    assert_eq!(
        units::parse_length_to_micrometers("4800 [mm]"),
        Some(4_800_000)
    );
    assert_eq!(
        units::parse_quantity_to_si_hint("4800 [mm]").as_deref(),
        Some("4.8 m")
    );
    assert_eq!(
        units::parse_quantity_to_si_hint("100 [degC]").as_deref(),
        Some("373.15 K")
    );

    // §9.1 Compact JSON, Full JSON, XMI, and .kpar ZIP round-trip
    let compact = interchange::export_compact_json(&user, &ext).expect("compact json");
    assert!(compact.contains("TelemetryRadio") || compact.contains("@type"));
    let lifted = interchange::import_interchange_json(&compact).expect("import json");
    assert!(!lifted.is_empty());

    let full = interchange::export_full_json(&user, &ext).expect("full json");
    assert!(full.contains("PartDefinition") || full.contains("@id"));

    let xmi = interchange::export_xmi(&user, &ext).expect("xmi export");
    assert!(xmi.contains("<xmi:XMI") && xmi.contains("xmi:id="));

    let kpar_bytes = interchange::export_kpar("my-robot", &user, &ext).expect("kpar export");
    let kpar_back = interchange::import_kpar(&kpar_bytes).expect("kpar import");
    assert_eq!(kpar_back.project_name, "my-robot");
    assert!(kpar_back.metamodel.is_some());
    assert!(kpar_back.checksums.contains_key("robot.sysml"));
    assert!(kpar_back.files.iter().any(|(n, _)| n == "robot.sysml"));
    assert!(kpar_back
        .files
        .iter()
        .any(|(n, _)| n == "company_lib.sysml"));
    assert_eq!(
        kpar_back.metadata_index.get("MyRobot").map(String::as_str),
        Some("robot.sysml")
    );
}

#[test]
fn kpar_schema_checksums_and_omg_archives_round_trip() {
    let mut files = BTreeMap::new();
    files.insert(
        "model.sysml".into(),
        "package SysPkg { part def Wheel; }".into(),
    );
    let archive_bytes = interchange::export_kpar("sysml-demo", &files, &BTreeMap::new())
        .expect("export SysML kpar");

    let entries = interchange::read_zip(&archive_bytes).expect("read zip");
    assert!(entries.iter().all(|(name, _)| {
        name == ".project.json" || name == ".meta.json" || name.ends_with(".sysml")
    }));
    let proj_raw = entries
        .iter()
        .find(|(n, _)| n == ".project.json")
        .map(|(_, b)| b.clone())
        .expect(".project.json");
    let proj_json: serde_json::Value = serde_json::from_slice(&proj_raw).expect("project json");
    assert_eq!(proj_json["name"], "sysml-demo");
    assert!(
        proj_json.get("metamodel").is_none(),
        "KerML §10.3 puts metamodel in .meta.json, not .project.json"
    );
    assert!(proj_json["usage"].is_array());

    let meta_raw = entries
        .iter()
        .find(|(n, _)| n == ".meta.json")
        .map(|(_, b)| b.clone())
        .expect(".meta.json");
    let meta_json: serde_json::Value = serde_json::from_slice(&meta_raw).expect("meta json");
    assert_eq!(meta_json["index"]["SysPkg"], "model.sysml");
    assert_eq!(
        meta_json["metamodel"],
        "https://www.omg.org/spec/SysML/20250201"
    );
    assert_eq!(meta_json["checksum"]["model.sysml"]["algorithm"], "SHA256");
    assert_eq!(
        meta_json["checksum"]["model.sysml"]["value"]
            .as_str()
            .map(str::len),
        Some(64)
    );
    assert_ne!(
        meta_json["created"].as_str().unwrap_or(""),
        "2026-11-29T00:00:00Z"
    );

    let parsed_kpar = interchange::import_kpar(&archive_bytes).expect("import valid kpar");
    assert_eq!(parsed_kpar.checksums.len(), 1);

    // Corrupt model.sysml while keeping valid ZIP CRCs to test SHA-256 verification.
    let mut tampered_entries: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|(n, b)| {
            if n == "model.sysml" {
                (n, b"package SysPkg { part def Tampered; }".to_vec())
            } else {
                (n, b)
            }
        })
        .collect();
    tampered_entries.sort_by(|a, b| a.0.cmp(&b.0));
    let refs: Vec<(&str, &[u8])> = tampered_entries
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let tampered_zip = interchange::write_zip(&refs).expect("re-zip tampered");
    let err = interchange::import_kpar(&tampered_zip).expect_err("must reject SHA-256 mismatch");
    assert!(err.contains("SHA-256 checksum mismatch"), "got: {err}");

    // The KPAR container is shared by SysML and KerML, but one archive cannot mix them.
    let kerml_files = BTreeMap::from([(
        "types.kerml".to_string(),
        "standard library package KerPkg { datatype Scalar; }".to_string(),
    )]);
    let kerml_bytes = interchange::export_kpar("kerml-demo", &kerml_files, &BTreeMap::new())
        .expect("export KerML kpar");
    let imported_kerml = interchange::import_kpar(&kerml_bytes).expect("import KerML kpar");
    assert_eq!(
        imported_kerml.metamodel.as_deref(),
        Some("https://www.omg.org/spec/KerML/20250201")
    );
    files.insert(
        "types.kerml".into(),
        "standard library package KerPkg { datatype Scalar; }".into(),
    );
    let mixed_err = interchange::export_kpar("mixed", &files, &BTreeMap::new())
        .expect_err("mixed SysML and KerML export must fail");
    assert!(
        mixed_err.contains("mix .sysml and .kerml"),
        "got: {mixed_err}"
    );
    files.clear();
    files.insert("notes.txt".into(), "not a model".into());
    assert!(
        interchange::export_kpar("invalid", &files, &BTreeMap::new()).is_err(),
        "unsupported extensions must fail export"
    );

    // Verify all official OMG .kpar archives when SysML-v2-Release is present.
    let omg_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../SysML-v2-Release/sysml.library.kpar");
    if omg_dir.is_dir() {
        let mut count = 0usize;
        for entry in std::fs::read_dir(&omg_dir).expect("read omg kpar dir") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|s| s.to_str()) == Some("kpar") {
                let bytes = std::fs::read(&path).expect("read omg kpar");
                let imported = interchange::import_kpar(&bytes)
                    .unwrap_or_else(|e| panic!("failed to import {}: {e}", path.display()));
                assert!(imported.metamodel.is_some());
                assert!(!imported.checksums.is_empty());
                assert!(!imported.files.is_empty());
                count += 1;
            }
        }

        assert!(
            count >= 10,
            "expected >= 10 official .kpar archives, got {count}"
        );
    }
}

#[test]
fn kpar_import_rejects_incomplete_and_nonconformant_archives() {
    let source = b"package Valid { part def Item; }";
    let checksum = interchange::sha256_hex(source);
    let mut entries = vec![
        (
            ".project.json".to_string(),
            br#"{"name":"valid","description":"test","version":"1.0","usage":[]}"#.to_vec(),
        ),
        (
            ".meta.json".to_string(),
            serde_json::to_vec(&serde_json::json!({
                "index": {"Valid": "model.sysml"},
                "created": "2025-01-01T00:00:00Z",
                "metamodel": "https://www.omg.org/spec/SysML/20250201",
                "checksum": {
                    "model.sysml": {"algorithm": "SHA256", "value": checksum}
                }
            }))
            .expect("serialize meta"),
        ),
        ("model.sysml".to_string(), source.to_vec()),
    ];
    let archive = |entries: &[(String, Vec<u8>)]| {
        let refs: Vec<_> = entries
            .iter()
            .map(|(name, body)| (name.as_str(), body.as_slice()))
            .collect();
        interchange::write_zip(&refs).expect("write archive")
    };
    assert!(interchange::import_kpar(&archive(&entries)).is_ok());

    for (description, remove_name) in [
        ("missing project metadata", ".project.json"),
        ("missing meta metadata", ".meta.json"),
        ("missing model", "model.sysml"),
    ] {
        let incomplete: Vec<_> = entries
            .iter()
            .filter(|(name, _)| name != remove_name)
            .cloned()
            .collect();
        let err = interchange::import_kpar(&archive(&incomplete))
            .expect_err(&format!("{description} should fail"));
        assert!(!err.is_empty(), "{description}");
    }

    let original_meta = entries[1].1.clone();
    let mut missing_checksum: serde_json::Value =
        serde_json::from_slice(&original_meta).expect("parse meta");
    missing_checksum
        .as_object_mut()
        .expect("meta object")
        .remove("checksum");
    entries[1].1 = serde_json::to_vec(&missing_checksum).expect("serialize meta");
    assert!(interchange::import_kpar(&archive(&entries))
        .expect_err("missing checksum must fail")
        .contains("checksum"));
    let mut missing_schema: serde_json::Value =
        serde_json::from_slice(&original_meta).expect("parse meta");
    missing_schema
        .as_object_mut()
        .expect("meta object")
        .remove("metamodel");
    entries[1].1 = serde_json::to_vec(&missing_schema).expect("serialize meta");
    assert!(interchange::import_kpar(&archive(&entries))
        .expect_err("missing metamodel schema must fail")
        .contains("metamodel"));
    entries[1].1 = original_meta.clone();

    let mut unsupported_schema: serde_json::Value =
        serde_json::from_slice(&original_meta).expect("parse meta");
    unsupported_schema["metamodel"] = "https://example.invalid/metamodel".into();
    entries[1].1 = serde_json::to_vec(&unsupported_schema).expect("serialize meta");
    assert!(interchange::import_kpar(&archive(&entries))
        .expect_err("non-SysML/KerML metamodel must fail")
        .contains("metamodel"));
    entries[1].1 = original_meta;

    entries[0].1 = b"{not-json".to_vec();
    assert!(interchange::import_kpar(&archive(&entries))
        .expect_err("malformed metadata must fail")
        .contains("Malformed .project.json"));
    entries[0].1 = br#"{"name":"valid","description":"test","version":"1.0","usage":[]}"#.to_vec();

    entries.push(("types.kerml".into(), b"package KerPkg {}".to_vec()));
    assert!(interchange::import_kpar(&archive(&entries))
        .expect_err("mixed model extensions must fail")
        .contains("mixed"));
}

#[test]
fn resolves_standalone_semantic_metadata_user_defined_keywords() {
    let mut files = BTreeMap::new();
    files.insert(
        "sem.sysml".into(),
        r#"package SituationPkg {
private import Metaobjects::SemanticMetadata;
occurrence situations[*] nonunique;
metadata def situation :> SemanticMetadata {
    :>> baseType = situations meta SysML::Usage;
}
#situation def Failure;
#situation batteryLow : Failure;
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let sm = graph
        .semantic_metadata_defs
        .get(&ElementId::new("SituationPkg::situation"))
        .expect("SemanticMetadataDef SituationPkg::situation");
    assert!(
        sm.base_type
            .as_deref()
            .is_some_and(|b| b.contains("SysML::Usage")),
        "expected base_type to include SysML::Usage, got {:?}",
        sm.base_type
    );

    let failure = graph
        .generic_elements
        .get(&ElementId::new("SituationPkg::Failure"))
        .expect("#situation def Failure");
    assert!(failure.is_def);
    assert_eq!(failure.custom_keyword.as_deref(), Some("situation"));

    let bat = graph
        .generic_elements
        .get(&ElementId::new("SituationPkg::batteryLow"))
        .expect("#situation batteryLow");
    assert!(!bat.is_def);
    assert_eq!(bat.custom_keyword.as_deref(), Some("situation"));
    assert_eq!(
        bat.type_ref.as_ref().map(|t| t.short_name()),
        Some("Failure")
    );
}

#[test]
fn extracts_ch8_metadata_bodies_about_targets_and_universal_annotations() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8.sysml".into(),
        r#"package Ch8Meta {
abstract metadata def BaseRisk {
    attribute totalRisk : Integer;
}
metadata def Risk :> BaseRisk {
    attribute likelihood : Integer;
}
metadata def kw1 {
    attribute level : Integer;
}
metadata def kw2 {
    attribute tag : String;
}
metadata def CustomExt :> SemanticMetadata {
    :>> baseType = ItemUsage meta SysML::ItemUsage;
    :>> annotatedElement : SysML::ItemUsage;
}
#kw1 #kw2 metadata def TaggedMeta {
    attribute weight : Real;
}
#CustomExt #kw2 item multiTagged;
part def Engine;
part engine : Engine;
@Risk about engine {
    totalRisk = 3;
    likelihood = 2;
}
metadata m : Risk about engine {
    totalRisk = 4;
}
action act {
    #kw1 action step {
        @Risk { totalRisk = 1; }
    }
    @Risk { likelihood = 5; }
}
state st {
    state sub {
        @Risk { totalRisk = 2; }
    }
    @Risk { likelihood = 6; }
}
port def BusPort {
    #kw1 port subPort;
    @Risk { totalRisk = 7; }
}
view myView {
    @Risk { totalRisk = 8; }
}
calc c {
    @Risk { totalRisk = 9; }
    in x : Real;
    return y : Real;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    let graph = &parsed.graph;

    let base_risk = &graph.generic_elements[&ElementId::new("Ch8Meta::BaseRisk")];
    assert!(base_risk.is_def);
    assert!(graph
        .element_modifiers
        .get(&base_risk.id)
        .is_some_and(|m| m.is_abstract));
    assert!(
        base_risk
            .members
            .iter()
            .any(|m| m.contains("totalRisk : Integer")),
        "BaseRisk members: {:?}",
        base_risk.members
    );
    let risk = &graph.generic_elements[&ElementId::new("Ch8Meta::Risk")];
    assert!(
        risk.members
            .iter()
            .any(|m| m.contains("likelihood : Integer")),
        "Risk members: {:?}",
        risk.members
    );

    let custom_ext = &graph.semantic_metadata_defs[&ElementId::new("Ch8Meta::CustomExt")];
    assert!(
        custom_ext
            .annotated_element_types
            .iter()
            .any(|t| t.contains("ItemUsage")),
        "annotated_element_types: {:?}",
        custom_ext.annotated_element_types
    );

    let tagged_meta = &graph.generic_elements[&ElementId::new("Ch8Meta::TaggedMeta")];
    assert_eq!(tagged_meta.kind, SysmlElementKind::Metadata);
    assert_eq!(tagged_meta.custom_keywords, vec!["kw1", "kw2"]);
    assert!(tagged_meta
        .members
        .iter()
        .any(|m| m.contains("weight : Real")));

    let multi = &graph.generic_elements[&ElementId::new("Ch8Meta::multiTagged")];
    assert_eq!(multi.custom_keywords, vec!["CustomExt", "kw2"]);
    assert_eq!(multi.kind, SysmlElementKind::Item);

    let anon_risk = graph
        .generic_elements
        .values()
        .find(|e| e.kind == SysmlElementKind::Metadata && !e.is_def && e.is_anonymous)
        .expect("expected anonymous @Risk about engine element");
    assert!(anon_risk
        .annotated_elements
        .iter()
        .any(|t| t.short_name() == "engine"));
    assert!(anon_risk.members.contains(&"totalRisk = 3".to_string()));
    assert!(anon_risk.members.contains(&"likelihood = 2".to_string()));

    let named_m = &graph.generic_elements[&ElementId::new("Ch8Meta::m")];
    assert!(!named_m.is_anonymous);
    assert!(named_m
        .annotated_elements
        .iter()
        .any(|t| t.short_name() == "engine"));
    assert!(named_m.members.contains(&"totalRisk = 4".to_string()));

    for (target, key, expected) in [
        ("Ch8Meta::act", "likelihood", "5"),
        ("Ch8Meta::act::step", "totalRisk", "1"),
        ("Ch8Meta::st", "likelihood", "6"),
        ("Ch8Meta::st::sub", "totalRisk", "2"),
        ("Ch8Meta::BusPort", "totalRisk", "7"),
        ("Ch8Meta::myView", "totalRisk", "8"),
        ("Ch8Meta::c", "totalRisk", "9"),
    ] {
        let tid = ElementId::new(target);
        let anns: Vec<_> = graph
            .metadata_annotations
            .iter()
            .filter(|a| {
                a.target == tid && a.properties.get(key).map(String::as_str) == Some(expected)
            })
            .collect();
        assert!(
            !anns.is_empty(),
            "expected @Risk({key}={expected}) on {target}, got: {:?}",
            graph
                .metadata_annotations
                .iter()
                .filter(|a| a.target == tid)
                .collect::<Vec<_>>()
        );
    }

    assert!(graph.metadata_annotations.iter().any(|a| {
        a.target == ElementId::new("Ch8Meta::act::step") && a.is_prefix && a.metaclass == "kw1"
    }));
    assert!(graph.metadata_annotations.iter().any(|a| {
        a.target == ElementId::new("Ch8Meta::BusPort::subPort")
            && a.is_prefix
            && a.metaclass == "kw1"
    }));
}

#[test]
fn evaluates_chained_metadata_access_filter_expr() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8_filter.sysml".into(),
        r#"package Ch8Filter {
metadata def Risk {
    attribute totalRisk : Integer;
}
part engine {
    @Risk { totalRisk = 3; }
}
part chassis {
    @Risk { totalRisk = 1; }
}
view highRiskView {
    expose Ch8Filter::*;
    filter (engine @@ Risk).totalRisk == 3;
}
view wildcardRiskView {
    expose Ch8Filter::*;
    filter engine.metadata.totalRisk == 3;
}
view lowRiskView {
    expose Ch8Filter::*;
    filter (engine @@ Risk).totalRisk == 99;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    let graph = &parsed.graph;

    let high = &graph.views[&ElementId::new("Ch8Filter::highRiskView")];
    assert!(
        high.filter_exprs.iter().any(|fe| matches!(
            fe,
            FilterExpr::ChainedPropertyCheck {
                target,
                metaclass,
                property,
                op: Some(FilterCmpOp::Eq),
                expected: Some(exp),
            } if target == "engine" && metaclass == "Risk" && property == "totalRisk" && exp == "3"
        )),
        "expected ChainedPropertyCheck on highRiskView, got: {:?}",
        high.filter_exprs
    );
    let vf_high = ViewFilter {
        expose_patterns: high.expose_patterns.clone(),
        filter_exprs: high.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(vf_high.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

    let wild = &graph.views[&ElementId::new("Ch8Filter::wildcardRiskView")];
    let vf_wild = ViewFilter {
        expose_patterns: wild.expose_patterns.clone(),
        filter_exprs: wild.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(vf_wild.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

    let low = &graph.views[&ElementId::new("Ch8Filter::lowRiskView")];
    let vf_low = ViewFilter {
        expose_patterns: low.expose_patterns.clone(),
        filter_exprs: low.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(!vf_low.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));
}

#[test]
fn exports_rdf_turtle_and_json_ld_with_oslc_traceability_and_escaping() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../../examples/rover-system/power.sysml").into(),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../../examples/rover-system/vehicle.sysml").into(),
    );
    files.insert(
        "views.sysml".into(),
        include_str!("../../../../examples/rover-system/views.sysml").into(),
    );
    files.insert(
        "notes.sysml".into(),
        r#"package EscapingTest {
    requirement def <'R-ESC'> EscapedReq {
        doc /* Quote "here" and
new line \ backslash */
    }
    part def Actuator;
    satisfy EscapedReq by Actuator;
}"#
        .into(),
    );

    let ttl = crate::interchange::export_rdf_turtle(&files, &BTreeMap::new())
        .expect("RDF/Turtle export succeeds");
    assert!(ttl.contains("@prefix sysml: <https://www.omg.org/spec/SysML/2.0/> ."));
    assert!(ttl.contains("@prefix oslc_rm: <http://open-services.net/ns/rm#> ."));
    assert!(ttl.contains("<urn:uuid:"));
    assert!(ttl.contains("oslc_rm:Requirement"));
    assert!(ttl.contains("oslc_rm:satisfiedBy"));
    assert!(ttl.contains("\\\"here\\\""));
    assert!(ttl.contains("\\\\ backslash"));

    let ld_str = crate::interchange::export_json_ld(&files, &BTreeMap::new())
        .expect("JSON-LD export succeeds");
    let ld_val: serde_json::Value = serde_json::from_str(&ld_str).expect("valid JSON-LD");
    assert!(ld_val["@context"]["oslc_rm"].is_string());
    let graph_nodes = ld_val["@graph"].as_array().expect("@graph array");
    assert!(!graph_nodes.is_empty());
    assert!(
        graph_nodes.iter().any(|n| {
            n["oslc_rm:satisfiedBy"].is_object() || n["oslc_rm:satisfiedBy"].is_array()
        }),
        "expected OSLC satisfiedBy object/array link in JSON-LD @graph"
    );
}

#[test]
fn ambient_git_dependency_metadata_parses_without_warnings() {
    let mut files = BTreeMap::new();
    files.insert(
        "deps.sysml".into(),
        r#"package CrossRepoDemo {
    @GitDependency {
        name = "power-lib";
        repo = "https://example.com/lib.git";
        rev = "v1.0.0";
    }
    part def Controller;
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

#[test]
fn compressed_stdlib_bundle_decompresses_all_sources_cleanly() {
    assert!(crate::STDLIB_BUNDLE_GZ.len() < 400_000);
    assert!(crate::stdlib_sources().len() >= 90);
    let risk = stdlib_source("RiskMetadata").expect("RiskMetadata stdlib source");
    assert!(risk.contains("Risk"));
}

#[test]
fn ambient_alm_item_metadata_and_oslc_rdf_query_work_end_to_end() {
    let mut files = BTreeMap::new();
    files.insert(
        "alm.sysml".into(),
        r#"package AlmDemo {
    private import ScalarValues::*;
    requirement <'CB-101'> BrakingDistance {
        doc /* Vehicle shall stop within 35 meters. */
        attribute brakingDist : Real;
        require constraint { brakingDist <= 35.0 }
        @AlmItem {
            provider = "codebeamer";
            tracker = "1001";
            id = "4201";
            version = "7";
            url = "https://cb.example.com/issue/4201";
            status = "Approved";
            syncHash = "deadbeef";
        }
    }
    constraint def MaxTempConstraint {
        doc /* Operating temp below 85C. */
        @AlmItem {
            provider = "codebeamer";
            tracker = "1002";
            id = "4202";
            version = "3";
            url = "https://cb.example.com/issue/4202";
            status = "Draft";
            syncHash = "cafebabe";
        }
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
        diags.is_empty(),
        "unexpected diagnostics for @AlmItem: {diags:?}"
    );

    let req_uuid = parsed
        .graph
        .element_uuids
        .get(&ElementId::new("AlmDemo::BrakingDistance"))
        .expect("requirement uuid")
        .clone();

    let rdf_xml = crate::rdf::export_rdf_xml(&parsed.graph, Some("https://syssur.local/oslc/res"));
    assert!(rdf_xml.contains("<rdf:RDF"));
    assert!(rdf_xml.contains("owl:sameAs rdf:resource=\"https://cb.example.com/issue/4201\""));
    assert!(rdf_xml.contains("<syssur:almProvider>codebeamer</syssur:almProvider>"));

    let compact = crate::rdf::export_oslc_compact_preview(
        &parsed.graph,
        Some("https://syssur.local/oslc/res"),
        &req_uuid,
    )
    .expect("compact preview");
    assert!(compact.contains("<oslc:Compact"));
    assert!(compact.contains("<dcterms:title>BrakingDistance</dcterms:title>"));
    assert!(compact.contains("<oslc:shortTitle>CB-101</oslc:shortTitle>"));

    let queried = crate::rdf::query_oslc_resources(
        &parsed.graph,
        Some("https://syssur.local/oslc/res"),
        Some(
            "rdf:type=<http://open-services.net/ns/rm#Requirement> and syssur:almTracker=\"1001\"",
        ),
        None,
        crate::rdf::RdfFormat::Turtle,
    )
    .expect("oslc.where query");
    assert!(queried.contains("BrakingDistance"));
    assert!(!queried.contains("MaxTempConstraint"));
}

#[test]
fn ambient_migration_source_metadata_parses_without_warnings() {
    let mut files = BTreeMap::new();
    files.insert(
        "migrated.sysml".into(),
        r#"package MigratedDemo {
    private import ScalarValues::*;
    part def Vehicle {
        @MigrationSource {
            xmiId = "_19_0_1_block_vehicle";
            sourceKind = "uml:Class (Block)";
            dialect = "omg-xmi";
        }
        attribute mass : Real;
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
        diags.is_empty(),
        "unexpected diagnostics for @MigrationSource: {diags:?}"
    );
}

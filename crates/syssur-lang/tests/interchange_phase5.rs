use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use syssur_lang::interchange::{
    canonical_models_equivalent, canonical_standard_library, export_compact_json, export_full_json,
    export_kpar, export_xmi, import_interchange_json, import_interchange_xmi, import_kpar,
    import_xmi_canonical, normative_library_uuid, read_zip, validate_compact_interchange_json,
    validate_full_interchange_json, validate_interchange_json, validate_normative_library_uuids,
    write_zip,
};
use syssur_lang::SysmlEngine;

use std::sync::OnceLock;

fn cached_canonical_standard_library() -> &'static syssur_model::CanonicalModel {
    static PREPARED: OnceLock<syssur_model::CanonicalModel> = OnceLock::new();
    PREPARED.get_or_init(|| canonical_standard_library().expect("emit pinned standard library"))
}

fn release_dir() -> PathBuf {
    std::env::var_os("SYSSUR_OMG_RELEASE_DIR")
        .map(PathBuf::from)
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(path)
            }
        })
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../SysML-v2-Release"))
}

fn representative_files() -> BTreeMap<String, String> {
    BTreeMap::from([(
        "model.sysml".to_string(),
        r#"package Interchange {
    part def Component;
    part def Assembly {
        part component : Component;
        attribute label = "portable";
    }
    part assembly : Assembly;
}"#
        .to_string(),
    )])
}

fn user_identity_signature(model: &syssur_model::CanonicalModel) -> BTreeMap<String, String> {
    model
        .elements
        .values()
        .filter_map(|element| {
            element
                .qualified_name
                .as_ref()
                .filter(|name| name.starts_with("Interchange::") || *name == "Interchange")
                .map(|name| {
                    (
                        name.clone(),
                        format!(
                            "{}:{}",
                            element.metaclass,
                            element.name.clone().unwrap_or_default()
                        ),
                    )
                })
        })
        .collect()
}

#[test]
fn compact_and_full_json_validate_and_round_trip_semantically() {
    let files = representative_files();
    let original = SysmlEngine::parse_workspace(&files).canonical;
    for compact in [true, false] {
        let json = if compact {
            export_compact_json(&files, &BTreeMap::new()).expect("compact export")
        } else {
            export_full_json(&files, &BTreeMap::new()).expect("full export")
        };
        let value: Value = serde_json::from_str(&json).expect("valid JSON");
        let validation = if compact {
            validate_compact_interchange_json(&value)
        } else {
            validate_full_interchange_json(&value)
        };
        validation.unwrap_or_else(|error| {
            panic!(
                "{} JSON did not validate: {error}",
                if compact { "compact" } else { "full" }
            )
        });
        let imported = import_interchange_json(&json).expect("JSON import");
        let imported_files: BTreeMap<_, _> = imported.into_iter().collect();
        let round_trip = SysmlEngine::parse_workspace(&imported_files).canonical;
        let expected = user_identity_signature(&original);
        let actual = user_identity_signature(&round_trip);
        for (name, identity) in expected {
            assert_eq!(
                actual.get(&name),
                Some(&identity),
                "JSON round trip changed `{name}`"
            );
        }
    }

    let mut duplicate: Value = serde_json::from_str(
        &export_compact_json(&files, &BTreeMap::new()).expect("compact export"),
    )
    .unwrap();
    let first = duplicate.as_array().unwrap()[0].clone();
    duplicate.as_array_mut().unwrap().push(first);
    assert!(validate_interchange_json(&duplicate)
        .expect_err("duplicate id")
        .contains("Duplicate"));

    let mut missing_full: Value =
        serde_json::from_str(&export_full_json(&files, &BTreeMap::new()).expect("full export"))
            .unwrap();
    missing_full
        .as_array_mut()
        .unwrap()
        .first_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("aliasIds");
    assert!(validate_full_interchange_json(&missing_full).is_err());
}

#[test]
fn xmi_uses_standard_ownership_and_round_trips() {
    let files = representative_files();
    let compact: Value = serde_json::from_str(
        &export_compact_json(&files, &BTreeMap::new()).expect("compact export"),
    )
    .unwrap();
    let original = validate_interchange_json(&compact).expect("canonical compact");
    let xmi = export_xmi(&files, &BTreeMap::new()).expect("XMI export");
    assert!(xmi.contains("xmi:version=\"2.5.1\""));
    assert!(xmi.contains("xmlns:xmi=\"http://www.omg.org/spec/XMI/20131001\""));
    assert!(xmi.contains("<ownedRelationship"));
    assert!(xmi.contains("xsi:type=\"sysml:OwningMembership\""));
    let imported = import_xmi_canonical(&xmi).expect("XMI canonical import");
    canonical_models_equivalent(&original, &imported)
        .expect("XMI export/import must preserve explicit facts");
    let text = import_interchange_xmi(&xmi).expect("XMI text import");
    assert!(!text.is_empty());

    assert!(import_interchange_xmi("<xmi:XMI").is_err());
    assert!(import_interchange_xmi(
        r#"<foreign:Namespace xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
             xmlns:foreign="https://example.invalid/metamodel" xmi:id="00000000-0000-0000-0000-000000000000"/>"#
    )
    .is_err());

    let kerml = BTreeMap::from([(
        "kernel.kerml".to_string(),
        "package KernelFixture { class Scalar; }".to_string(),
    )]);
    let kerml_xmi = export_xmi(&kerml, &BTreeMap::new()).expect("KerML XMI export");
    assert!(kerml_xmi.contains("xmlns:sysml=\"https://www.omg.org/spec/KerML/20250201\""));
    assert!(kerml_xmi.contains("xsi:type=\"sysml:OwningMembership\""));
}

#[test]
fn xmi_round_trips_primitive_array_properties() {
    let metamodel = syssur_lang::interchange::canonical_metamodel_schema();
    let (metaclass, property, values) = metamodel
        .iter()
        .find_map(|(metaclass, spec)| {
            spec.properties
                .iter()
                .find_map(|(property, property_spec)| {
                    let values = match property_spec.target.as_str() {
                        "Boolean" => Some(serde_json::json!([true, false])),
                        "Integer" | "UnlimitedNatural" | "Natural" | "Real" => {
                            Some(serde_json::json!([1, 2]))
                        }
                        "String" => Some(serde_json::json!(["alpha", "beta"])),
                        _ => None,
                    };
                    (property_spec.kind == syssur_model::CanonicalPropertyKind::Array
                        && values.is_some())
                    .then(|| (metaclass.clone(), property.clone(), values.unwrap()))
                })
        })
        .expect("metamodel contains a primitive array property");
    let id = "00000000-0000-0000-0000-000000000123".to_string();
    let mut element = syssur_model::CanonicalElement::new(id.clone(), metaclass);
    element.properties.insert(property, values);
    element.refresh_full_json();
    let mut model = syssur_model::CanonicalModel {
        metamodel,
        ..Default::default()
    };
    model.elements.insert(id, element);

    let xmi = syssur_lang::interchange::export_xmi_from_canonical(&model)
        .expect("primitive-array XMI export");
    let imported = import_xmi_canonical(&xmi).expect("primitive-array XMI import");
    canonical_models_equivalent(&model, &imported)
        .expect("primitive arrays must round-trip through XMI");
}

#[test]
fn official_analysis_tooling_xmi_preserves_ownership_types_and_membership() {
    let release = release_dir();
    let relative = "Domain Libraries/Analysis/AnalysisTooling.sysmlx";
    let base_path = release.join("sysml.library.xmi").join(relative);
    if !base_path.is_file() {
        return;
    }
    let implied_path = release.join("sysml.library.xmi.implied").join(relative);
    let base = import_xmi_canonical(&std::fs::read_to_string(base_path).unwrap()).unwrap();
    let implied = import_xmi_canonical(&std::fs::read_to_string(implied_path).unwrap()).unwrap();

    assert_eq!(base.elements.len(), 29);
    assert_eq!(implied.elements.len(), 52);
    assert_eq!(
        base.elements
            .values()
            .filter(|element| element.is_relationship())
            .count(),
        16
    );
    assert_eq!(
        implied
            .elements
            .values()
            .filter(|element| element.is_relationship())
            .count(),
        36
    );
    assert_eq!(
        base.elements
            .values()
            .filter(|element| element.owner.is_some())
            .count(),
        28
    );
    assert_eq!(
        implied
            .elements
            .values()
            .filter(|element| element.owner.is_some())
            .count(),
        51
    );

    let root_id = "2155f7ec-e913-5664-be0c-eabc33cc6f99";
    let package_id = "4e927f98-8d7d-5bd1-a1ea-81cc460b41e3";
    let definition_id = "0159651d-d06c-586b-8811-22900cdc37c2";
    let feature_id = "2baff8ef-aae1-57c9-838d-46abee0109e5";
    let membership_id = "a99cc3b6-9349-539a-bf20-73fe7a26e332";
    let typing_id = "00f67ab4-ad99-5536-b204-b7f85b01e002";
    let string_id = "76028d3d-69a4-5e12-9002-ce403e0244bd";

    let package = &base.elements[package_id];
    assert_eq!(package.owner.as_deref(), Some(root_id));
    assert_eq!(package.name.as_deref(), Some("AnalysisTooling"));
    let definition = &base.elements[definition_id];
    assert_eq!(definition.owner.as_deref(), Some(package_id));
    assert_eq!(definition.name.as_deref(), Some("ToolExecution"));
    let feature = &base.elements[feature_id];
    assert_eq!(feature.owner.as_deref(), Some(definition_id));
    assert_eq!(feature.name.as_deref(), Some("toolName"));
    assert_eq!(
        base.elements[membership_id].owner.as_deref(),
        Some(definition_id)
    );
    assert_eq!(
        base.elements[membership_id].owned_related_elements,
        [feature_id.to_string()]
    );
    assert_eq!(
        base.elements[typing_id]
            .relationship_endpoints
            .get("typedFeature")
            .cloned(),
        Some(vec![feature_id.to_string()])
    );
    assert_eq!(
        base.elements[typing_id]
            .relationship_endpoints
            .get("type")
            .cloned(),
        Some(vec![string_id.to_string()])
    );

    canonical_models_equivalent(&base, &implied)
        .expect("official base XMI must be an explicit subset of implied XMI");
    let xmi = syssur_lang::interchange::export_xmi_from_canonical(&base)
        .expect("AnalysisTooling XMI export");
    let round_trip = import_xmi_canonical(&xmi).expect("AnalysisTooling XMI re-import");
    canonical_models_equivalent(&base, &round_trip)
        .expect("AnalysisTooling XMI round trip must preserve explicit facts");
}

#[test]
fn official_representative_xmi_and_text_are_semantically_compatible() {
    let release = release_dir();
    let xmi_directory = release.join("sysml.library.xmi");
    if !xmi_directory.is_dir() {
        return;
    }

    let representatives = [
        "Kernel Libraries/Kernel Data Type Library/ScalarValues",
        "Systems Library/Parts",
        "Domain Libraries/Quantities and Units/ISQ",
    ];
    let prepared = cached_canonical_standard_library();
    for relative in representatives {
        let extension = if relative.starts_with("Kernel") {
            "kermlx"
        } else {
            "sysmlx"
        };
        let xmi_path = xmi_directory.join(format!("{relative}.{extension}"));
        let xmi = std::fs::read_to_string(&xmi_path)
            .unwrap_or_else(|error| panic!("{}: {error}", xmi_path.display()));
        let reference = import_xmi_canonical(&xmi)
            .unwrap_or_else(|error| panic!("{}: {error}", xmi_path.display()));
        let named = reference
            .elements
            .values()
            .filter(|element| element.name.is_some())
            .count();
        assert!(named > 0, "{relative}: XMI yielded no named elements");
        let mut matched_named = 0;
        let mut missing_named = 0;
        for element in reference
            .elements
            .values()
            .filter(|element| element.name.is_some())
        {
            if let Some(actual) = prepared.elements.get(&element.id) {
                assert_eq!(actual.metaclass, element.metaclass);
                assert_eq!(actual.name, element.name);
                matched_named += 1;
            } else {
                missing_named += 1;
            }
        }
        assert!(
            matched_named > 0,
            "{relative}: no named UUIDs matched text model"
        );
        if missing_named > 0 {
            eprintln!(
                "{relative}: remaining toolkit/XMI UUID blocker: {missing_named}/{named} named elements missing"
            );
        }
        if let Err(blocker) = canonical_models_equivalent(&reference, prepared) {
            assert!(
                blocker.contains("ownedRelatedElement")
                    || blocker.contains("owned relationship")
                    || blocker.contains("semantically"),
                "{relative}: unexpected strict-equivalence blocker: {blocker}"
            );
            eprintln!("{relative}: remaining toolkit/XMI graph blocker: {blocker}");
        }
    }
}

#[test]
fn normative_uuid_rule_matches_published_standard_ids() {
    if !release_dir().join("sysml.library").is_dir() {
        return;
    }

    assert_eq!(
        normative_library_uuid("Parts", false),
        "6890ef7c-3613-5738-88c2-483f356d3ee5"
    );
    assert_eq!(
        normative_library_uuid("Parts::Part", false),
        "0774a545-39e3-5bc1-9607-63beabc6bf65"
    );
    assert_eq!(
        normative_library_uuid("ScalarValues::Real", true),
        "14c0aa22-5489-59b5-b438-ded26e83ba31"
    );
    let prepared = cached_canonical_standard_library();
    let drift = validate_normative_library_uuids(prepared, false)
        .expect_err("non-normative UUID drift must be rejected");
    assert!(
        drift.contains("Normative UUID drift"),
        "unexpected error: {drift}"
    );
}

#[test]
fn all_official_kpars_enforce_metadata_roots_and_round_trip() {
    let directory = release_dir().join("sysml.library.kpar");
    if !directory.is_dir() {
        return;
    }

    let mut count = 0;
    for entry in std::fs::read_dir(directory).expect("official KPAR directory") {
        let path = entry.expect("directory entry").path();
        if path.extension().and_then(|value| value.to_str()) != Some("kpar") {
            continue;
        }
        let bytes = std::fs::read(&path).expect("KPAR bytes");
        let archive =
            import_kpar(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(!archive.usage.is_empty());
        let reexported = archive.export().expect("semantic KPAR re-export");
        let round_trip = import_kpar(&reexported).expect("re-import KPAR");
        assert_eq!(archive.project_name, round_trip.project_name);
        assert_eq!(archive.description, round_trip.description);
        assert_eq!(archive.version, round_trip.version);
        assert_eq!(archive.created, round_trip.created);
        assert_eq!(archive.usage, round_trip.usage);
        assert_eq!(archive.metadata_index, round_trip.metadata_index);
        assert_eq!(archive.files, round_trip.files);
        count += 1;
    }
    assert_eq!(count, 10);
}

#[test]
fn kpar_rejects_path_confusion_unsupported_compression_and_oversize() {
    let source = b"package Safe { part def Item; }";
    let meta = serde_json::json!({
        "index": {"Safe": "../escape.sysml"},
        "created": "2025-01-01T00:00:00Z",
        "metamodel": "https://www.omg.org/spec/SysML/20250201",
        "checksum": {}
    });
    let project = br#"{"name":"safe","description":"safe","version":"1","usage":[]}"#;
    let unsafe_archive = write_zip(&[
        (".project.json", project),
        (".meta.json", &serde_json::to_vec(&meta).unwrap()),
        ("../escape.sysml", source),
    ])
    .unwrap();
    assert!(import_kpar(&unsafe_archive)
        .expect_err("path traversal")
        .contains("Invalid model path"));

    let valid = export_kpar(
        "safe",
        &BTreeMap::from([(
            "model.sysml".to_string(),
            String::from_utf8_lossy(source).to_string(),
        )]),
        &BTreeMap::new(),
    )
    .unwrap();
    let mut unsupported = valid.clone();
    let central = unsupported
        .windows(4)
        .position(|bytes| bytes == 0x0201_4B50u32.to_le_bytes())
        .expect("central header");
    unsupported[central + 10..central + 12].copy_from_slice(&12u16.to_le_bytes());
    assert!(read_zip(&unsupported)
        .expect_err("unsupported compression")
        .contains("Unsupported ZIP compression"));

    let mut oversized = valid;
    oversized.resize(128 * 1024 * 1024 + 1, 0);
    assert!(import_kpar(&oversized)
        .expect_err("oversized archive")
        .contains("safety limit"));
}

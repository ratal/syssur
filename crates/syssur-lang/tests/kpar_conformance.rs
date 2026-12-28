use std::collections::BTreeMap;
use std::path::PathBuf;
use syssur_lang::interchange::{export_kpar, import_kpar, read_zip, write_zip};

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

fn rewrite(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let refs: Vec<_> = entries
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_slice()))
        .collect();
    write_zip(&refs).expect("write test archive")
}

#[test]
fn export_accepts_only_one_conformant_model_kind() {
    let sysml = BTreeMap::from([(
        "model.sysml".to_string(),
        "package Model { part def Item; }".to_string(),
    )]);
    let exported = export_kpar("sysml-project", &sysml, &BTreeMap::new())
        .expect("export conformant SysML KPAR");
    let imported = import_kpar(&exported).expect("round-trip SysML KPAR");
    assert_eq!(imported.project_name, "sysml-project");
    assert_eq!(
        imported.metamodel.as_deref(),
        Some("https://www.omg.org/spec/SysML/20250201")
    );
    assert_eq!(imported.checksums.len(), 1);

    let entries = read_zip(&exported).expect("read exported ZIP");
    assert!(entries.iter().all(|(name, _)| {
        name == ".project.json" || name == ".meta.json" || name.ends_with(".sysml")
    }));

    let kerml = BTreeMap::from([(
        "types.kerml".to_string(),
        "standard library package Types { datatype Scalar; }".to_string(),
    )]);
    let kerml_export = export_kpar("kerml-project", &kerml, &BTreeMap::new())
        .expect("export homogeneous KerML KPAR");
    assert_eq!(
        import_kpar(&kerml_export)
            .expect("round-trip KerML KPAR")
            .metamodel
            .as_deref(),
        Some("https://www.omg.org/spec/KerML/20250201")
    );

    let mixed = BTreeMap::from([
        ("model.sysml".to_string(), "package Model {}".to_string()),
        ("types.kerml".to_string(), "package Types {}".to_string()),
    ]);
    assert!(export_kpar("mixed", &mixed, &BTreeMap::new())
        .expect_err("mixed extensions must fail")
        .contains("mix .sysml and .kerml"));
    assert!(export_kpar(
        "unsupported",
        &BTreeMap::from([("notes.txt".to_string(), "not a model".to_string())]),
        &BTreeMap::new(),
    )
    .is_err());
}

#[test]
fn import_rejects_incomplete_malformed_and_mixed_packages() {
    let exported = export_kpar(
        "valid",
        &BTreeMap::from([(
            "model.sysml".to_string(),
            "package Valid { part def Item; }".to_string(),
        )]),
        &BTreeMap::new(),
    )
    .expect("valid source archive");
    let entries = read_zip(&exported).expect("read source archive");

    for required in [".project.json", ".meta.json", "model.sysml"] {
        let incomplete: Vec<_> = entries
            .iter()
            .filter(|(name, _)| name != required)
            .cloned()
            .collect();
        assert!(
            import_kpar(&rewrite(&incomplete)).is_err(),
            "missing {required} must fail"
        );
    }

    let mut missing_checksum = entries.clone();
    let meta = missing_checksum
        .iter_mut()
        .find(|(name, _)| name == ".meta.json")
        .expect("meta");
    let mut value: serde_json::Value = serde_json::from_slice(&meta.1).expect("parse meta");
    value
        .as_object_mut()
        .expect("meta object")
        .remove("checksum");
    meta.1 = serde_json::to_vec(&value).expect("serialize meta");
    assert!(import_kpar(&rewrite(&missing_checksum)).is_err());

    let mut missing_schema = entries.clone();
    let meta = missing_schema
        .iter_mut()
        .find(|(name, _)| name == ".meta.json")
        .expect("meta");
    let mut value: serde_json::Value = serde_json::from_slice(&meta.1).expect("parse meta");
    value
        .as_object_mut()
        .expect("meta object")
        .remove("metamodel");
    meta.1 = serde_json::to_vec(&value).expect("serialize meta");
    assert!(import_kpar(&rewrite(&missing_schema)).is_err());

    let mut unsupported_schema = entries.clone();
    let meta = unsupported_schema
        .iter_mut()
        .find(|(name, _)| name == ".meta.json")
        .expect("meta");
    let mut value: serde_json::Value = serde_json::from_slice(&meta.1).expect("parse meta");
    value["metamodel"] = "https://example.invalid/metamodel".into();
    meta.1 = serde_json::to_vec(&value).expect("serialize meta");
    assert!(import_kpar(&rewrite(&unsupported_schema)).is_err());

    let mut malformed = entries.clone();
    malformed
        .iter_mut()
        .find(|(name, _)| name == ".project.json")
        .expect("project")
        .1 = b"{not-json".to_vec();
    assert!(import_kpar(&rewrite(&malformed)).is_err());

    let mut mixed = entries.clone();
    mixed.push(("types.kerml".to_string(), b"package Types {}".to_vec()));
    assert!(import_kpar(&rewrite(&mixed)).is_err());

    let mut tampered = entries;
    tampered
        .iter_mut()
        .find(|(name, _)| name == "model.sysml")
        .expect("model")
        .1 = b"package Tampered {}".to_vec();
    assert!(import_kpar(&rewrite(&tampered))
        .expect_err("tampered model must fail")
        .contains("checksum mismatch"));
}

#[test]
fn imports_official_omg_sysml_and_kerml_archives() {
    let directory = release_dir().join("sysml.library.kpar");
    if !directory.is_dir() {
        return;
    }

    let mut count = 0;
    for entry in std::fs::read_dir(directory).expect("read official archive directory") {
        let path = entry.expect("directory entry").path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("kpar") {
            let archive = std::fs::read(&path).expect("read official archive");
            let imported =
                import_kpar(&archive).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert!(imported.metamodel.is_some());
            assert!(!imported.checksums.is_empty());
            count += 1;
        }
    }
    assert!(count >= 10, "expected >= 10 official KPARs, got {count}");
}

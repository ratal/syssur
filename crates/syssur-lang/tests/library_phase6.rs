#![cfg(not(target_arch = "wasm32"))]

use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syssur_lang::interchange::{
    canonical_models_equivalent, canonical_standard_library, import_kpar, import_xmi_canonical,
    normative_library_uuid,
};
use syssur_lang::{
    canonical_library_from_sources, canonical_official_standard_library,
    official_standard_library_diagnostics, prepared_stdlib_cache_key, stdlib_catalog,
    stdlib_source, LibraryCategory,
};
use syssur_model::CanonicalModel;

use std::sync::OnceLock;

fn cached_canonical_standard_library() -> &'static CanonicalModel {
    static PREPARED: OnceLock<CanonicalModel> = OnceLock::new();
    PREPARED.get_or_init(|| canonical_standard_library().expect("prepared canonical library"))
}

fn cached_canonical_official_standard_library() -> &'static CanonicalModel {
    static OFFICIAL: OnceLock<CanonicalModel> = OnceLock::new();
    OFFICIAL
        .get_or_init(|| canonical_official_standard_library().expect("official canonical library"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn release_dir() -> PathBuf {
    std::env::var_os("SYSSUR_OMG_RELEASE_DIR")
        .map(PathBuf::from)
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                repo_root().join(path)
            }
        })
        .unwrap_or_else(|| repo_root().join("SysML-v2-Release"))
}

fn files_with_extensions(root: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    fn walk(path: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(path)
            .expect("read corpus directory")
            .map(|entry| entry.expect("directory entry").path())
            .collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                walk(&entry, extensions, out);
            } else if entry
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| extensions.contains(&value))
            {
                out.push(entry);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, extensions, &mut out);
    out
}

fn official_text_files() -> Vec<PathBuf> {
    files_with_extensions(&release_dir().join("sysml.library"), &["sysml", "kerml"])
}

fn official_xmi_files(root: &str) -> Vec<PathBuf> {
    files_with_extensions(&release_dir().join(root), &["sysmlx", "kermlx"])
}

fn model_by_qualified_name(
    model: &CanonicalModel,
) -> BTreeMap<&str, Vec<&syssur_model::CanonicalElement>> {
    let mut names: BTreeMap<&str, Vec<&syssur_model::CanonicalElement>> = BTreeMap::new();
    for element in model.elements.values() {
        if let Some(name) = element.qualified_name.as_deref() {
            names.entry(name).or_default().push(element);
        }
    }
    names
}

#[derive(Serialize)]
struct XmiArtifact {
    path: String,
    elements: usize,
    uuid_blocker_digest: String,
    missing_uuid_ids: Vec<String>,
    canonical_blocker: Option<String>,
}

#[derive(Debug, Default, Serialize)]
struct KparBlocker {
    archive: String,
    import: Option<String>,
    source_mismatches: Vec<String>,
}

#[derive(Default, Serialize)]
struct Phase6Report {
    release_revision: Option<String>,
    cache_key: String,
    official_text_files: usize,
    official_base_xmi_files: usize,
    official_implied_xmi_files: usize,
    official_kpar_files: usize,
    official_canonical_elements: usize,
    prepared_canonical_elements: usize,
    diagnostics: Vec<String>,
    official_prepared_canonical_blocker: Option<String>,
    base_xmi: Vec<XmiArtifact>,
    implied_xmi: Vec<XmiArtifact>,
    kpar_blockers: Vec<KparBlocker>,
}

fn write_report(report: &Phase6Report) {
    let directory = repo_root().join("target/omg-conformance");
    std::fs::create_dir_all(&directory).expect("create OMG report directory");
    std::fs::write(
        directory.join("library_phase6.json"),
        serde_json::to_string_pretty(report).expect("serialize Phase 6 report") + "\n",
    )
    .expect("write Phase 6 report");
}

fn git_revision(path: &Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn toolkit_revision() -> Option<String> {
    std::fs::read_to_string(repo_root().join("Cargo.lock"))
        .ok()?
        .lines()
        .find_map(|line| {
            let source =
                line.strip_prefix("source = \"git+https://github.com/Open-MBEE/sysml-toolkit.git")?;
            let (_, revision) = source.strip_suffix('"')?.split_once('#')?;
            Some(revision.to_string())
        })
}

fn assert_exact_xmi_blockers(name: &str, actual: &[XmiArtifact], expected: &Value) {
    let actual: Vec<Value> = actual
        .iter()
        .map(|artifact| {
            serde_json::json!({
                "path": artifact.path,
                "elements": artifact.elements,
                "missing_uuid_count": artifact.missing_uuid_ids.len(),
                "uuid_blocker_digest": artifact.uuid_blocker_digest,
                "canonical_blocker": artifact.canonical_blocker,
            })
        })
        .collect();
    assert_eq!(
        &actual,
        expected.as_array().expect("XMI blocker array"),
        "pinned {name} XMI blockers changed"
    );
}

#[test]
fn official_library_sources_metadata_and_diagnostics_are_exact() {
    let release = release_dir();
    if !release.join("sysml.library").is_dir() {
        return;
    }

    let text = official_text_files();
    assert_eq!(text.len(), 94);
    let catalog: Vec<_> = stdlib_catalog()
        .iter()
        .filter(|entry| entry.category != LibraryCategory::SyssurDomain)
        .collect();
    assert_eq!(catalog.len(), 94);

    for path in &text {
        let relative = path
            .strip_prefix(release.join("sysml.library"))
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(
            std::fs::read_to_string(path).unwrap().as_str(),
            stdlib_source(&relative).unwrap_or_else(|| panic!("missing bundled {relative}")),
            "bundled source drifted from {relative}"
        );
    }

    let diagnostics: Vec<_> = official_standard_library_diagnostics()
        .into_iter()
        .map(|diagnostic| {
            format!(
                "{}:{}:{}: {}",
                diagnostic
                    .source_span
                    .as_ref()
                    .map(|span| span.file.as_str())
                    .unwrap_or("<library>"),
                diagnostic.rule_id.as_deref().unwrap_or("-"),
                diagnostic.severity,
                diagnostic.message
            )
        })
        .collect();
    assert!(
        diagnostics.is_empty(),
        "official standard-library diagnostics are not zero: {diagnostics:#?}"
    );

    let expected_domains = BTreeMap::from([
        ("Domain Libraries/Analysis/", 4),
        ("Domain Libraries/Cause and Effect/", 2),
        ("Domain Libraries/Geometry/", 2),
        ("Domain Libraries/Metadata/", 4),
        ("Domain Libraries/Quantities and Units/", 23),
        ("Domain Libraries/Requirement Derivation/", 2),
    ]);
    for (prefix, expected) in expected_domains {
        assert_eq!(
            catalog
                .iter()
                .filter(|entry| entry.rel_path.starts_with(prefix))
                .count(),
            expected,
            "Clause 9 domain coverage changed for {prefix}"
        );
    }
}

#[test]
fn official_uuid_roots_and_ambient_blocker_are_exact() {
    if !release_dir().join("sysml.library").is_dir() {
        return;
    }

    let official = cached_canonical_official_standard_library();
    let prepared = cached_canonical_standard_library();
    let blockers: Value = serde_json::from_slice(
        &std::fs::read(repo_root().join("tools/omg-conformance/library_phase6_blockers.json"))
            .expect("read pinned Phase 6 blocker registry"),
    )
    .expect("parse pinned Phase 6 blocker registry");
    assert_eq!(
        canonical_models_equivalent(official, prepared)
            .err()
            .as_deref(),
        blockers["official_prepared_canonical_blocker"].as_str(),
        "pinned prepared-library canonical blocker changed"
    );

    let official_names = model_by_qualified_name(official);
    let prepared_names = model_by_qualified_name(prepared);
    for (name, elements) in &official_names {
        let actual = prepared_names
            .get(name)
            .unwrap_or_else(|| panic!("prepared library lost official root `{name}`"));
        assert_eq!(
            actual.len(),
            elements.len(),
            "ambient or domain addition shadowed official name `{name}`"
        );
        for element in elements {
            assert!(
                actual.iter().any(|candidate| candidate.id == element.id),
                "ambient or domain addition changed official identity `{name}`"
            );
        }
    }

    let catalog = stdlib_catalog();
    let roots: BTreeMap<&str, bool> = catalog
        .iter()
        .filter(|entry| entry.category != LibraryCategory::SyssurDomain)
        .map(|entry| (entry.package_name.as_str(), entry.category.is_kerml()))
        .collect();
    assert_eq!(roots.len(), 94);
    for (root, is_kerml) in roots {
        let expected_id = normative_library_uuid(root, is_kerml);
        let actual = official
            .elements
            .get(&expected_id)
            .unwrap_or_else(|| panic!("official root `{root}` lost normative UUID {expected_id}"));
        assert_eq!(actual.qualified_name.as_deref(), Some(root));
    }

    assert_eq!(prepared_stdlib_cache_key().len(), 16);
    assert!(prepared_stdlib_cache_key()
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit()));
}

fn inspect_xmi(path: &Path, root: &Path, prepared: &CanonicalModel) -> XmiArtifact {
    let relative = path
        .strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let raw = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let canonical =
        import_xmi_canonical(&raw).unwrap_or_else(|error| panic!("{relative}: {error}"));
    let missing_uuid_ids: Vec<String> = canonical
        .elements
        .values()
        .filter_map(|element| {
            (!prepared.elements.contains_key(&element.id)).then_some(element.id.clone())
        })
        .collect();
    let canonical_blocker = canonical_models_equivalent(&canonical, prepared).err();
    XmiArtifact {
        path: relative,
        elements: canonical.elements.len(),
        uuid_blocker_digest: digest_strings(&missing_uuid_ids),
        missing_uuid_ids,
        canonical_blocker,
    }
}

fn digest_strings(values: &[String]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in values {
        for byte in value.as_bytes().iter().copied().chain(std::iter::once(0)) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

#[test]
fn all_text_xmi_and_kpar_pathways_have_an_exact_blocker_report() {
    let release = release_dir();
    if !release.join("sysml.library").is_dir() {
        return;
    }

    let text_by_project: BTreeMap<String, BTreeMap<String, String>> = stdlib_catalog()
        .iter()
        .filter(|entry| entry.category != LibraryCategory::SyssurDomain)
        .fold(BTreeMap::new(), |mut projects, entry| {
            let project_dir = Path::new(&entry.rel_path)
                .parent()
                .unwrap()
                .to_string_lossy()
                .to_string();
            projects.entry(project_dir).or_default().insert(
                Path::new(&entry.rel_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string(),
                stdlib_source(&entry.rel_path).unwrap().to_string(),
            );
            projects
        });
    let mut official_projects = BTreeMap::new();
    for project_path in files_with_extensions(&release.join("sysml.library"), &["json"]) {
        if project_path.file_name().and_then(|name| name.to_str()) != Some(".project.json") {
            continue;
        }
        let project: Value =
            serde_json::from_slice(&std::fs::read(&project_path).unwrap()).unwrap();
        official_projects.insert(
            project["name"].as_str().unwrap().to_string(),
            project_path
                .parent()
                .unwrap()
                .strip_prefix(release.join("sysml.library"))
                .unwrap()
                .to_string_lossy()
                .to_string(),
        );
    }

    let kpar_dir = release.join("sysml.library.kpar");
    let kpar_paths: Vec<_> = std::fs::read_dir(&kpar_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("kpar"))
        .collect();
    assert_eq!(kpar_paths.len(), 10);
    let mut kpar_blockers = Vec::new();
    let mut seen_kpar_sources = BTreeSet::new();
    let mut all_kpar_sources = BTreeMap::new();
    for path in kpar_paths {
        let archive_name = path.file_name().unwrap().to_string_lossy().to_string();
        let bytes = std::fs::read(&path).unwrap();
        match import_kpar(&bytes) {
            Err(error) => kpar_blockers.push(KparBlocker {
                archive: archive_name,
                import: Some(error),
                ..KparBlocker::default()
            }),
            Ok(archive) => {
                let relative_project = official_projects
                    .get(&archive.project_name)
                    .unwrap_or_else(|| panic!("{}: unknown KPAR project", archive.project_name));
                let expected_sources = &text_by_project[relative_project];
                let mut source_mismatches = Vec::new();
                for (name, source) in &archive.files {
                    let full_name = Path::new(relative_project)
                        .join(name)
                        .to_string_lossy()
                        .replace('\\', "/");
                    seen_kpar_sources.insert(full_name.clone());
                    all_kpar_sources.insert(full_name, source.clone());
                    if expected_sources.get(name) != Some(source) {
                        source_mismatches.push(name.clone());
                    }
                }
                if !source_mismatches.is_empty() {
                    kpar_blockers.push(KparBlocker {
                        archive: archive_name,
                        source_mismatches,
                        ..KparBlocker::default()
                    });
                }
            }
        }
    }
    let expected_kpar_sources: BTreeSet<String> = text_by_project
        .iter()
        .flat_map(|(project, files)| {
            files.keys().map(|name| {
                Path::new(project)
                    .join(name)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
        })
        .collect();
    assert_eq!(seen_kpar_sources, expected_kpar_sources);
    let official = cached_canonical_official_standard_library();
    {
        let from_kpars =
            canonical_library_from_sources(&all_kpar_sources).expect("canonicalize official KPARs");
        canonical_models_equivalent(official, &from_kpars)
            .expect("official KPAR union is not canonically equivalent to official text");
    }

    let prepared = cached_canonical_standard_library();
    let base_root = release.join("sysml.library.xmi");
    let implied_root = release.join("sysml.library.xmi.implied");
    let base_paths = official_xmi_files("sysml.library.xmi");
    let implied_paths = official_xmi_files("sysml.library.xmi.implied");
    assert_eq!(base_paths.len(), 94);
    assert_eq!(implied_paths.len(), 94);
    let base_xmi: Vec<_> = base_paths
        .iter()
        .map(|path| inspect_xmi(path, &base_root, prepared))
        .collect();
    let implied_xmi: Vec<_> = implied_paths
        .iter()
        .map(|path| inspect_xmi(path, &implied_root, prepared))
        .collect();

    let report = Phase6Report {
        release_revision: git_revision(&release),
        cache_key: prepared_stdlib_cache_key(),
        official_text_files: official_text_files().len(),
        official_base_xmi_files: base_xmi.len(),
        official_implied_xmi_files: implied_xmi.len(),
        official_kpar_files: kpar_paths_len(&release),
        official_canonical_elements: official.elements.len(),
        prepared_canonical_elements: prepared.elements.len(),
        diagnostics: official_standard_library_diagnostics()
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect(),
        official_prepared_canonical_blocker: canonical_models_equivalent(official, prepared).err(),
        base_xmi,
        implied_xmi,
        kpar_blockers,
    };
    write_report(&report);

    assert!(report.diagnostics.is_empty());
    assert!(
        report.kpar_blockers.is_empty(),
        "official KPAR source identity changed: {:#?}",
        report.kpar_blockers
    );
    assert!(
        report
            .kpar_blockers
            .iter()
            .all(|blocker| blocker.import.is_none() && blocker.source_mismatches.is_empty()),
        "official KPAR import or source identity failed: {:#?}",
        report
            .kpar_blockers
            .iter()
            .filter(|blocker| blocker.import.is_some() || !blocker.source_mismatches.is_empty())
            .collect::<Vec<_>>()
    );
    let blockers: Value = serde_json::from_slice(
        &std::fs::read(repo_root().join("tools/omg-conformance/library_phase6_blockers.json"))
            .expect("read pinned Phase 6 blocker registry"),
    )
    .expect("parse pinned Phase 6 blocker registry");
    assert_eq!(
        report.release_revision,
        blockers["release_revision"].as_str().map(str::to_string),
        "Phase 6 blocker registry is for another specification release"
    );
    assert_eq!(
        toolkit_revision(),
        blockers["toolkit_revision"].as_str().map(str::to_string),
        "Phase 6 blocker registry is for another toolkit revision"
    );
    assert_eq!(
        report.official_prepared_canonical_blocker.as_deref(),
        blockers["official_prepared_canonical_blocker"].as_str(),
        "pinned prepared-library canonical blocker changed"
    );
    assert_exact_xmi_blockers("base", &report.base_xmi, &blockers["base_xmi"]);
    assert_exact_xmi_blockers("implied", &report.implied_xmi, &blockers["implied_xmi"]);
}

fn kpar_paths_len(release: &Path) -> usize {
    std::fs::read_dir(release.join("sysml.library.kpar"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().and_then(|value| value.to_str()) == Some("kpar"))
        .count()
}

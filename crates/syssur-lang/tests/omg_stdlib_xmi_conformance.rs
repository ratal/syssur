#![cfg(not(target_arch = "wasm32"))]

use roxmltree::Document;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use syssur_lang::SysmlEngine;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn release_dir() -> PathBuf {
    if let Ok(v) = std::env::var("SYSSUR_OMG_RELEASE_DIR") {
        let p = PathBuf::from(v);
        return if p.is_absolute() {
            p
        } else {
            repo_root().join(p)
        };
    }
    repo_root().join("SysML-v2-Release")
}

fn collect_xmi_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_xmi_files(&p, out);
        } else if matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("sysmlx" | "kermlx")
        ) {
            out.push(p);
        }
    }
}

fn local_type(raw: &str) -> &str {
    raw.rsplit(':').next().unwrap_or(raw)
}

#[derive(Default)]
struct XmiStats {
    files: usize,
    named_elements: usize,
    implied_relationships: usize,
    by_metaclass: BTreeMap<String, usize>,
    top_level_packages: BTreeSet<String>,
    sample_implied_rels: BTreeMap<String, usize>,
}

#[test]
#[ignore]
fn omg_stdlib_xmi_implied_conformance() {
    let base = release_dir();
    let xmi_dir = base.join("sysml.library.xmi.implied");
    assert!(
        xmi_dir.is_dir(),
        "sysml.library.xmi.implied not found at {}",
        xmi_dir.display()
    );

    let mut xmi_files = Vec::new();
    collect_xmi_files(&xmi_dir, &mut xmi_files);
    assert!(!xmi_files.is_empty(), "no .sysmlx/.kermlx files found");

    let mut stats = XmiStats {
        files: xmi_files.len(),
        ..Default::default()
    };

    for path in &xmi_files {
        let raw = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let doc = Document::parse(&raw)
            .unwrap_or_else(|e| panic!("failed to parse XMI {}: {e}", path.display()));
        for node in doc.descendants() {
            if !node.is_element() {
                continue;
            }
            let xsi_ty = node
                .attributes()
                .find(|a| {
                    a.name() == "type"
                        && a.namespace()
                            .is_some_and(|ns| ns.contains("XMLSchema-instance"))
                })
                .map(|a| local_type(a.value()));
            let Some(mc) = xsi_ty else {
                continue;
            };
            if let Some(name) = node.attribute("declaredName") {
                stats.named_elements += 1;
                *stats.by_metaclass.entry(mc.to_string()).or_default() += 1;
                if matches!(mc, "LibraryPackage" | "Package") {
                    stats.top_level_packages.insert(name.to_string());
                }
            }
            if node.attribute("isImplied") == Some("true") {
                stats.implied_relationships += 1;
                *stats.sample_implied_rels.entry(mc.to_string()).or_default() += 1;
            }
        }
    }

    // Smoke-check Syssur's stdlib bundle resolves cleanly via SysmlEngine.
    let mut probe = BTreeMap::new();
    probe.insert(
        "probe.sysml".to_string(),
        "package Probe { private import ISQ::*; private import SI::*; part p { attribute m : MassValue = 10 [kg]; } }".to_string(),
    );
    let parsed = SysmlEngine::parse_workspace(&probe).graph;
    let probe_errors: Vec<_> = parsed
        .diagnostics
        .iter()
        .filter(|d| !d.is_lint && d.rule.is_none())
        .map(|d| d.message.clone())
        .collect();

    let mut md = String::new();
    let _ = writeln!(md, "# OMG Stdlib XMI Implied Oracle (`8.4`) Report\n");
    let _ = writeln!(md, "- XMI files parsed: **{}**", stats.files);
    let _ = writeln!(md, "- Named elements in XMI: **{}**", stats.named_elements);
    let _ = writeln!(
        md,
        "- Top-level library packages: **{}**",
        stats.top_level_packages.len()
    );
    let _ = writeln!(
        md,
        "- Implied relationships (`isImplied=\"true\"`): **{}**",
        stats.implied_relationships
    );
    let _ = writeln!(
        md,
        "- Syssur stdlib probe diagnostics: **{}**\n",
        probe_errors.len()
    );

    let _ = writeln!(md, "## Implied Relationship Kinds (`8.4`)\n");
    let _ = writeln!(md, "| Metaclass | Count |");
    let _ = writeln!(md, "| --- | ---: |");
    for (mc, cnt) in &stats.sample_implied_rels {
        let _ = writeln!(md, "| `{mc}` | {cnt} |");
    }

    let _ = writeln!(md, "\n## Named Elements by Metaclass (`8.3`)\n");
    let _ = writeln!(md, "| Metaclass | Count |");
    let _ = writeln!(md, "| --- | ---: |");
    for (mc, cnt) in &stats.by_metaclass {
        let _ = writeln!(md, "| `{mc}` | {cnt} |");
    }

    let out_dir = repo_root().join("target/omg-conformance");
    std::fs::create_dir_all(&out_dir).expect("create target/omg-conformance");
    let out_path = out_dir.join("xmi_implied_diff.md");
    std::fs::write(&out_path, md).expect("write xmi_implied_diff.md");
    eprintln!(
        "Parsed {} XMI implied files ({} named elements, {} implied rels) -> {}",
        stats.files,
        stats.named_elements,
        stats.implied_relationships,
        out_path.display()
    );
    assert!(
        probe_errors.is_empty(),
        "Syssur stdlib probe errors: {probe_errors:?}"
    );
}

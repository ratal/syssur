use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use sysmlv2_syntax::parser::parse_kerml_source;
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

fn collect_kerml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_kerml_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("kerml") {
            out.push(p);
        }
    }
}

#[test]
#[ignore]
fn omg_kerml_examples_conformance() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../SysML-v2-Release/kerml/src/examples");
    assert!(
        root.is_dir(),
        "Missing KerML examples directory at {}",
        root.display()
    );

    let mut files = Vec::new();
    collect_kerml_files(&root, &mut files);
    assert!(
        files.len() >= 58,
        "Expected >= 58 official .kerml example files, found {}",
        files.len()
    );

    let mut clean_parse = 0usize;
    let mut extracted_nonempty = 0usize;
    let mut upstream_parse_issues = Vec::new();
    let mut syssur_extraction_gaps = Vec::new();
    let mut rows = Vec::new();

    for path in &files {
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        let content = std::fs::read_to_string(path).expect("read kerml file");
        let raw_parse = parse_kerml_source(&content);
        let parse_diags = raw_parse.diagnostics.len();
        if parse_diags == 0 {
            clean_parse += 1;
        } else {
            let first = raw_parse.diagnostics[0].message.clone();
            upstream_parse_issues.push((rel.clone(), parse_diags, first));
        }

        let mut ws = BTreeMap::new();
        ws.insert(rel.clone(), content);
        let parsed = SysmlEngine::parse_workspace(&ws);
        let g = &parsed.graph;
        let model_errors = g
            .diagnostics
            .iter()
            .filter(|d| !d.is_lint && d.severity == DiagnosticSeverity::Error)
            .count();
        let extracted = g.packages.len()
            + g.generic_elements.len()
            + g.part_defs.len()
            + g.connections.len()
            + g.actions.len()
            + g.states.len();
        if extracted > 0 {
            extracted_nonempty += 1;
        } else if parse_diags == 0 {
            syssur_extraction_gaps.push(rel.clone());
        }
        rows.push((
            rel,
            parse_diags,
            model_errors,
            g.packages.len(),
            g.generic_elements.len(),
            g.connections.len(),
        ));
    }

    let report_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/omg-conformance");
    std::fs::create_dir_all(&report_dir).expect("create target/omg-conformance");
    let mut md = String::new();
    let _ = writeln!(md, "# OMG KerML 1.1 Beta 2 Examples Conformance Report\n");
    let _ = writeln!(md, "- Total `.kerml` files: **{}**", files.len());
    let _ = writeln!(
        md,
        "- Clean syntax parses (`parse_kerml_source`): **{clean_parse}/{}**",
        files.len()
    );
    let _ = writeln!(
        md,
        "- Non-empty `DefinitionGraph` extraction: **{extracted_nonempty}/{}**",
        files.len()
    );
    let _ = writeln!(
        md,
        "- Syssur extraction gaps (clean parse, 0 extracted elements): **{}**",
        syssur_extraction_gaps.len()
    );
    let _ = writeln!(
        md,
        "- Upstream parser diagnostic files: **{}**\n",
        upstream_parse_issues.len()
    );
    if !upstream_parse_issues.is_empty() {
        let _ = writeln!(md, "## Upstream `sysmlv2-syntax` Parse Issues\n");
        for (rel, cnt, msg) in &upstream_parse_issues {
            let _ = writeln!(md, "- `{rel}` ({cnt} diag): {msg}");
        }
        md.push('\n');
    }
    let _ = writeln!(md, "## Per-File Results\n");
    let _ = writeln!(
        md,
        "| File | Parse Diags | Model Errors | Packages | Generic Elements | Connections |"
    );
    let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: | ---: |");
    for (rel, pd, me, pkgs, gen, conns) in &rows {
        let _ = writeln!(md, "| `{rel}` | {pd} | {me} | {pkgs} | {gen} | {conns} |");
    }
    let report_path = report_dir.join("kerml_report.md");
    std::fs::write(&report_path, md).expect("write kerml_report.md");

    println!(
        "KerML 1.1 corpus: {} files | clean parse: {clean_parse} | extracted: {extracted_nonempty} | syssur gaps: {} | upstream parse issues: {}",
        files.len(),
        syssur_extraction_gaps.len(),
        upstream_parse_issues.len()
    );
    assert!(
        syssur_extraction_gaps.is_empty(),
        "Syssur extraction gaps on clean KerML files: {syssur_extraction_gaps:?}"
    );
}

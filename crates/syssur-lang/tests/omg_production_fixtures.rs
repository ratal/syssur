use std::collections::BTreeMap;
use sysmlv2_syntax::parser::{parse_kerml_source, parse_source};
use syssur_lang::SysmlEngine;
use syssur_model::ElementId;

#[test]
fn generated_sysml_production_fixture_parses_and_extracts() {
    let fixture = include_str!("fixtures/production_coverage/coverage.sysml");
    assert!(fixture.contains("package ProductionCoverage"));
    assert!(fixture.contains("part def DefinitionOwner"));
    assert!(fixture.contains("connection link connect instanceA to instanceB"));
    let mut files = BTreeMap::new();
    files.insert("coverage.sysml".to_string(), fixture.to_string());

    let syntax = parse_source(files["coverage.sysml"].as_str());
    assert!(
        syntax.diagnostics.is_empty(),
        "unexpected SysML diagnostics: {:?}",
        syntax.diagnostics
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(parsed
        .graph
        .packages
        .contains_key(&ElementId::new("ProductionCoverage")));
    assert!(parsed
        .graph
        .part_defs
        .contains_key(&ElementId::new("ProductionCoverage::DefinitionOwner")));
    assert!(parsed
        .graph
        .connections
        .iter()
        .any(|connection| connection.name.as_deref() == Some("link")));
}

#[test]
fn generated_kerml_production_fixture_parses() {
    let fixture = include_str!("fixtures/production_coverage/coverage.kerml");
    assert!(fixture.contains("package ProductionCoverage"));
    assert!(fixture.contains("class Base;"));
    assert!(fixture.contains("feature base : Base;"));
    let parsed = parse_kerml_source(fixture);

    assert!(
        parsed.diagnostics.is_empty(),
        "unexpected KerML diagnostics: {:?}",
        parsed.diagnostics
    );
}

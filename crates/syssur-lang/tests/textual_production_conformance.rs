use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use sysmlv2_syntax::ast::Dialect;
use sysmlv2_syntax::parser::{parse_kerml_source, parse_source};
use syssur_lang::SysmlEngine;

fn release_dir() -> PathBuf {
    std::env::var_os("SYSSUR_OMG_RELEASE_DIR")
        .map(PathBuf::from)
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(path)
            }
        })
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../SysML-v2-Release"))
}

#[derive(Debug, Deserialize)]
struct CaseInventory {
    cases: Vec<TextualCase>,
    unsupported: Vec<UnsupportedCase>,
}

#[derive(Clone, Debug, Deserialize)]
struct TextualCase {
    id: String,
    grammar: String,
    production: String,
    alternative: usize,
    expression: String,
    source: String,
}

#[derive(Debug, Deserialize)]
struct UnsupportedCase {
    grammar: String,
    production: String,
    alternative: usize,
    expression: String,
}

#[derive(Debug, Deserialize)]
struct BlockerInventory {
    blockers: Vec<TextualBlocker>,
}

#[derive(Debug, Deserialize)]
struct TextualBlocker {
    id: String,
}

#[derive(Debug, Serialize)]
struct ObservedBlocker {
    id: String,
    grammar: String,
    production: String,
    alternative: usize,
    expression: String,
    diagnostic: String,
    source: String,
}

fn normalized(debug: &str) -> String {
    debug
        .lines()
        .filter(|line| !line.trim_start().starts_with("span:"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse(case: &TextualCase) -> sysmlv2_syntax::parser::Parse {
    if case.grammar == "kerml-textual" {
        parse_kerml_source(&case.source)
    } else {
        parse_source(&case.source)
    }
}

#[test]
fn generated_textual_alternatives_parse_and_round_trip() {
    let inventory: CaseInventory = serde_json::from_str(include_str!(
        "../../../tools/omg-conformance/textual_production_cases.json"
    ))
    .expect("valid generated textual cases");
    let blockers: BlockerInventory = serde_json::from_str(include_str!(
        "../../../tools/omg-conformance/textual_production_blockers.json"
    ))
    .expect("valid textual blocker inventory");
    let blocker_ids: BTreeSet<_> = blockers
        .blockers
        .iter()
        .map(|blocker| blocker.id.as_str())
        .collect();
    let mut failures = Vec::new();
    let mut observed = Vec::new();
    let mut encountered = BTreeSet::new();

    for case in &inventory.cases {
        let original = parse(case);
        if !original.diagnostics.is_empty() {
            encountered.insert(case.id.as_str());
            observed.push(ObservedBlocker {
                id: case.id.clone(),
                grammar: case.grammar.clone(),
                production: case.production.clone(),
                alternative: case.alternative,
                expression: case.expression.clone(),
                diagnostic: original
                    .diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.message.clone())
                    .collect::<Vec<_>>()
                    .join(" | "),
                source: case.source.clone(),
            });
            if blocker_ids.contains(case.id.as_str()) {
                continue;
            }
            failures.push(format!(
                "{} {}#{} ({}): parse: {:?}\nsource:\n{}",
                case.id,
                case.production,
                case.alternative,
                case.expression,
                original.diagnostics,
                case.source
            ));
            continue;
        }
        let dialect = if case.grammar == "kerml-textual" {
            Dialect::Kerml
        } else {
            Dialect::Sysml
        };
        let formatted = match SysmlEngine::format_textual_source(&case.source, dialect) {
            Ok(formatted) => formatted,
            Err(diagnostics) => {
                encountered.insert(case.id.as_str());
                if blocker_ids.contains(case.id.as_str()) {
                    continue;
                }
                failures.push(format!(
                    "{} {}#{}: format: {:?}",
                    case.id, case.production, case.alternative, diagnostics
                ));
                continue;
            }
        };
        let mut roundtrip = case.clone();
        roundtrip.source = formatted.clone();
        let reparsed = parse(&roundtrip);
        if !reparsed.diagnostics.is_empty() {
            encountered.insert(case.id.as_str());
            observed.push(ObservedBlocker {
                id: case.id.clone(),
                grammar: case.grammar.clone(),
                production: case.production.clone(),
                alternative: case.alternative,
                expression: case.expression.clone(),
                diagnostic: reparsed
                    .diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.message.clone())
                    .collect::<Vec<_>>()
                    .join(" | "),
                source: formatted,
            });
            if blocker_ids.contains(case.id.as_str()) {
                continue;
            }
            failures.push(format!(
                "{} {}#{}: formatted parse: {:?}",
                case.id, case.production, case.alternative, reparsed.diagnostics
            ));
        } else if normalized(&format!("{:#?}", original.unit))
            != normalized(&format!("{:#?}", reparsed.unit))
        {
            encountered.insert(case.id.as_str());
            observed.push(ObservedBlocker {
                id: case.id.clone(),
                grammar: case.grammar.clone(),
                production: case.production.clone(),
                alternative: case.alternative,
                expression: case.expression.clone(),
                diagnostic: "formatter changed the AST modulo source spans".into(),
                source: case.source.clone(),
            });
            if blocker_ids.contains(case.id.as_str()) {
                continue;
            }
            failures.push(format!(
                "{} {}#{}: formatter changed AST",
                case.id, case.production, case.alternative
            ));
        } else if blocker_ids.contains(case.id.as_str()) {
            failures.push(format!(
                "{} {}#{} unexpectedly passes; remove its blocker",
                case.id, case.production, case.alternative
            ));
        }
    }

    if std::env::var_os("SYSSUR_RECORD_TEXTUAL_BLOCKERS").is_some() {
        std::fs::create_dir_all("target/omg-conformance").expect("create report directory");
        std::fs::write(
            "target/omg-conformance/textual_observed_blockers.json",
            serde_json::to_string_pretty(&observed).expect("serialize blockers"),
        )
        .expect("write blockers");
        return;
    }

    let missing = blocker_ids
        .difference(&encountered)
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    assert!(
        missing.is_empty(),
        "unobserved textual blockers: {missing:?}"
    );

    assert!(
        failures.is_empty(),
        "{} textual alternative cases failed:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
            + "\nfailed alternatives: "
            + &failures
                .iter()
                .take(200)
                .filter_map(|failure| failure.split_whitespace().nth(1))
                .collect::<Vec<_>>()
                .join(", ")
    );
}

#[test]
fn exact_part2a_parser_regressions_are_exercised() {
    for (source, expected) in [
        (
            "flow Generated from Generated Generated to Generated Generated ;\n",
            "flow Generated from Generated Generated to Generated Generated;\n",
        ),
        (
            "# Generated . Generated dependency Generated to Generated ;\n",
            "#Generated.Generated dependency Generated to Generated;\n",
        ),
    ] {
        let parsed = parse_source(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "parser regression for {source:?}: {:?}",
            parsed.diagnostics
        );
        let formatted = SysmlEngine::format_textual_source(source, Dialect::Sysml)
            .expect("regression fixture formats");
        assert_eq!(formatted, expected);
        assert!(
            parse_source(&formatted).diagnostics.is_empty(),
            "formatted parser regression for {source:?}"
        );
    }

    let form_feed = parse_kerml_source("package\x0cP;\n");
    assert!(
        form_feed.diagnostics.is_empty(),
        "form-feed whitespace regression: {:?}",
        form_feed.diagnostics
    );
}

#[test]
fn generated_sysml_alternatives_preserve_canonical_model_and_diagnostics() {
    let inventory: CaseInventory = serde_json::from_str(include_str!(
        "../../../tools/omg-conformance/textual_production_cases.json"
    ))
    .expect("valid generated textual cases");
    let blockers: BlockerInventory = serde_json::from_str(include_str!(
        "../../../tools/omg-conformance/textual_production_blockers.json"
    ))
    .expect("valid textual blocker inventory");
    let blocker_ids: BTreeSet<_> = blockers
        .blockers
        .iter()
        .map(|blocker| blocker.id.as_str())
        .collect();
    let mut files = BTreeMap::new();
    let mut formatted_files = BTreeMap::new();
    for (index, case) in inventory
        .cases
        .iter()
        .filter(|case| !blocker_ids.contains(case.id.as_str()))
        .enumerate()
    {
        let syntax = parse(case);
        if !syntax.diagnostics.is_empty() {
            continue;
        }
        let case_file = if case.grammar == "kerml-textual" {
            "case.kerml"
        } else {
            "case.sysml"
        };
        let dialect = if case.grammar == "kerml-textual" {
            Dialect::Kerml
        } else {
            Dialect::Sysml
        };
        let formatted = SysmlEngine::format_textual_source(&case.source, dialect)
            .expect("valid formatter input");
        let unique = format!("Generated{index:04}");
        let file = format!("{index:04}_{case_file}");
        files.insert(file.clone(), case.source.replace("Generated", &unique));
        formatted_files.insert(file, formatted.replace("Generated", &unique));
    }
    files.insert(
        "unrelated.sysml".to_string(),
        "package Unrelated;\n".to_string(),
    );
    formatted_files.insert(
        "unrelated.sysml".to_string(),
        "package Unrelated;\n".to_string(),
    );

    let before = SysmlEngine::parse_workspace(&files);
    let after = SysmlEngine::parse_workspace(&formatted_files);
    let mut crud = syssur_model::CanonicalModel::default();
    let mut crud_cases = 0;
    for (index, file) in files
        .keys()
        .filter(|file| file.as_str() != "unrelated.sysml")
        .enumerate()
    {
        let Some(element) = before.canonical.elements.values().find(|element| {
            element
                .source_span
                .as_ref()
                .is_some_and(|span| span.file == *file)
        }) else {
            continue;
        };
        let id = format!("production-crud-{index}");
        crud.metamodel.entry(element.metaclass.clone()).or_default();
        crud.create(syssur_model::CanonicalElement::new(
            id.clone(),
            element.metaclass.clone(),
        ))
        .unwrap_or_else(|error| panic!("{file}: create failed: {error}"));
        crud.update(&id, |element| element.name = Some("Updated".into()))
            .unwrap_or_else(|error| panic!("{file}: update failed: {error}"));
        assert_eq!(
            crud.read(&id).and_then(|element| element.name.as_deref()),
            Some("Updated")
        );
        crud.delete(&id)
            .unwrap_or_else(|error| panic!("{file}: delete failed: {error}"));
        assert!(crud.read(&id).is_none());
        crud_cases += 1;
    }
    assert!(
        crud_cases >= 850,
        "too few canonical CRUD cases: {crud_cases}"
    );
    let before = canonical_signature(&before.canonical);
    let after = canonical_signature(&after.canonical);
    assert!(
        before == after,
        "the combined canonical production model changed after formatting"
    );
}

fn canonical_signature(model: &syssur_model::CanonicalModel) -> serde_json::Value {
    let mut model = model.clone();
    for element in model.elements.values_mut() {
        element.source_span = None;
    }
    for diagnostic in &mut model.diagnostics {
        diagnostic.source_span = None;
    }
    serde_json::to_value(model).expect("serialize canonical model")
}

#[test]
fn generated_lexical_alternatives_are_recognized_and_reserved_names_are_diagnosed() {
    let inventory: CaseInventory = serde_json::from_str(include_str!(
        "../../../tools/omg-conformance/textual_production_cases.json"
    ))
    .expect("valid generated textual cases");
    let mut exercised = 0;

    for case in inventory.unsupported.iter() {
        let parser: fn(&str) -> sysmlv2_syntax::parser::Parse = if case.grammar == "kerml-textual" {
            parse_kerml_source
        } else {
            parse_source
        };
        match case.production.as_str() {
            "RESERVED_KEYWORD" => {
                let keyword = case
                    .expression
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
                    .expect("literal keyword");
                let quoted = parser(&format!("package '{keyword}';\n"));
                assert!(
                    quoted.diagnostics.is_empty(),
                    "{}#{}: quoted keyword rejected: {:?}",
                    case.production,
                    case.alternative,
                    quoted.diagnostics
                );
                let unquoted = parser(&format!("package {keyword};\n"));
                assert!(
                    !unquoted.diagnostics.is_empty(),
                    "{}#{}: reserved keyword accepted as a declaration name",
                    case.production,
                    case.alternative
                );
                exercised += 1;
            }
            "RESERVED_SYMBOL" => {
                let symbol = case
                    .expression
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
                    .expect("literal symbol");
                let parsed = parser(&format!("package P {{ attribute value; {symbol} }}\n"));
                assert!(
                    parsed
                        .diagnostics
                        .iter()
                        .all(|diagnostic| !diagnostic.message.contains("unexpected character")),
                    "{}#{}: symbol was not lexically recognized: {:?}",
                    case.production,
                    case.alternative,
                    parsed.diagnostics
                );
                exercised += 1;
            }
            "WHITE_SPACE" => {
                let separator = match case.alternative {
                    1 => " ",
                    2 => "\t",
                    3 => "\x0c",
                    4 => "\r\n",
                    other => panic!("unexpected whitespace alternative {other}"),
                };
                let parsed = parser(&format!("package{separator}P;\n"));
                assert!(
                    parsed.diagnostics.is_empty(),
                    "whitespace alternative {} rejected: {:?}",
                    case.alternative,
                    parsed.diagnostics
                );
                exercised += 1;
            }
            "LINE_TEXT" | "SINGLE_LINE_NOTE" | "MULTILINE_NOTE" => {
                let source = match case.production.as_str() {
                    "SINGLE_LINE_NOTE" => "// production lexical note\npackage P;\n",
                    "MULTILINE_NOTE" => "//* production lexical note */\npackage P;\n",
                    _ => "// arbitrary line text\npackage P;\n",
                };
                let parsed = parser(source);
                assert!(
                    parsed.diagnostics.is_empty(),
                    "{}#{} rejected: {:?}",
                    case.production,
                    case.alternative,
                    parsed.diagnostics
                );
                exercised += 1;
            }
            _ => {}
        }
    }
    assert!(
        exercised >= 279,
        "expected all implemented lexical-only alternatives, got {exercised}"
    );
}

#[test]
fn cross_file_import_alias_and_qualified_resolution_preserve_canonical_references() {
    let files = BTreeMap::from([
        (
            "types.sysml".to_string(),
            "package Types {\n\
                 part def Component { attribute mass : ScalarValues::Real; }\n\
                 port def Signal;\n\
                 part def Assembly { part member : Component; }\n\
             }\n"
            .to_string(),
        ),
        (
            "consumer.sysml".to_string(),
            "import Types::Component;\n\
             alias C for Types::Component;\n\
             package Consumer {\n\
                 part direct : Types::Component;\n\
                 part imported : Component;\n\
                 part aliased : C;\n\
                 part def Specialized specializes Types::Component;\n\
                 part source : Types::Component;\n\
                 part subsetted subsets source;\n\
                 port signal : ~Types::Signal;\n\
                 part assembly : Types::Assembly {\n\
                     part member redefines Types::Assembly::member;\n\
                     attribute computed = member.mass + 1;\n\
                 }\n\
             }\n"
            .to_string(),
        ),
    ]);
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        !parsed.canonical.diagnostics.iter().any(|diagnostic| {
            diagnostic.message.contains("unresolved") || diagnostic.message.contains("ambiguous")
        }),
        "{:?}",
        parsed.canonical.diagnostics
    );
    let component_id = parsed
        .canonical
        .elements
        .values()
        .find(|element| element.qualified_name.as_deref() == Some("Types::Component"))
        .expect("canonical Component definition")
        .id
        .clone();
    for name in ["direct", "imported", "aliased"] {
        let element = parsed
            .canonical
            .elements
            .values()
            .find(|element| {
                element.name.as_deref() == Some(name)
                    && element
                        .source_span
                        .as_ref()
                        .is_some_and(|span| span.file == "consumer.sysml")
            })
            .unwrap_or_else(|| panic!("missing canonical {name}"));
        let typing = element
            .derived_properties
            .get("type")
            .and_then(|fact| fact.value.as_ref())
            .expect("derived type");
        assert!(
            typing
                .as_array()
                .is_some_and(|targets| targets.contains(&serde_json::json!({"@id": component_id}))),
            "missing resolved Component typing for {name}: {element:?}"
        );
    }
    assert!(
        parsed
            .canonical
            .elements
            .values()
            .any(|element| element.metaclass.contains("Redefinition")),
        "cross-file redefinition was not materialized"
    );
    assert!(
        parsed
            .canonical
            .elements
            .values()
            .any(|element| element.metaclass.contains("Subsetting")),
        "cross-file subsetting was not materialized"
    );
    let conjugated = parsed
        .canonical
        .elements
        .values()
        .find(|element| {
            element.name.as_deref() == Some("signal")
                && element
                    .source_span
                    .as_ref()
                    .is_some_and(|span| span.file == "consumer.sysml")
        })
        .expect("canonical conjugated port");
    assert!(
        conjugated
            .derived_properties
            .get("isConjugated")
            .and_then(|fact| fact.value.as_ref())
            .and_then(serde_json::Value::as_bool)
            == Some(true),
        "port conjugation was not resolved: {conjugated:?}"
    );
}

#[test]
fn ambiguity_and_negative_textual_cases_preserve_required_diagnostics() {
    let negative = [
        (
            "ambiguous.sysml",
            "package A { part def X; }\n\
             package B { part def X; }\n\
             package C {\n\
                 private import A::*;\n\
                 private import B::*;\n\
                 part value : X;\n\
             }\n",
            "ambiguous reference `x`",
        ),
        (
            "unterminated-string.sysml",
            "package 'broken;\n",
            "unterminated",
        ),
        (
            "invalid-escape.sysml",
            "package 'bad\\q';\n",
            "invalid escape",
        ),
        (
            "invalid-multiplicity.sysml",
            "part def P { part x[2..1]; }\n",
            "multiplicity",
        ),
        (
            "invalid-expression.sysml",
            "part def P { attribute x = (1 + ); }\n",
            "expression",
        ),
        (
            "invalid-import.sysml",
            "package P { import Missing::*; }\n",
            "unresolved",
        ),
        (
            "invalid-visibility.sysml",
            "package P { secret part x; }\n",
            "expected `;` or `{`",
        ),
        (
            "invalid-extension.sysml",
            "package P { #Missing part x; }\n",
            "unresolved",
        ),
        (
            "invalid-ownership.sysml",
            "part def P { entry part x; }\n",
            "expected a name",
        ),
    ];
    let files = negative
        .iter()
        .map(|(file, source, _)| (file.to_string(), source.to_string()))
        .collect();
    let parsed = SysmlEngine::parse_workspace(&files);
    for (file, _, expected) in negative {
        assert!(
            parsed
                .canonical
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic
                    .source_span
                    .as_ref()
                    .is_some_and(|span| span.file == file)
                    && diagnostic.message.to_ascii_lowercase().contains(expected)),
            "{file}: expected {expected:?}, got {:?}",
            parsed.canonical.diagnostics
        );
    }
    let ambiguity = parsed
        .canonical
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("ambiguous reference `X`"))
        .expect("required ambiguity diagnostic");
    assert_eq!(ambiguity.severity, "error");
    assert_eq!(ambiguity.rule_id.as_deref(), Some("reference-ambiguous"));
}

fn collect_official_textual(path: &Path, files: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .expect("read corpus directory")
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            collect_official_textual(&entry, files);
        } else if matches!(
            entry.extension().and_then(|extension| extension.to_str()),
            Some("sysml" | "kerml")
        ) {
            files.push(entry);
        }
    }
}

#[test]
fn official_textual_corpus_parses_and_formats_without_ast_loss() {
    let root = release_dir().join("sysml/src");
    if !root.is_dir() {
        return;
    }

    let mut files = Vec::new();
    collect_official_textual(&root, &mut files);
    assert!(
        files.len() >= 250,
        "incomplete official corpus: {}",
        files.len()
    );

    for file in &files {
        let source = std::fs::read_to_string(file).expect("read official corpus file");
        let is_kerml = file.extension().and_then(|extension| extension.to_str()) == Some("kerml");
        let dialect = if is_kerml {
            Dialect::Kerml
        } else {
            Dialect::Sysml
        };
        let parsed = if is_kerml {
            parse_kerml_source(&source)
        } else {
            parse_source(&source)
        };
        assert!(
            parsed.diagnostics.is_empty(),
            "{}: {:?}",
            file.display(),
            parsed.diagnostics
        );
        let formatted = SysmlEngine::format_textual_source(&source, dialect)
            .unwrap_or_else(|diagnostics| panic!("{}: {diagnostics:?}", file.display()));
        let reparsed = if is_kerml {
            parse_kerml_source(&formatted)
        } else {
            parse_source(&formatted)
        };
        assert!(
            reparsed.diagnostics.is_empty(),
            "{} formatted: {:?}",
            file.display(),
            reparsed.diagnostics
        );
        assert_eq!(
            normalized(&format!("{:#?}", parsed.unit)),
            normalized(&format!("{:#?}", reparsed.unit)),
            "{} changed AST after formatting",
            file.display()
        );
    }
}

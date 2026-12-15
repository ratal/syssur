use super::*;
use std::collections::BTreeMap;
use syssur_lang::SysmlEngine;

fn rich_model_graph() -> syssur_model::DefinitionGraph {
    let mut files = BTreeMap::new();
    files.insert(
        "system.sysml".to_string(),
        r#"package RoverSystem {
    private import ScalarValues::*;
    private import StandardViewDefinitions::*;
    private import AutomotiveSafety::ISO26262::*;
    private import AutomotiveCybersecurity::ISO21434::*;

    port def PowerPort {
        out item energy : Real;
    }
    part def Battery {
        attribute capacityKWh : Real = 4.5;
        port powerOut : PowerPort;
    }
    part def Motor {
        attribute maxPowerKW : Real = 12.0;
        port powerIn : ~PowerPort;
    }
    part def Rover {
        part battery : Battery;
        part motor : Motor;
        connect battery.powerOut to motor.powerIn;
    }
    state def DriveModes {
        entry; then Idle;
        state Idle;
        state Driving;
        transition engage first Idle then Driving;
    }
    requirement def <'REQ-01'> PowerReq {
        doc /* The rover shall provide at least 4 kWh of stored energy. */
    }
    requirement def <'REQ-02'> ThermalReq {
        doc /* The battery pack shall remain below 55 degC during nominal operation. */
    }
    requirement powerReq : PowerReq;
    requirement thermalReq : ThermalReq;
    satisfy powerReq by Rover;
    view archView : GeneralView {
        expose RoverSystem::**;
    }
    view ibdView : InterconnectionView {
        expose RoverSystem::Rover;
    }
}
"#
        .to_string(),
    );
    SysmlEngine::parse_workspace(&files).graph
}

#[test]
fn all_seven_presets_and_spec_json_round_trip_work() {
    let graph = rich_model_graph();
    for preset in DocPreset::ALL {
        let spec = DocumentSpec::from_preset(preset, "RoverSystem", DocLocale::Fr);
        let json = spec.to_json_pretty().expect("serialize spec");
        let reparsed = DocumentSpec::from_json(&json).expect("deserialize spec");
        assert_eq!(spec, reparsed);

        let outline = preview_outline(&graph, &spec);
        assert!(
            !outline.sections.is_empty(),
            "preset {preset:?} has no sections"
        );

        let docx = generate_document(
            &graph,
            &spec,
            DocOutputFormat::Docx,
            &GenerateAssets::default(),
        )
        .expect("docx");
        assert!(!docx.bytes.is_empty());

        let pdf = generate_document(
            &graph,
            &spec,
            DocOutputFormat::Pdf,
            &GenerateAssets::default(),
        )
        .expect("pdf");
        assert!(pdf.bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.bytes.ends_with(b"%%EOF\n"));
    }
}

#[test]
fn docx_contains_valid_ooxml_native_svg_blip_and_1x_png_fallback() {
    let graph = rich_model_graph();
    let spec = DocumentSpec::from_preset(DocPreset::Sdd, "RoverSystem", DocLocale::Fr);
    let out = generate_document(
        &graph,
        &spec,
        DocOutputFormat::Docx,
        &GenerateAssets::default(),
    )
    .expect("generate docx");

    let entries = syssur_lang::interchange::read_zip(&out.bytes).expect("valid zip");
    let map: BTreeMap<String, Vec<u8>> = entries.into_iter().collect();

    for required in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/_rels/document.xml.rels",
        "word/styles.xml",
        "word/settings.xml",
        "word/header1.xml",
        "word/footer1.xml",
        "docProps/core.xml",
    ] {
        let bytes = map
            .get(required)
            .unwrap_or_else(|| panic!("missing {required} in .docx"));
        let xml = std::str::from_utf8(bytes).expect("utf-8 xml");
        roxmltree::Document::parse(xml)
            .unwrap_or_else(|e| panic!("invalid XML in {required}: {e}\n{xml}"));
    }

    let ct = std::str::from_utf8(&map["[Content_Types].xml"]).unwrap();
    assert!(ct.contains("Extension=\"svg\""), "missing svg content type");
    assert!(ct.contains("Extension=\"png\""), "missing png content type");

    let doc_xml = std::str::from_utf8(&map["word/document.xml"]).unwrap();
    assert!(
        doc_xml.contains("<asvg:svgBlip"),
        "expected native OOXML svgBlip"
    );
    assert!(doc_xml.contains("TOC \\o"), "expected Word TOC field");
    assert!(
        doc_xml.contains("<w:tblHeader/>"),
        "expected repeating table header"
    );

    let svg_count = map.keys().filter(|k| k.ends_with(".svg")).count();
    let png_count = map.keys().filter(|k| k.ends_with(".png")).count();
    assert!(svg_count >= 1, "expected native vector SVG media entry");
    assert!(png_count >= 1, "expected 1x PNG fallback media entry");
    for (k, v) in &map {
        if k.ends_with(".png") {
            assert!(v.starts_with(b"\x89PNG\r\n\x1a\n"), "corrupt PNG {k}");
        }
    }

    let footer = std::str::from_utf8(&map["word/footer1.xml"]).unwrap();
    assert!(footer.contains("PAGE") && footer.contains("NUMPAGES"));
}

#[test]
fn corporate_docx_template_coalesces_fragmented_runs_and_preserves_styles() {
    let graph = rich_model_graph();
    let mut spec = DocumentSpec::from_preset(DocPreset::Srs, "RoverSystem", DocLocale::EnUs);
    spec.title = "Corporate Rover SRS".to_string();
    spec.doc_id = "CORP-SRS-99".to_string();
    spec.version = "2.4".to_string();

    // Build a synthetic corporate .docx with Word-fragmented runs (`{{ti` + `tle}}`), custom style,
    // header placeholder, and section injection tags.
    let corp_ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#;
    let corp_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let corp_doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let corp_styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="CorporateBanner"><w:name w:val="CorporateBanner"/></w:style></w:styles>"#;
    let corp_hdr = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>{{doc_</w:t></w:r><w:r><w:t>id}} v{{version}}</w:t></w:r></w:p></w:hdr>"#;
    let corp_doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="CorporateBanner"/></w:pPr><w:r><w:t>{{ti</w:t></w:r><w:r><w:t>tle}}</w:t></w:r></w:p><w:p><w:r><w:t>{{section:requirements}}</w:t></w:r></w:p><w:p><w:r><w:t>{{body}}</w:t></w:r></w:p><w:sectPr/></w:body></w:document>"#;

    let tpl_bytes = syssur_lang::interchange::write_zip(&[
        ("[Content_Types].xml", corp_ct.as_bytes()),
        ("_rels/.rels", corp_rels.as_bytes()),
        ("word/_rels/document.xml.rels", corp_doc_rels.as_bytes()),
        ("word/styles.xml", corp_styles.as_bytes()),
        ("word/header1.xml", corp_hdr.as_bytes()),
        ("word/document.xml", corp_doc.as_bytes()),
    ])
    .expect("build corporate template");

    let placeholders = inspect_docx_template_placeholders(&tpl_bytes).expect("inspect tags");
    assert!(placeholders.contains(&"{{title}}".to_string()));
    assert!(placeholders.contains(&"{{doc_id}}".to_string()));
    assert!(placeholders.contains(&"{{section:requirements}}".to_string()));
    assert!(placeholders.contains(&"{{body}}".to_string()));

    let merged = generate_document(
        &graph,
        &spec,
        DocOutputFormat::Docx,
        &GenerateAssets {
            docx_template: Some(tpl_bytes),
            ..Default::default()
        },
    )
    .expect("merge corporate docx");

    let map: BTreeMap<String, Vec<u8>> = syssur_lang::interchange::read_zip(&merged.bytes)
        .expect("read merged zip")
        .into_iter()
        .collect();

    // Corporate styles preserved verbatim
    let out_styles = std::str::from_utf8(&map["word/styles.xml"]).unwrap();
    assert!(out_styles.contains("CorporateBanner"));

    // Header placeholder substituted
    let out_hdr = std::str::from_utf8(&map["word/header1.xml"]).unwrap();
    assert!(out_hdr.contains("CORP-SRS-99 v2.4"), "got {out_hdr}");

    // Document XML valid, placeholders replaced, native SVG & requirements injected
    let out_doc = std::str::from_utf8(&map["word/document.xml"]).unwrap();
    roxmltree::Document::parse(out_doc).expect("merged document.xml must be valid XML");
    assert!(out_doc.contains("Corporate Rover SRS"));
    assert!(out_doc.contains("REQ-01"));
    assert!(!out_doc.contains("{{title}}") && !out_doc.contains("{{body}}"));
    assert!(out_doc.contains("<asvg:svgBlip"));
}

#[test]
fn pdf_embeds_native_vector_form_xobjects_clickable_toc_and_korean_japanese_cjk() {
    let graph = rich_model_graph();

    // 1. Korean report (ko)
    let mut ko_spec = DocumentSpec::from_preset(DocPreset::Sdd, "로버 시스템", DocLocale::Ko);
    ko_spec.title = "시스템 아키텍처 설계서 — RoverSystem".to_string();
    ko_spec.author = "시스템 엔지니어링 팀".to_string();

    let ko_pdf = generate_document(
        &graph,
        &ko_spec,
        DocOutputFormat::Pdf,
        &GenerateAssets::default(),
    )
    .expect("korean pdf");
    let ko_raw = String::from_utf8_lossy(&ko_pdf.bytes);
    assert!(ko_raw.starts_with("%PDF-1.4\n"));
    assert!(
        ko_raw.contains("/Subtype /Form"),
        "expected native vector PDF Form XObject for diagrams"
    );
    assert!(ko_raw.contains("/Outlines"), "expected PDF bookmarks");
    assert!(
        ko_raw.contains("/Subtype /Link"),
        "expected clickable TOC links"
    );
    assert!(
        ko_raw.contains("/Encoding /UniKS-UTF16-H"),
        "expected Korean CIDFont CMap"
    );
    assert!(
        ko_raw.contains("/Ordering (Korea1)"),
        "expected Adobe Korea1 CIDSystemInfo"
    );
    assert!(
        ko_raw.contains("<FEFF"),
        "expected UTF-16BE BOM titles for CJK bookmarks/metadata"
    );

    // Verify Korean DOCX declares Malgun Gothic East-Asian font
    let ko_docx = generate_document(
        &graph,
        &ko_spec,
        DocOutputFormat::Docx,
        &GenerateAssets::default(),
    )
    .expect("korean docx");
    let ko_map: BTreeMap<String, Vec<u8>> = syssur_lang::interchange::read_zip(&ko_docx.bytes)
        .unwrap()
        .into_iter()
        .collect();
    let ko_styles = std::str::from_utf8(&ko_map["word/styles.xml"]).unwrap();
    assert!(
        ko_styles.contains("Malgun Gothic"),
        "expected Korean eastAsia font"
    );
    let ko_doc_xml = std::str::from_utf8(&ko_map["word/document.xml"]).unwrap();
    assert!(ko_doc_xml.contains("시스템 아키텍처 설계서"));

    // 2. Japanese report (ja)
    let mut ja_spec = DocumentSpec::from_preset(DocPreset::Srs, "ローバーシステム", DocLocale::Ja);
    ja_spec.title = "システム要件仕様書 — RoverSystem".to_string();

    let ja_pdf = generate_document(
        &graph,
        &ja_spec,
        DocOutputFormat::Pdf,
        &GenerateAssets::default(),
    )
    .expect("japanese pdf");
    let ja_raw = String::from_utf8_lossy(&ja_pdf.bytes);
    assert!(
        ja_raw.contains("/Encoding /UniJIS-UTF16-H"),
        "expected Japanese CIDFont CMap"
    );
    assert!(
        ja_raw.contains("/Ordering (Japan1)"),
        "expected Adobe Japan1 CIDSystemInfo"
    );

    let ja_docx = generate_document(
        &graph,
        &ja_spec,
        DocOutputFormat::Docx,
        &GenerateAssets::default(),
    )
    .expect("japanese docx");
    let ja_map: BTreeMap<String, Vec<u8>> = syssur_lang::interchange::read_zip(&ja_docx.bytes)
        .unwrap()
        .into_iter()
        .collect();
    let ja_styles = std::str::from_utf8(&ja_map["word/styles.xml"]).unwrap();
    assert!(
        ja_styles.contains("Yu Gothic"),
        "expected Japanese eastAsia font"
    );

    // 3. Standalone HTML contains inline vector <svg> + lang="ja"
    let ja_html = generate_document(
        &graph,
        &ja_spec,
        DocOutputFormat::Html,
        &GenerateAssets::default(),
    )
    .expect("japanese html");
    let html_str = String::from_utf8(ja_html.bytes).expect("utf-8 html");
    assert!(html_str.contains("lang=\"ja\""));
    assert!(html_str.contains("<svg "));
    assert!(html_str.contains("システム要件仕様書"));
}

use crate::diagrams::{extract_cameo_diagrams, extract_ea_diagrams, extract_papyrus_notation};
use crate::v1_ir::{
    AggregationKind, SkippedEntry, V1ConnectorEnd, V1Diagram, V1Element, V1Kind, V1Model,
    V1SlotValue, V1StereotypeApp, V1Value,
};
use crate::{MigrateError, MigrateOptions, SourceDialect};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashSet};

const XMI_NS: &str = "http://www.omg.org/spec/XMI/";
const XMI_21_NS: &str = "http://schema.omg.org/spec/XMI/";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub fn load_v1_bytes(
    filename: &str,
    bytes: &[u8],
    options: &MigrateOptions,
) -> Result<V1Model, MigrateError> {
    load_v1_bytes_with_notation(filename, bytes, None, options)
}

pub fn load_v1_bytes_with_notation(
    filename: &str,
    bytes: &[u8],
    external_notation_xml: Option<&str>,
    options: &MigrateOptions,
) -> Result<V1Model, MigrateError> {
    let is_zip = bytes.starts_with(b"PK\x03\x04")
        || filename.to_ascii_lowercase().ends_with(".mdzip")
        || filename.to_ascii_lowercase().ends_with(".zip");

    if is_zip {
        let entries = syssur_lang::interchange::read_zip(bytes).map_err(|message| {
            MigrateError::ArchiveError {
                filename: filename.to_string(),
                message,
            }
        })?;
        let selected = entries
            .iter()
            .find(|(name, _)| name.ends_with("com.nomagic.magicdraw.uml_model.model"))
            .or_else(|| {
                entries
                    .iter()
                    .filter(|(name, _)| {
                        let lower = name.to_ascii_lowercase();
                        lower.ends_with(".xmi")
                            || lower.ends_with(".uml")
                            || lower.ends_with(".xml")
                            || lower.ends_with(".model")
                            || lower.ends_with(".sysml")
                    })
                    .max_by_key(|(_, data)| data.len())
            })
            .ok_or_else(|| MigrateError::ArchiveError {
                filename: filename.to_string(),
                message: "No UML/XMI model entry found inside ZIP/.mdzip archive".to_string(),
            })?;
        let selected_name = selected.0.to_ascii_lowercase();
        let is_mdzip_model = selected_name.ends_with("com.nomagic.magicdraw.uml_model.model")
            || filename.to_ascii_lowercase().ends_with(".mdzip");
        let xml = std::str::from_utf8(&selected.1).map_err(|e| MigrateError::Utf8Error {
            filename: selected.0.clone(),
            message: e.to_string(),
        })?;
        let mut extra_notations: Vec<String> = entries
            .iter()
            .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".notation"))
            .map(|(name, data)| {
                std::str::from_utf8(data)
                    .map(str::to_string)
                    .map_err(|e| MigrateError::Utf8Error {
                        filename: name.clone(),
                        message: e.to_string(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(ext) = external_notation_xml {
            extra_notations.push(ext.to_string());
        }
        return load_v1_xml_with_notations(
            filename,
            xml,
            &extra_notations,
            options,
            is_mdzip_model,
        );
    }

    let xml = std::str::from_utf8(bytes).map_err(|e| MigrateError::Utf8Error {
        filename: filename.to_string(),
        message: e.to_string(),
    })?;
    let notations: Vec<String> = external_notation_xml
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();
    load_v1_xml_with_notations(filename, xml, &notations, options, false)
}

pub fn load_v1_xml(
    filename: &str,
    xml_raw: &str,
    options: &MigrateOptions,
    from_zip: bool,
) -> Result<V1Model, MigrateError> {
    load_v1_xml_with_notations(filename, xml_raw, &[], options, from_zip)
}

pub fn load_v1_xml_with_notation(
    filename: &str,
    xml_raw: &str,
    notation_xml: Option<&str>,
    options: &MigrateOptions,
    from_zip: bool,
) -> Result<V1Model, MigrateError> {
    let notations: Vec<String> = notation_xml
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();
    load_v1_xml_with_notations(filename, xml_raw, &notations, options, from_zip)
}

fn load_v1_xml_with_notations(
    filename: &str,
    xml_raw: &str,
    notations: &[String],
    options: &MigrateOptions,
    from_mdzip: bool,
) -> Result<V1Model, MigrateError> {
    let xml = xml_raw.trim_start_matches('\u{feff}').trim();
    if !xml.starts_with('<') {
        return Err(MigrateError::XmlError {
            filename: filename.to_string(),
            message: "File is not XML/XMI (if it is already textual SysML v2, use Project -> Import .sysml... instead)".to_string(),
        });
    }
    let doc = Document::parse(xml).map_err(|e| MigrateError::XmlError {
        filename: filename.to_string(),
        message: e.to_string(),
    })?;
    if let Some(duplicate) = duplicate_xmi_id(&doc) {
        return Err(MigrateError::XmlError {
            filename: filename.to_string(),
            message: format!("Duplicate UML/SysML XMI id `{duplicate}`"),
        });
    }

    let root = doc.root_element();
    let detected = if options.dialect != SourceDialect::Auto {
        options.dialect
    } else if !notations.is_empty() && !from_mdzip {
        let d = detect_dialect(&doc, root, false);
        if d == SourceDialect::OmgXmi {
            SourceDialect::Papyrus
        } else {
            d
        }
    } else {
        detect_dialect(&doc, root, from_mdzip)
    };

    let mut elements: BTreeMap<String, V1Element> = BTreeMap::new();
    let mut root_ids: Vec<String> = Vec::new();
    let mut skipped: Vec<SkippedEntry> = Vec::new();
    let mut stereo_apps: BTreeMap<String, Vec<V1StereotypeApp>> = BTreeMap::new();
    let mut skipped_root_subtrees: HashSet<String> = HashSet::new();
    let mut synth_seq = 1usize;

    // Identify top-level UML model container(s) and sibling stereotype/extension blocks.
    let top_nodes: Vec<Node<'_, '_>> = if root.tag_name().name() == "XMI" {
        root.children().filter(|n| n.is_element()).collect()
    } else {
        vec![root]
    };

    for node in top_nodes {
        let tag = node.tag_name().name();
        if tag == "Extension" {
            parse_extension_node(node, &mut stereo_apps);
            continue;
        }
        if tag == "Documentation" {
            continue;
        }
        if is_stereotype_element(node) {
            collect_stereotype_app(node, &mut stereo_apps);
            continue;
        }
        if is_uml_model_or_package(node) || looks_like_uml_node(node) {
            if let Some(id) = walk_uml_element(
                node,
                None,
                &mut elements,
                &mut skipped,
                &mut skipped_root_subtrees,
                options.skip_tool_profiles,
                &mut synth_seq,
            ) {
                root_ids.push(id);
            }
        }
    }

    // Apply collected stereotype applications (OMG/Papyrus/Cameo sibling elements + EA extension tags)
    for (target_id, apps) in stereo_apps {
        if let Some(el) = elements.get_mut(&target_id) {
            for app in apps {
                merge_stereotype_app(el, app);
            }
        }
    }

    if elements.is_empty() && root_ids.is_empty() {
        return Err(MigrateError::NoModelFound(filename.to_string()));
    }

    let mut diagrams: Vec<V1Diagram> = Vec::new();
    extract_cameo_diagrams(&doc, &mut diagrams);
    extract_ea_diagrams(&doc, &mut diagrams);
    for notation_xml in notations {
        extract_papyrus_notation(notation_xml, &mut diagrams)?;
    }

    let model = V1Model {
        source_filename: filename.to_string(),
        detected_dialect: detected,
        root_ids,
        elements,
        diagrams,
        skipped,
    };
    if options.strict {
        let issues = model.validate();
        if let Some(first) = issues.first() {
            return Err(MigrateError::SourceValidationError {
                filename: filename.to_string(),
                issue_count: issues.len(),
                first_issue: first.message.clone(),
            });
        }
    }
    Ok(model)
}

fn detect_dialect(doc: &Document<'_>, root: Node<'_, '_>, from_zip: bool) -> SourceDialect {
    if from_zip {
        return SourceDialect::Cameo;
    }
    for ns in root.namespaces() {
        let uri = ns.uri();
        if uri.contains("eclipse.org/papyrus/sysml") {
            return SourceDialect::Papyrus;
        }
        if uri.contains("sparxsystems.com") || uri.contains("SysML1.4") || uri.contains("SysML1.3")
        {
            return SourceDialect::EnterpriseArchitect;
        }
        if uri.starts_with("http:///SysML")
            || uri.contains("nomagic.com")
            || uri.contains("magicdraw")
        {
            return SourceDialect::Cameo;
        }
    }
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.tag_name().name() == "Documentation" {
            if let Some(exp) = attr_any(node, &["exporter", "xmi:exporter"]) {
                let lower = exp.to_ascii_lowercase();
                if lower.contains("enterprise architect") {
                    return SourceDialect::EnterpriseArchitect;
                }
                if lower.contains("magicdraw") || lower.contains("cameo") {
                    return SourceDialect::Cameo;
                }
                if lower.contains("papyrus") {
                    return SourceDialect::Papyrus;
                }
            }
        }
        if node.tag_name().name() == "Extension" {
            if let Some(ext) = attr_any(node, &["extender"]) {
                let lower = ext.to_ascii_lowercase();
                if lower.contains("enterprise architect") {
                    return SourceDialect::EnterpriseArchitect;
                }
                if lower.contains("magicdraw") || lower.contains("cameo") {
                    return SourceDialect::Cameo;
                }
            }
        }
        if let Some(href) = attr_any(node, &["href"]) {
            if href.contains("MD_Customization") || href.contains("MagicDraw") {
                return SourceDialect::Cameo;
            }
            if href.contains("Papyrus") || href.contains("pathmap://SysML16_PROFILES") {
                return SourceDialect::Papyrus;
            }
        }
    }
    SourceDialect::OmgXmi
}

fn attr_any<'a>(node: Node<'a, 'a>, names: &[&str]) -> Option<&'a str> {
    for wanted in names {
        for attr in node.attributes() {
            let local = attr.name();
            let ns = attr.namespace().unwrap_or("");
            if let Some(short) = wanted.strip_prefix("xmi:") {
                if local == short
                    && (ns.starts_with(XMI_NS) || ns.starts_with(XMI_21_NS) || ns.is_empty())
                {
                    return Some(attr.value());
                }
            } else if let Some(short) = wanted.strip_prefix("xsi:") {
                if local == short && (ns == XSI_NS || ns.is_empty()) {
                    return Some(attr.value());
                }
            } else if local == *wanted && ns.is_empty() {
                return Some(attr.value());
            }
        }
    }
    None
}

fn duplicate_xmi_id(doc: &Document<'_>) -> Option<String> {
    let mut ids = HashSet::new();
    for node in doc.descendants().filter(|node| node.is_element()) {
        let Some(id) = attr_any(node, &["xmi:id", "id"]) else {
            continue;
        };
        if !ids.insert(id.to_string()) {
            return Some(id.to_string());
        }
    }
    None
}

fn has_xmi_or_uml_ns(node: Node<'_, '_>) -> bool {
    let uri = node.tag_name().namespace().unwrap_or("");
    uri.contains("omg.org/spec/UML")
        || uri.contains("omg.org/spec/SysML")
        || uri.contains("eclipse.org/uml2")
        || uri.contains("eclipse.org/papyrus")
        || uri.contains("omg.org/spec/XMI")
        || uri.contains("schema.omg.org/spec/XMI")
}

fn is_uml_model_or_package(node: Node<'_, '_>) -> bool {
    let t = node.tag_name().name();
    t == "Model" || t == "Package" || t == "Profile"
}

fn looks_like_uml_node(node: Node<'_, '_>) -> bool {
    attr_any(node, &["xmi:type", "xsi:type", "xmi:id"]).is_some() || has_xmi_or_uml_ns(node)
}

fn is_stereotype_element(node: Node<'_, '_>) -> bool {
    let ns = node.tag_name().namespace().unwrap_or("");
    let tag = node.tag_name().name();
    if is_uml_model_or_package(node) {
        return false;
    }
    if ns.contains("SysML")
        || ns.contains("sysml")
        || ns.contains("Blocks")
        || ns.contains("PortsAndFlows")
        || ns.contains("Requirements")
        || ns.contains("ConstraintBlocks")
        || ns.contains("Allocations")
        || ns.contains("ModelElements")
        || ns.contains("Activities")
    {
        return true;
    }
    node.attributes().any(|a| a.name().starts_with("base_"))
        || node
            .children()
            .any(|c| c.is_element() && c.tag_name().name().starts_with("base_"))
        || tag == "Block"
        || tag == "InterfaceBlock"
        || tag == "ConstraintBlock"
        || tag == "Requirement"
}

fn should_skip_package_or_profile(name: &str, kind: V1Kind, node: Node<'_, '_>) -> Option<String> {
    if kind == V1Kind::Profile {
        return Some("Standard/tool UML Profile definitions are skipped".to_string());
    }
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "sysml"
            | "uml"
            | "umlprimitivetypes"
            | "standardprofile"
            | "ecoreprimitivetypes"
            | "md_customization_for_sysml"
            | "dsl_customization"
            | "ui_prototyping_profile"
            | "simulationprofile"
            | "auxiliaryresources"
    ) {
        return Some(format!(
            "Standard library or tool customization profile `{trimmed}` skipped"
        ));
    }
    if let Some(uri) = attr_any(node, &["URI", "href"]) {
        if uri.contains("DSL_Customization")
            || uri.contains("UI_Prototyping_Profile")
            || uri.contains("SimulationProfile")
            || uri.contains("MD_Customization")
        {
            return Some(format!("Tool customization package `{trimmed}` skipped"));
        }
    }
    None
}

fn normalize_primitive_href(href: &str) -> Option<String> {
    let frag = href.rsplit('#').next().unwrap_or(href).trim();
    let lower = frag.to_ascii_lowercase();
    if lower.ends_with("real") || lower.contains("real") && !lower.contains("realization") {
        Some("Real".to_string())
    } else if lower.ends_with("integer") || lower.ends_with("int") || lower == "eint" {
        Some("Integer".to_string())
    } else if lower.ends_with("boolean") || lower.ends_with("bool") || lower == "eboolean" {
        Some("Boolean".to_string())
    } else if lower.ends_with("string") || lower == "estring" {
        Some("String".to_string())
    } else if lower.ends_with("unlimitednatural") {
        Some("Natural".to_string())
    } else if lower.contains("float") || lower.contains("double") {
        Some("Real".to_string())
    } else {
        None
    }
}

fn extract_ref_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((_, frag)) = trimmed.split_once('#') {
        if !frag.is_empty() {
            return Some(frag.to_string());
        }
    }
    Some(trimmed.to_string())
}

fn collect_refs_for_child_tag(node: Node<'_, '_>, child_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(attr_val) = attr_any(node, &[child_name]) {
        for tok in attr_val.split_whitespace() {
            if let Some(r) = extract_ref_id(tok) {
                out.push(r);
            }
        }
    }
    for child in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == child_name)
    {
        if let Some(idref) = attr_any(child, &["xmi:idref", "idref", "href"]) {
            if let Some(r) = extract_ref_id(idref) {
                out.push(r);
            }
        }
    }
    out
}

fn extract_bound_value(node: Node<'_, '_>, child_name: &str) -> Option<String> {
    let child = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == child_name)?;
    let raw = attr_any(child, &["value"])
        .map(str::to_string)
        .or_else(|| child.text().map(|t| t.trim().to_string()))?;
    if raw == "-1" {
        Some("*".to_string())
    } else {
        Some(raw)
    }
}

fn extract_default_or_spec_value(node: Node<'_, '_>, child_name: &str) -> Option<String> {
    let child = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == child_name)?;
    if let Some(val) = attr_any(child, &["value"]) {
        let typ = attr_any(child, &["xmi:type", "xsi:type"]).unwrap_or("");
        if typ.contains("LiteralString") {
            return Some(format!("\"{}\"", val.replace('"', "\\\"")));
        }
        return Some(val.to_string());
    }
    if let Some(body) = child
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "body")
        .and_then(|b| b.text())
    {
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(inst) = attr_any(child, &["instance"]) {
        return extract_ref_id(inst);
    }
    None
}

fn walk_uml_element(
    node: Node<'_, '_>,
    owner_id: Option<&str>,
    elements: &mut BTreeMap<String, V1Element>,
    skipped: &mut Vec<SkippedEntry>,
    skipped_subtrees: &mut HashSet<String>,
    skip_tool_profiles: bool,
    synth_seq: &mut usize,
) -> Option<String> {
    let tag = node.tag_name().name();
    let raw_type = attr_any(node, &["xmi:type", "xsi:type"])
        .map(str::to_string)
        .unwrap_or_else(|| {
            if is_uml_model_or_package(node) {
                format!("uml:{tag}")
            } else {
                tag.to_string()
            }
        });
    let kind = V1Kind::from_uml_type(&raw_type);

    let xmi_id = attr_any(node, &["xmi:id", "id"])
        .map(str::to_string)
        .unwrap_or_else(|| {
            let id = format!("_synth_{synth_seq}");
            *synth_seq += 1;
            id
        });
    let name = attr_any(node, &["name"]).unwrap_or("").trim().to_string();

    if skip_tool_profiles {
        if let Some(reason) = should_skip_package_or_profile(&name, kind, node) {
            skipped_subtrees.insert(xmi_id.clone());
            skipped.push(SkippedEntry {
                xmi_id,
                name: if name.is_empty() {
                    tag.to_string()
                } else {
                    name
                },
                kind: kind.label().to_string(),
                reason,
            });
            return None;
        }
    }

    let is_abstract =
        attr_any(node, &["isAbstract"]).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let is_conjugated =
        attr_any(node, &["isConjugated"]).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let is_service = attr_any(node, &["isService"])
        .map(|v| !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    let is_association_end = tag == "ownedEnd";
    let visibility = attr_any(node, &["visibility"])
        .unwrap_or("public")
        .to_string();
    let aggregation = match attr_any(node, &["aggregation"]).unwrap_or("") {
        "composite" => AggregationKind::Composite,
        "shared" => AggregationKind::Shared,
        _ => AggregationKind::None,
    };
    let direction = attr_any(node, &["direction"]).map(str::to_string);

    // Resolve type reference vs primitive href
    let mut type_ref: Option<String> = None;
    let mut type_primitive: Option<String> = None;
    if let Some(t_attr) = attr_any(node, &["type"]) {
        if let Some(prim) = normalize_primitive_href(t_attr) {
            type_primitive = Some(prim);
        } else {
            type_ref = extract_ref_id(t_attr);
        }
    } else if let Some(t_child) = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "type")
    {
        if let Some(href) = attr_any(t_child, &["href"]) {
            if let Some(prim) = normalize_primitive_href(href) {
                type_primitive = Some(prim);
            } else {
                type_ref = extract_ref_id(href);
            }
        } else if let Some(idref) = attr_any(t_child, &["xmi:idref", "idref"]) {
            type_ref = extract_ref_id(idref);
        }
    }

    let lower = extract_bound_value(node, "lowerValue");
    let upper = extract_bound_value(node, "upperValue");
    let default_value = extract_default_or_spec_value(node, "defaultValue");

    let mut general_ids = Vec::new();
    for g in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "generalization")
    {
        general_ids.extend(collect_refs_for_child_tag(g, "general"));
    }
    let subsetted_ids = collect_refs_for_child_tag(node, "subsettedProperty");
    let redefined_ids = collect_refs_for_child_tag(node, "redefinedProperty");
    let client_ids = collect_refs_for_child_tag(node, "client");
    let supplier_ids = collect_refs_for_child_tag(node, "supplier");
    let member_end_ids = collect_refs_for_child_tag(node, "memberEnd");
    let conveyed_ids = collect_refs_for_child_tag(node, "conveyed");
    let represented_ids = collect_refs_for_child_tag(node, "represented");
    let info_source_ids = collect_refs_for_child_tag(node, "informationSource");
    let info_target_ids = collect_refs_for_child_tag(node, "informationTarget");
    let annotated_ids = collect_refs_for_child_tag(node, "annotatedElement");

    let mut connector_ends = Vec::new();
    for end in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "end")
    {
        let role_id = collect_refs_for_child_tag(end, "role").into_iter().next();
        let part_with_port_id = collect_refs_for_child_tag(end, "partWithPort")
            .into_iter()
            .next();
        connector_ends.push(V1ConnectorEnd {
            role_id,
            part_with_port_id,
            property_path_ids: Vec::new(),
        });
    }

    let comment_body = if kind == V1Kind::Comment {
        attr_any(node, &["body"]).map(str::to_string).or_else(|| {
            node.children()
                .find(|c| c.is_element() && c.tag_name().name() == "body")
                .and_then(|b| b.text())
                .map(|t| t.trim().to_string())
        })
    } else {
        None
    };

    let constraint_expr = if kind == V1Kind::Constraint {
        extract_default_or_spec_value(node, "specification")
    } else {
        None
    };

    let classifier_ids = collect_refs_for_child_tag(node, "classifier");
    let defining_feature_id = collect_refs_for_child_tag(node, "definingFeature")
        .into_iter()
        .next();

    let mut slot_values = Vec::new();
    if kind == V1Kind::Slot {
        for v in node
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "value")
        {
            if let Some(inst) = attr_any(v, &["instance"]).and_then(extract_ref_id) {
                slot_values.push(V1SlotValue::InstanceRef(inst));
            } else if let Some(val) = attr_any(v, &["value"]) {
                let typ = attr_any(v, &["xmi:type", "xsi:type"]).unwrap_or("");
                if typ.contains("LiteralString") {
                    slot_values.push(V1SlotValue::Literal(format!(
                        "\"{}\"",
                        val.replace('"', "\\\"")
                    )));
                } else {
                    slot_values.push(V1SlotValue::Literal(val.to_string()));
                }
            }
        }
    }

    let pseudostate_kind = if kind == V1Kind::Pseudostate {
        Some(
            attr_any(node, &["kind"])
                .unwrap_or("initial")
                .trim()
                .to_string(),
        )
    } else {
        None
    };

    let source_id = collect_refs_for_child_tag(node, "source")
        .into_iter()
        .next();
    let target_id = collect_refs_for_child_tag(node, "target")
        .into_iter()
        .next();

    let guard_expr = extract_guard_expr(node);
    let (trigger_text, trigger_event_id) = extract_trigger_info(node);
    let effect_text = extract_inline_behavior_text(node, "effect");
    let entry_behavior = extract_inline_behavior_text(node, "entry");
    let do_behavior = extract_inline_behavior_text(node, "doActivity");
    let exit_behavior = extract_inline_behavior_text(node, "exit");

    let behavior_ref_id = collect_refs_for_child_tag(node, "behavior")
        .into_iter()
        .next()
        .or_else(|| {
            collect_refs_for_child_tag(node, "operation")
                .into_iter()
                .next()
        })
        .or_else(|| {
            collect_refs_for_child_tag(node, "addition")
                .into_iter()
                .next()
        })
        .or_else(|| {
            collect_refs_for_child_tag(node, "extendedCase")
                .into_iter()
                .next()
        });
    let signal_ref_id = collect_refs_for_child_tag(node, "signal")
        .into_iter()
        .next();
    let represents_id = collect_refs_for_child_tag(node, "represents")
        .into_iter()
        .next();
    let mut covered_ids = collect_refs_for_child_tag(node, "covered");
    if kind == V1Kind::ActivityPartition {
        covered_ids.extend(collect_refs_for_child_tag(node, "node"));
    }
    let send_event_id = collect_refs_for_child_tag(node, "sendEvent")
        .into_iter()
        .next();
    let receive_event_id = collect_refs_for_child_tag(node, "receiveEvent")
        .into_iter()
        .next();
    let message_sort = attr_any(node, &["messageSort"]).map(str::to_string);
    let interaction_operator = attr_any(node, &["interactionOperator"]).map(str::to_string);
    let body_text = if matches!(kind, V1Kind::OpaqueAction | V1Kind::OpaqueBehavior) {
        attr_any(node, &["body"]).map(str::to_string).or_else(|| {
            node.children()
                .find(|c| c.is_element() && c.tag_name().name() == "body")
                .and_then(|b| b.text())
                .map(|t| t.trim().to_string())
                .filter(|s| !s.is_empty())
        })
    } else {
        None
    };
    let parameter_ref_id = collect_refs_for_child_tag(node, "parameter")
        .into_iter()
        .next();

    let attributes = node
        .attributes()
        .map(|attribute| {
            let name = attribute
                .namespace()
                .map(|namespace| format!("{{{namespace}}}{}", attribute.name()))
                .unwrap_or_else(|| attribute.name().to_string());
            (name, attribute.value().to_string())
        })
        .collect::<BTreeMap<_, _>>();
    let mut properties: BTreeMap<String, Vec<V1Value>> = BTreeMap::new();
    for (name, value) in &attributes {
        if is_reference_attribute(name) {
            for raw in value.split_whitespace() {
                if let Some(target) = extract_ref_id(raw) {
                    properties
                        .entry(attribute_local_name(name).to_string())
                        .or_default()
                        .push(V1Value::Reference {
                            target,
                            external: is_external_reference(raw),
                        });
                }
            }
        }
    }

    let mut children_ids = Vec::new();
    for child in node.children().filter(|c| c.is_element()) {
        let ctag = child.tag_name().name();
        let is_owned_member = attr_any(child, &["xmi:id"]).is_some()
            || matches!(
                ctag,
                "packagedElement"
                    | "ownedMember"
                    | "nestedClassifier"
                    | "ownedAttribute"
                    | "ownedPort"
                    | "ownedConnector"
                    | "ownedRule"
                    | "ownedComment"
                    | "ownedLiteral"
                    | "ownedOperation"
                    | "ownedParameter"
                    | "ownedBehavior"
                    | "ownedEnd"
                    | "slot"
                    | "region"
                    | "subvertex"
                    | "transition"
                    | "node"
                    | "edge"
                    | "group"
                    | "partition"
                    | "lifeline"
                    | "fragment"
                    | "message"
                    | "include"
                    | "extend"
                    | "operand"
                    | "argument"
                    | "result"
                    | "input"
                    | "output"
            )
            || attr_any(child, &["xmi:type", "xsi:type"]).is_some();
        // Avoid treating `<node xmi:idref="..."/>` reference stubs inside ActivityPartition as owned elements.
        let is_ref_only = ctag == "node"
            && attr_any(child, &["xmi:type", "xsi:type"]).is_none()
            && attr_any(child, &["xmi:idref", "idref", "href"]).is_some();
        if is_owned_member && !is_ref_only {
            if let Some(cid) = walk_uml_element(
                child,
                Some(&xmi_id),
                elements,
                skipped,
                skipped_subtrees,
                skip_tool_profiles,
                synth_seq,
            ) {
                children_ids.push(cid.clone());
                properties
                    .entry(ctag.to_string())
                    .or_default()
                    .push(V1Value::Owned(cid));
            }
        } else if ctag == "Extension" {
            // Ignore nested UML extensions at element level (handled at root & diagram extractor).
        } else if let Some(raw) = attr_any(child, &["xmi:idref", "idref", "href"]) {
            if let Some(target) = extract_ref_id(raw) {
                properties
                    .entry(ctag.to_string())
                    .or_default()
                    .push(V1Value::Reference {
                        target,
                        external: is_external_reference(raw),
                    });
            }
        } else {
            let child_attributes = child
                .attributes()
                .map(|attribute| (attribute.name().to_string(), attribute.value().to_string()))
                .collect::<BTreeMap<_, _>>();
            let text = child
                .text()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string);
            if !child_attributes.is_empty() || text.is_some() {
                properties
                    .entry(ctag.to_string())
                    .or_default()
                    .push(V1Value::Structured {
                        attributes: child_attributes,
                        text,
                    });
            }
        }
    }

    elements.insert(
        xmi_id.clone(),
        V1Element {
            xmi_id: xmi_id.clone(),
            kind,
            raw_type,
            xml_tag: tag.to_string(),
            namespace_uri: node.tag_name().namespace().map(str::to_string),
            name,
            owner_id: owner_id.map(str::to_string),
            children_ids,
            is_abstract,
            is_conjugated,
            is_service,
            is_association_end,
            visibility,
            aggregation,
            direction,
            type_ref,
            type_primitive,
            lower,
            upper,
            default_value,
            general_ids,
            subsetted_ids,
            redefined_ids,
            client_ids,
            supplier_ids,
            member_end_ids,
            connector_ends,
            conveyed_ids,
            represented_ids,
            info_source_ids,
            info_target_ids,
            annotated_ids,
            comment_body,
            constraint_expr,
            classifier_ids,
            defining_feature_id,
            slot_values,
            pseudostate_kind,
            source_id,
            target_id,
            guard_expr,
            trigger_text,
            trigger_event_id,
            effect_text,
            entry_behavior,
            do_behavior,
            exit_behavior,
            behavior_ref_id,
            signal_ref_id,
            represents_id,
            covered_ids,
            send_event_id,
            receive_event_id,
            message_sort,
            interaction_operator,
            body_text,
            parameter_ref_id,
            stereotypes: Vec::new(),
            attributes,
            properties,
        },
    );

    Some(xmi_id)
}

fn attribute_local_name(name: &str) -> &str {
    name.rsplit('}')
        .next()
        .unwrap_or(name)
        .rsplit(':')
        .next()
        .unwrap_or(name)
}

fn is_reference_attribute(name: &str) -> bool {
    if name.starts_with('{') && matches!(attribute_local_name(name), "id" | "type") {
        return false;
    }
    matches!(
        attribute_local_name(name),
        "type"
            | "classifier"
            | "client"
            | "supplier"
            | "general"
            | "memberEnd"
            | "conveyed"
            | "represented"
            | "informationSource"
            | "informationTarget"
            | "annotatedElement"
            | "subsettedProperty"
            | "redefinedProperty"
            | "source"
            | "target"
            | "behavior"
            | "operation"
            | "signal"
            | "represents"
            | "covered"
            | "sendEvent"
            | "receiveEvent"
            | "parameter"
            | "role"
            | "partWithPort"
            | "event"
            | "href"
            | "idref"
    )
}

fn is_external_reference(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.starts_with('#')
        && (trimmed.contains("://")
            || trimmed.contains("pathmap")
            || trimmed.contains('/')
            || trimmed.contains('#'))
}

fn extract_guard_expr(node: Node<'_, '_>) -> Option<String> {
    let guard = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "guard")?;
    extract_default_or_spec_value(guard, "specification")
        .or_else(|| attr_any(guard, &["value"]).map(str::to_string))
        .or_else(|| {
            guard
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "body")
                .and_then(|b| b.text())
                .map(|t| t.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            attr_any(guard, &["name"])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
}

fn extract_trigger_info(node: Node<'_, '_>) -> (Option<String>, Option<String>) {
    let Some(trig) = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "trigger")
    else {
        return (None, None);
    };
    let name = attr_any(trig, &["name"])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let event_id = collect_refs_for_child_tag(trig, "event").into_iter().next();
    (name, event_id)
}

fn extract_inline_behavior_text(node: Node<'_, '_>, tag: &str) -> Option<String> {
    let child = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)?;
    if let Some(body) = child
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "body")
        .and_then(|b| b.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(body.to_string());
    }
    attr_any(child, &["name"])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn collect_stereotype_app(node: Node<'_, '_>, out: &mut BTreeMap<String, Vec<V1StereotypeApp>>) {
    let display_name = node.tag_name().name().to_string();
    let canonical_name = display_name.to_ascii_lowercase();
    let mut base_ids = Vec::new();
    let mut tags = BTreeMap::new();
    let mut ref_tags: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for attr in node.attributes() {
        let name = attr.name();
        let ns = attr.namespace().unwrap_or("");
        let val = attr.value();
        if name.starts_with("base_") {
            if let Some(id) = extract_ref_id(val) {
                base_ids.push(id);
            }
        } else if (ns.is_empty() || !(name == "id" || name == "type")) && !name.contains(':') {
            tags.insert(name.to_string(), val.to_string());
        }
    }

    for child in node.children().filter(|c| c.is_element()) {
        let cname = child.tag_name().name();
        if cname.starts_with("base_") {
            if let Some(idref) = attr_any(child, &["xmi:idref", "idref", "href"]) {
                if let Some(id) = extract_ref_id(idref) {
                    base_ids.push(id);
                }
            }
            continue;
        }
        if let Some(idref) = attr_any(child, &["xmi:idref", "idref", "href"]) {
            if let Some(id) = extract_ref_id(idref) {
                ref_tags.entry(cname.to_string()).or_default().push(id);
                continue;
            }
        }
        if let Some(txt) = child.text() {
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                tags.insert(cname.to_string(), trimmed.to_string());
            }
        }
    }

    let app = V1StereotypeApp {
        canonical_name,
        display_name,
        tags,
        ref_tags,
    };
    for base in base_ids {
        out.entry(base).or_default().push(app.clone());
    }
}

fn parse_extension_node(ext_node: Node<'_, '_>, out: &mut BTreeMap<String, Vec<V1StereotypeApp>>) {
    // Enterprise Architect stores element stereotypes & tagged values in
    // <xmi:Extension extender="Enterprise Architect"><elements><element xmi:idref="...">
    //   <properties stereotype="block"/>
    //   <tags><tag name="id" value="REQ-1"/></tags>
    for el in ext_node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "element")
    {
        let Some(target_id) = attr_any(el, &["xmi:idref", "idref"]).and_then(extract_ref_id) else {
            continue;
        };
        let stereo_name = el
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "properties")
            .and_then(|p| attr_any(p, &["stereotype"]))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut tags = BTreeMap::new();
        if let Some(tags_node) = el
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "tags")
        {
            for tag_node in tags_node
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "tag")
            {
                if let (Some(k), Some(v)) = (
                    attr_any(tag_node, &["name"]),
                    attr_any(tag_node, &["value"]),
                ) {
                    tags.insert(k.to_string(), v.to_string());
                }
            }
        }

        if let Some(display_name) = stereo_name {
            let canonical_name = normalize_ea_stereotype(&display_name);
            out.entry(target_id).or_default().push(V1StereotypeApp {
                canonical_name,
                display_name,
                tags,
                ref_tags: BTreeMap::new(),
            });
        }
    }
}

fn normalize_ea_stereotype(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase().replace(' ', "");
    match lower.as_str() {
        "block" => "block".to_string(),
        "interfaceblock" => "interfaceblock".to_string(),
        "constraintblock" => "constraintblock".to_string(),
        "valuetype" => "valuetype".to_string(),
        "proxyport" => "proxyport".to_string(),
        "fullport" => "fullport".to_string(),
        "flowport" => "flowport".to_string(),
        "flowproperty" => "flowproperty".to_string(),
        "bindingconnector" => "bindingconnector".to_string(),
        "requirement" | "functionalrequirement" | "performancerequirement" => {
            "requirement".to_string()
        }
        "testcase" => "testcase".to_string(),
        "satisfy" => "satisfy".to_string(),
        "verify" => "verify".to_string(),
        "allocate" => "allocate".to_string(),
        "derive" | "derivereqt" => "derivereqt".to_string(),
        "refine" => "refine".to_string(),
        "trace" => "trace".to_string(),
        other => other.to_string(),
    }
}

fn merge_stereotype_app(el: &mut V1Element, app: V1StereotypeApp) {
    if let Some(existing) = el
        .stereotypes
        .iter_mut()
        .find(|s| s.canonical_name == app.canonical_name)
    {
        for (k, v) in app.tags {
            existing.tags.entry(k).or_insert(v);
        }
        for (k, v) in app.ref_tags {
            existing.ref_tags.entry(k).or_insert(v);
        }
    } else {
        el.stereotypes.push(app);
    }
}

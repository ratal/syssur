use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "export_arxml" => {
            let platform = args
                .get("platform")
                .and_then(Value::as_str)
                .and_then(syssur_autosar::ArxmlPlatform::parse_str)
                .unwrap_or(syssur_autosar::ArxmlPlatform::Classic);
            let version = args
                .get("version")
                .and_then(Value::as_str)
                .and_then(syssur_autosar::ArxmlVersion::parse_str)
                .unwrap_or(syssur_autosar::ArxmlVersion::R23_11);
            let split_by_ecu = args
                .get("split_by_ecu")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("syssur_autosar")
                .to_string();
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let opts = syssur_autosar::ArxmlExportOptions {
                platform,
                version,
                split_by_ecu,
                root_package_name: name,
            };
            match syssur_autosar::export_arxml(filtered.as_ref(), &opts) {
                Ok(res) => hybrid_ok(json!(res)),
                Err(e) => hybrid_err(e.to_string()),
            }
        }
        "generate_document" => {
            let format = args
                .get("format")
                .and_then(Value::as_str)
                .and_then(syssur_docgen::DocOutputFormat::from_str_loose)
                .unwrap_or(syssur_docgen::DocOutputFormat::Docx);
            let preset = args
                .get("preset")
                .and_then(Value::as_str)
                .and_then(syssur_docgen::DocPreset::from_id)
                .unwrap_or(syssur_docgen::DocPreset::Sdd);
            let locale = args
                .get("locale")
                .and_then(Value::as_str)
                .map(syssur_docgen::DocLocale::from_code)
                .unwrap_or(syssur_docgen::DocLocale::EnUs);

            let mut spec = if let Some(raw_spec) = args.get("spec_json").and_then(Value::as_str) {
                match syssur_docgen::DocumentSpec::from_json(raw_spec) {
                    Ok(s) => s,
                    Err(e) => return hybrid_err(e),
                }
            } else {
                syssur_docgen::DocumentSpec::from_preset(preset, "SysML v2 Model", locale)
            };

            if let Some(t) = args.get("title").and_then(Value::as_str) {
                spec.title = t.to_string();
            }
            if let Some(id) = args.get("doc_id").and_then(Value::as_str) {
                spec.doc_id = id.to_string();
            }
            if let Some(v) = args.get("version").and_then(Value::as_str) {
                spec.version = v.to_string();
            }
            if let Some(a) = args.get("author").and_then(Value::as_str) {
                spec.author = a.to_string();
            }
            if let Some(arr) = args.get("packages").and_then(Value::as_array) {
                spec.scope.packages = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }

            let resolve_p = |raw: &str| -> PathBuf {
                let p = PathBuf::from(raw);
                if p.is_absolute() {
                    p
                } else if let Some(root) = workspace_root_from_source(&session.source) {
                    root.join(p)
                } else {
                    p
                }
            };
            let docx_template = match args.get("template_path").and_then(Value::as_str) {
                Some(tp) => match std::fs::read(resolve_p(tp)) {
                    Ok(b) => Some(b),
                    Err(e) => return hybrid_err(format!("Failed to read template_path: {e}")),
                },
                None => None,
            };
            let logo_png = match args.get("logo_path").and_then(Value::as_str) {
                Some(lp) => match std::fs::read(resolve_p(lp)) {
                    Ok(b) => Some(b),
                    Err(e) => return hybrid_err(format!("Failed to read logo_path: {e}")),
                },
                None => None,
            };

            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let assets = syssur_docgen::GenerateAssets {
                logo_png,
                docx_template,
                cjk_font_bytes: None,
            };
            let generated =
                match syssur_docgen::generate_document(filtered.as_ref(), &spec, format, &assets) {
                    Ok(g) => g,
                    Err(e) => return hybrid_err(e.to_string()),
                };

            if let Some(op) = args.get("out_path").and_then(Value::as_str) {
                let dest = resolve_p(op);
                if let Some(parent) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        return hybrid_err(format!(
                            "Failed to create output directory {}: {e}",
                            parent.display()
                        ));
                    }
                }
                if let Err(e) = std::fs::write(&dest, &generated.bytes) {
                    return hybrid_err(format!("Failed to write {}: {e}", dest.display()));
                }
                hybrid_ok(json!({
                    "written_to": dest.display().to_string(),
                    "format": generated.format.extension(),
                    "bytes": generated.bytes.len(),
                    "outline": generated.outline,
                }))
            } else if matches!(
                format,
                syssur_docgen::DocOutputFormat::Html | syssur_docgen::DocOutputFormat::Markdown
            ) {
                hybrid_ok(json!({
                    "format": generated.format.extension(),
                    "bytes": generated.bytes.len(),
                    "content": String::from_utf8_lossy(&generated.bytes),
                    "outline": generated.outline,
                }))
            } else {
                hybrid_ok(json!({
                    "format": generated.format.extension(),
                    "mime_type": generated.format.mime_type(),
                    "bytes": generated.bytes.len(),
                    "base64": base64::engine::general_purpose::STANDARD.encode(&generated.bytes),
                    "outline": generated.outline,
                }))
            }
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}

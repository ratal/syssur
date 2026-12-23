use super::*;

pub(super) async fn call(
    _state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "generate_fmea" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::safety_analysis::generate_fmea(&session.graph);
            match fmt {
                "csv" => hybrid_ok(json!({
                    "format": "csv",
                    "rows": rep.rows.len(),
                    "content": syssur_analysis::safety_analysis::format_fmea_csv(&rep),
                })),
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "rows": rep.rows.len(),
                    "content": syssur_analysis::safety_analysis::format_fmea_markdown(&rep),
                })),
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_fta" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let mission_hours = args
                .get("mission_hours")
                .and_then(Value::as_f64)
                .unwrap_or(syssur_analysis::safety_analysis::DEFAULT_MISSION_HOURS);
            let top_filter = args.get("top_event").and_then(Value::as_str);
            let mut rep =
                syssur_analysis::safety_analysis::generate_fta(&session.graph, mission_hours);
            if let Some(q) = top_filter {
                let ql = q.to_ascii_lowercase();
                rep.trees.retain(|t| {
                    t.top_event_name.to_ascii_lowercase().contains(&ql)
                        || t.top_event_id.as_str().to_ascii_lowercase().contains(&ql)
                });
            }
            match fmt {
                "mermaid" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "mermaid": syssur_analysis::safety_analysis::format_fta_mermaid(t),
                            })
                        })
                        .collect();
                    hybrid_ok(json!({ "format": "mermaid", "trees": rendered }))
                }
                "svg" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "svg": syssur_analysis::safety_analysis::format_fta_svg(t),
                            })
                        })
                        .collect();
                    hybrid_ok(json!({ "format": "svg", "trees": rendered }))
                }
                "openpsa" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "xml": syssur_analysis::safety_analysis::format_fta_open_psa_xml(t),
                            })
                        })
                        .collect();
                    hybrid_ok(json!({ "format": "openpsa", "trees": rendered }))
                }
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_tara" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::cyber::generate_tara(&session.graph);
            match fmt {
                "csv" => hybrid_ok(json!({
                    "format": "csv",
                    "threats": rep.threats.len(),
                    "content": syssur_analysis::cyber::format_tara_csv(&rep),
                })),
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "threats": rep.threats.len(),
                    "content": syssur_analysis::cyber::format_tara_markdown(&rep),
                })),
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_attack_paths" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let target = args.get("target").and_then(Value::as_str);
            let mut rep = syssur_analysis::cyber::generate_attack_paths(&session.graph);
            if let Some(q) = target {
                let ql = q.to_ascii_lowercase();
                rep.trees.retain(|t| {
                    t.target_asset.to_ascii_lowercase().contains(&ql)
                        || t.title.to_ascii_lowercase().contains(&ql)
                });
                rep.multi_hop_paths.retain(|p| {
                    p.target_asset.to_ascii_lowercase().contains(&ql)
                        || p.entry_asset.to_ascii_lowercase().contains(&ql)
                });
            }
            match fmt {
                "mermaid" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "title": t.title,
                                "mermaid": syssur_analysis::cyber::format_attack_tree_mermaid(t),
                            })
                        })
                        .collect();
                    hybrid_ok(json!({ "format": "mermaid", "trees": rendered }))
                }
                "svg" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "title": t.title,
                                "svg": syssur_analysis::cyber::format_attack_tree_svg(t),
                            })
                        })
                        .collect();
                    hybrid_ok(json!({ "format": "svg", "trees": rendered }))
                }
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "check_iso21434" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::cyber::generate_compliance_report(&session.graph);
            match fmt {
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "compliance_pct": rep.compliance_pct,
                    "content": syssur_analysis::cyber::format_compliance_markdown(&rep),
                })),
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}

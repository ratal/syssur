use super::*;

/// Formats an FMECA report as RFC 4180 CSV.
pub fn format_fmea_csv(report: &FmeaReport) -> String {
    let mut out = String::from(
        "ID,InstancePath,Element,Type,FunctionOrAction,ASIL,FailureMode,Category,Cause,LocalEffect,SystemEffect,DetectionMechanism,S,O,D,RPN,AP,FIT,DC_Pct,ResidualFIT,RelatedHazard,Inferred\n",
    );
    for r in &report.rows {
        let dc_pct = r
            .diagnostic_coverage
            .map(|dc| format!("{:.1}", dc * 100.0))
            .unwrap_or_default();
        let cols = [
            r.id.clone(),
            r.instance_path.clone(),
            r.element_name.clone(),
            r.element_type.clone().unwrap_or_default(),
            r.function_or_action.clone(),
            r.asil
                .map_or(String::new(), |a| a.short_label().to_string()),
            r.failure_mode.clone(),
            r.category.clone().unwrap_or_default(),
            r.cause.clone().unwrap_or_default(),
            r.local_effect.clone().unwrap_or_default(),
            r.system_effect.clone().unwrap_or_default(),
            r.detection_mechanism.clone().unwrap_or_default(),
            r.severity.map_or(String::new(), |v| v.to_string()),
            r.occurrence.map_or(String::new(), |v| v.to_string()),
            r.detection.map_or(String::new(), |v| v.to_string()),
            r.rpn.map_or(String::new(), |v| v.to_string()),
            r.action_priority
                .map_or(String::new(), |ap| ap.label().to_string()),
            r.fit_rate.map_or(String::new(), |v| format!("{v:.2}")),
            dc_pct,
            r.residual_fit.map_or(String::new(), |v| format!("{v:.3}")),
            r.related_hazard.clone().unwrap_or_default(),
            if r.inferred { "yes" } else { "no" }.to_string(),
        ];
        let escaped: Vec<String> = cols.iter().map(|c| crate::csv::csv_escape(c)).collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    out
}

/// Formats an FMECA report as a GitHub-flavored Markdown table.
pub fn format_fmea_markdown(report: &FmeaReport) -> String {
    let mut out = String::from(
        "| ID | Element | Function / Action | ASIL | Failure Mode | Local Effect | System Effect | Detection | S | O | D | RPN | AP | FIT | DC | Residual FIT |\n\
         |---|---|---|---|---|---|---|---|---:|---:|---:|---:|---|---:|---:|---:|\n",
    );
    for r in &report.rows {
        let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            r.id,
            esc(&r.element_name),
            esc(&r.function_or_action),
            r.asil.map_or("—", AsilLevel::short_label),
            esc(&r.failure_mode),
            esc(r.local_effect.as_deref().unwrap_or("—")),
            esc(r.system_effect.as_deref().unwrap_or("—")),
            esc(r.detection_mechanism.as_deref().unwrap_or("—")),
            r.severity.map_or("—".to_string(), |v| v.to_string()),
            r.occurrence.map_or("—".to_string(), |v| v.to_string()),
            r.detection.map_or("—".to_string(), |v| v.to_string()),
            r.rpn.map_or("—".to_string(), |v| v.to_string()),
            r.action_priority.map_or("—", ActionPriority::label),
            r.fit_rate.map_or("—".to_string(), |v| format!("{v:.1}")),
            r.diagnostic_coverage
                .map_or("—".to_string(), |v| format!("{:.1}%", v * 100.0)),
            r.residual_fit
                .map_or("—".to_string(), |v| format!("{v:.2}")),
        ));
    }
    out
}

/// Formats a single Fault Tree as a Mermaid `flowchart TD` graph.
pub fn format_fta_mermaid(tree: &FtaTree) -> String {
    let mut out = String::from("flowchart TD\n");
    fn emit_node(node: &FtaNode, out: &mut String) {
        let safe = |s: &str| s.replace('"', "'");
        let lbl = match node.residual_fit {
            Some(f) => format!("{} ({:.2} FIT)", safe(&node.label), f),
            None => safe(&node.label),
        };
        match node.kind {
            FtaNodeKind::TopEvent => {
                out.push_str(&format!("    {}[[\"{}\"]]\n", node.id, lbl));
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                out.push_str(&format!("    {}{{\"AND: {}\"}}\n", node.id, lbl));
            }
            FtaNodeKind::Gate(FtaGateKind::Or) => {
                out.push_str(&format!("    {}((\"OR: {}\"))\n", node.id, lbl));
            }
            FtaNodeKind::BasicEvent => {
                out.push_str(&format!("    {}([\"{}\"])\n", node.id, lbl));
            }
        }
        for ch in &node.children {
            out.push_str(&format!("    {} --> {}\n", ch.id, node.id));
            emit_node(ch, out);
        }
    }
    emit_node(&tree.root, &mut out);
    out
}

/// Formats a Fault Tree as an IEC 61025 vector SVG with AND/OR gates, basic events, and PMHF summary.
pub fn format_fta_svg(tree: &FtaTree) -> String {
    struct Placed {
        id: String,
        label: String,
        kind: FtaNodeKind,
        fit: Option<f64>,
        asil: Option<AsilLevel>,
        x: f64,
        y: f64,
        parent: Option<(f64, f64)>,
    }

    const LEAF_W: f64 = 176.0;
    const LEVEL_H: f64 = 112.0;

    fn subtree_width(node: &FtaNode) -> f64 {
        if node.children.is_empty() {
            LEAF_W
        } else {
            let sum: f64 = node.children.iter().map(subtree_width).sum();
            sum.max(LEAF_W)
        }
    }

    fn place_nodes(
        node: &FtaNode,
        left: f64,
        depth: usize,
        parent_xy: Option<(f64, f64)>,
        out: &mut Vec<Placed>,
    ) {
        let w = subtree_width(node);
        let cx = left + w * 0.5;
        let cy = 86.0 + (depth as f64) * LEVEL_H;
        out.push(Placed {
            id: node.id.clone(),
            label: node.label.clone(),
            kind: node.kind,
            fit: node.residual_fit,
            asil: node.asil,
            x: cx,
            y: cy,
            parent: parent_xy,
        });
        let children_w: f64 = node.children.iter().map(subtree_width).sum();
        let mut cursor = left + (w - children_w) * 0.5;
        for ch in &node.children {
            let cw = subtree_width(ch);
            place_nodes(ch, cursor, depth + 1, Some((cx, cy)), out);
            cursor += cw;
        }
    }

    let xml_esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut placed = Vec::new();
    let total_w = subtree_width(&tree.root).max(520.0) + 80.0;
    place_nodes(&tree.root, 40.0, 0, None, &mut placed);
    let max_y = placed.iter().map(|p| p.y).fold(200.0f64, f64::max) + 96.0;

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w:.0}\" height=\"{max_y:.0}\" viewBox=\"0 0 {total_w:.0} {max_y:.0}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#0f141e\"/>\n"
    );

    let pmhf_str = tree
        .computed_pmhf_fit
        .map_or("N/A".to_string(), |v| format!("{v:.3} FIT"));
    let target_str = tree
        .pmhf_target_fit
        .map_or("N/A".to_string(), |v| format!("< {v:.0} FIT"));
    out.push_str(&format!(
        "<text x=\"24\" y=\"28\" fill=\"#e6edf3\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\">FTA: {}</text>\n\
         <text x=\"24\" y=\"48\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"11\">PMHF: {pmhf_str} | Target: {target_str} | SPF (ord 1): {} | DPF (ord 2): {} | MCS: {}</text>\n",
        xml_esc(&tree.top_event_name),
        tree.spf_count,
        tree.dpf_count,
        tree.minimal_cut_sets.len(),
    ));

    // Orthogonal routing lines
    for p in &placed {
        if let Some((px, py)) = p.parent {
            let mid_y = (py + p.y) * 0.5;
            out.push_str(&format!(
                "<path d=\"M {px:.1} {:.1} L {px:.1} {mid_y:.1} L {:.1} {mid_y:.1} L {:.1} {:.1}\" stroke=\"#566882\" stroke-width=\"1.6\" fill=\"none\"/>\n",
                py + 22.0,
                p.x,
                p.x,
                p.y - 22.0
            ));
        }
    }

    for p in &placed {
        let short_lbl: String = p.label.chars().take(28).collect();
        let border = p.asil.map_or("#4a7bbd", |a| match a {
            AsilLevel::D => "#d94338",
            AsilLevel::C => "#e88533",
            AsilLevel::B => "#d9b830",
            AsilLevel::A => "#48b068",
            AsilLevel::Qm => "#6a7b91",
        });
        match p.kind {
            FtaNodeKind::TopEvent => {
                out.push_str(&format!(
                    "<rect id=\"{}\" x=\"{:.1}\" y=\"{:.1}\" width=\"164\" height=\"42\" rx=\"6\" fill=\"#1b2536\" stroke=\"{border}\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">{}</text>\n",
                    xml_esc(&p.id),
                    p.x - 82.0,
                    p.y - 21.0,
                    p.x,
                    p.y + 4.0,
                    xml_esc(&short_lbl),
                ));
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                out.push_str(&format!(
                    "<path id=\"{}\" d=\"M {:.1} {:.1} L {:.1} {:.1} A 24 22 0 0 1 {:.1} {:.1} Z\" fill=\"#1a2b3c\" stroke=\"#58a6ff\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#79c0ff\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">AND</text>\n",
                    xml_esc(&p.id),
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x - 24.0,
                    p.y - 2.0,
                    p.x + 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 10.0,
                ));
            }
            FtaNodeKind::Gate(FtaGateKind::Or) => {
                out.push_str(&format!(
                    "<path id=\"{}\" d=\"M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Z\" fill=\"#2a1e2e\" stroke=\"#d2a8ff\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#e2c5ff\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">OR</text>\n",
                    xml_esc(&p.id),
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 10.0,
                    p.x + 24.0,
                    p.y + 20.0,
                    p.x + 22.0,
                    p.y - 10.0,
                    p.x,
                    p.y - 22.0,
                    p.x - 22.0,
                    p.y - 10.0,
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 5.0,
                ));
            }
            FtaNodeKind::BasicEvent => {
                out.push_str(&format!(
                    "<circle id=\"{}\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"20\" fill=\"#162230\" stroke=\"{border}\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#e6edf3\" font-family=\"sans-serif\" font-size=\"10\">{}</text>\n",
                    xml_esc(&p.id),
                    p.x,
                    p.y,
                    p.x,
                    p.y + 34.0,
                    xml_esc(&short_lbl),
                ));
                if let Some(fit) = p.fit {
                    out.push_str(&format!(
                        "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#8b9bb4\" font-family=\"sans-serif\" font-size=\"9\">{fit:.2} FIT</text>\n",
                        p.x,
                        p.y + 46.0,
                    ));
                }
            }
        }
    }

    out.push_str("</svg>\n");
    out
}

/// Formats a Fault Tree in Open-PSA Model Exchange Format (MEF) XML.
pub fn format_fta_open_psa_xml(tree: &FtaTree) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut gates = String::new();
    let mut basics = String::new();

    fn walk(node: &FtaNode, gates: &mut String, basics: &mut String, esc: &dyn Fn(&str) -> String) {
        match node.kind {
            FtaNodeKind::TopEvent | FtaNodeKind::Gate(_) => {
                let op = match node.kind {
                    FtaNodeKind::Gate(FtaGateKind::And) => "and",
                    _ => "or",
                };
                gates.push_str(&format!(
                    "    <define-gate name=\"{}\">\n      <label>{}</label>\n      <{op}>\n",
                    esc(&node.id),
                    esc(&node.label)
                ));
                for ch in &node.children {
                    match ch.kind {
                        FtaNodeKind::BasicEvent => {
                            gates.push_str(&format!(
                                "        <basic-event name=\"{}\"/>\n",
                                esc(&ch.id)
                            ));
                        }
                        _ => {
                            gates.push_str(&format!("        <gate name=\"{}\"/>\n", esc(&ch.id)));
                        }
                    }
                }
                gates.push_str(&format!("      </{op}>\n    </define-gate>\n"));
                for ch in &node.children {
                    walk(ch, gates, basics, esc);
                }
            }
            FtaNodeKind::BasicEvent => {
                basics.push_str(&format!(
                    "    <define-basic-event name=\"{}\">\n      <label>{}</label>\n",
                    esc(&node.id),
                    esc(&node.label)
                ));
                if let Some(prob) = node.probability {
                    basics.push_str(&format!("      <float value=\"{prob:.6e}\"/>\n"));
                }
                basics.push_str("    </define-basic-event>\n");
            }
        }
    }

    walk(&tree.root, &mut gates, &mut basics, &esc);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <opsa-mef>\n\
           <define-fault-tree name=\"{}\">\n\
         {gates}{basics}\
           </define-fault-tree>\n\
         </opsa-mef>\n",
        esc(&tree.top_event_id.as_str().replace("::", "_"))
    )
}

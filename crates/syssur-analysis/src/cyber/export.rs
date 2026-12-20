use super::*;

/// Formats TARA threats as RFC 4180 CSV.
pub fn format_tara_csv(report: &TaraReport) -> String {
    let mut out = String::from(
        "ID,Threat,Asset,STRIDE,UNECE_R155,CWE,Safety,Financial,Operational,Privacy,OverallImpact,AttackPotential,Feasibility,RiskValue,ResidualRisk,CAL,Treatment,Controls,CyberGoal,SafetyASIL,Inferred\n",
    );
    for t in &report.threats {
        let cols = [
            t.id.clone(),
            t.name.clone(),
            t.target_asset.clone(),
            t.stride.label().to_string(),
            t.unece_r155.map_or(String::new(), |u| u.code().to_string()),
            t.cwe_id.clone().unwrap_or_default(),
            t.impact.safety.label().to_string(),
            t.impact.financial.label().to_string(),
            t.impact.operational.label().to_string(),
            t.impact.privacy.label().to_string(),
            t.overall_impact.label().to_string(),
            t.attack_potential.map_or(String::new(), |a| a.to_string()),
            t.feasibility.label().to_string(),
            t.risk_value.to_string(),
            t.residual_risk.to_string(),
            t.cal.label().to_string(),
            t.treatment
                .map_or(String::new(), |tr| tr.label().to_string()),
            t.controls.join("; "),
            t.cyber_goal.clone().unwrap_or_default(),
            t.safety_asil
                .map_or(String::new(), |a| a.short_label().to_string()),
            if t.inferred { "yes" } else { "no" }.to_string(),
        ];
        let esc: Vec<String> = cols.iter().map(|c| crate::csv::csv_escape(c)).collect();
        out.push_str(&esc.join(","));
        out.push('\n');
    }
    out
}

/// Formats TARA matrix as Markdown table.
pub fn format_tara_markdown(report: &TaraReport) -> String {
    let mut out = String::from(
        "| ID | Threat | Asset | STRIDE | R155 | CWE | S/F/O/P | AP | Feasibility | Risk | Res. Risk | CAL | Treatment | Controls |\n\
         |---|---|---|---|---|---|---|---:|---|---:|---:|---|---|---|\n",
    );
    let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
    for t in &report.threats {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            t.id,
            esc(&t.name),
            esc(&t.target_asset),
            t.stride.short_code(),
            t.unece_r155.map_or("—", |u| u.code()),
            t.cwe_id.as_deref().unwrap_or("—"),
            t.impact.compact_label(),
            t.attack_potential
                .map_or("—".to_string(), |a| a.to_string()),
            t.feasibility.label(),
            t.risk_value,
            t.residual_risk,
            t.cal.label(),
            t.treatment.map_or("—", |tr| tr.label()),
            if t.controls.is_empty() {
                "—".to_string()
            } else {
                esc(&t.controls.join(", "))
            }
        ));
    }
    out
}

/// Formats one Attack Tree as Mermaid `flowchart TD`.
pub fn format_attack_tree_mermaid(tree: &AttackTree) -> String {
    let mut out = String::from("flowchart TD\n");
    fn walk(n: &AttackTreeNode, out: &mut String) {
        let safe = |s: &str| s.replace('"', "'");
        let suffix = match (&n.cwe_id, n.feasibility) {
            (Some(c), Some(f)) => format!(" [{c} · {}]", f.label()),
            (Some(c), None) => format!(" [{c}]"),
            (None, Some(f)) => format!(" [{}]", f.label()),
            (None, None) => String::new(),
        };
        match n.kind {
            AttackTreeNodeKind::Goal => {
                out.push_str(&format!("    {}[[\"{}{suffix}\"]]\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => {
                out.push_str(&format!("    {}{{\"{} (AND)\"}}\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) => {
                out.push_str(&format!("    {}((\"{} (OR)\"))\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Step => {
                out.push_str(&format!("    {}(\"{}{suffix}\")\n", n.id, safe(&n.label)));
            }
        }
        for ch in &n.children {
            out.push_str(&format!("    {} --> {}\n", ch.id, n.id));
            walk(ch, out);
        }
    }
    walk(&tree.root, &mut out);
    out
}

/// Formats one Attack Tree as a vector SVG diagram.
pub fn format_attack_tree_svg(tree: &AttackTree) -> String {
    struct Placed<'a> {
        node: &'a AttackTreeNode,
        x: f64,
        y: f64,
        parent: Option<(f64, f64)>,
    }
    const LEAF_W: f64 = 186.0;
    const LEVEL_H: f64 = 108.0;

    fn sub_w(n: &AttackTreeNode) -> f64 {
        if n.children.is_empty() {
            LEAF_W
        } else {
            n.children.iter().map(sub_w).sum::<f64>().max(LEAF_W)
        }
    }

    fn place<'a>(
        n: &'a AttackTreeNode,
        left: f64,
        depth: usize,
        parent: Option<(f64, f64)>,
        out: &mut Vec<Placed<'a>>,
    ) {
        let w = sub_w(n);
        let cx = left + w * 0.5;
        let cy = 84.0 + (depth as f64) * LEVEL_H;
        out.push(Placed {
            node: n,
            x: cx,
            y: cy,
            parent,
        });
        let cw_sum: f64 = n.children.iter().map(sub_w).sum();
        let mut cursor = left + (w - cw_sum) * 0.5;
        for ch in &n.children {
            let cw = sub_w(ch);
            place(ch, cursor, depth + 1, Some((cx, cy)), out);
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
    let total_w = sub_w(&tree.root).max(520.0) + 80.0;
    place(&tree.root, 40.0, 0, None, &mut placed);
    let max_y = placed.iter().map(|p| p.y).fold(200.0f64, f64::max) + 90.0;

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w:.0}\" height=\"{max_y:.0}\" viewBox=\"0 0 {total_w:.0} {max_y:.0}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#0f141e\"/>\n\
         <text x=\"24\" y=\"28\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\">Attack Tree: {}</text>\n\
         <text x=\"24\" y=\"48\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"11\">Target: {} | Overall Feasibility: {} | Steps: {} | Unmitigated: {}</text>\n",
        xml_esc(&tree.title),
        xml_esc(&tree.target_asset),
        tree.overall_feasibility.label(),
        tree.step_count,
        tree.unmitigated_steps,
    );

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
        let lbl: String = p.node.label.chars().take(26).collect();
        let stroke = match p.node.kind {
            AttackTreeNodeKind::Goal => "#e8544c",
            AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => "#58a6ff",
            AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) => "#d2a8ff",
            AttackTreeNodeKind::Step => {
                if p.node.mitigated_by.is_some() {
                    "#48b068"
                } else {
                    "#e89e34"
                }
            }
        };
        out.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"168\" height=\"44\" rx=\"6\" fill=\"#1b2536\" stroke=\"{stroke}\" stroke-width=\"2\"/>\n\
             <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"10.5\" font-weight=\"bold\">{}</text>\n",
            p.x - 84.0,
            p.y - 22.0,
            p.x,
            p.y - 3.0,
            xml_esc(&lbl),
        ));
        let sub = match (&p.node.cwe_id, p.node.feasibility, &p.node.mitigated_by) {
            (Some(c), _, Some(m)) => format!("{c} · Mitigated: {m}"),
            (Some(c), Some(f), None) => format!("{c} · {}", f.label()),
            (None, Some(f), _) => f.label().to_string(),
            _ => String::new(),
        };
        if !sub.is_empty() {
            let s_short: String = sub.chars().take(28).collect();
            out.push_str(&format!(
                "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"9\">{}</text>\n",
                p.x,
                p.y + 13.0,
                xml_esc(&s_short),
            ));
        }
    }

    out.push_str("</svg>\n");
    out
}

/// Formats UNECE R155 / ISO 21434 compliance summary as Markdown.
pub fn format_compliance_markdown(rep: &Iso21434ComplianceReport) -> String {
    let mut out = format!(
        "## ISO/SAE 21434 & UNECE R155 Compliance Summary\n\n\
         - **UNECE R155 Categories Addressed:** {}/7 ({} mitigated)\n\
         - **Compliance Score:** {}%\n\
         - **Findings:** {}\n\n\
         | Code | UNECE R155 Annex 5 Category | Threats | Mitigated | Max Risk | Status |\n\
         |---|---|---:|---:|---:|---|\n",
        rep.categories_addressed,
        rep.categories_mitigated,
        rep.compliance_pct,
        rep.findings.len(),
    );
    for c in &rep.unece_coverage {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            c.code, c.title, c.threat_count, c.mitigated_count, c.max_risk, c.status
        ));
    }
    if !rep.findings.is_empty() {
        out.push_str("\n### Normative Findings\n\n");
        for f in &rep.findings {
            out.push_str(&format!(
                "- **[{}] `{}`:** {}\n",
                f.severity, f.rule, f.message
            ));
        }
    }
    out
}

use super::*;

/// Returns `true` when any file in the workspace imports `AutomotiveSafety` / `ISO26262`
/// or uses ISO 26262 safety stereotypes/annotations.
pub fn workspace_uses_iso26262(graph: &DefinitionGraph) -> bool {
    if graph.packages.values().any(|p| {
        !p.is_library
            && p.import_entries.iter().any(|imp| {
                imp.target.contains("AutomotiveSafety") || imp.target.contains("ISO26262")
            })
    }) {
        return true;
    }
    if graph
        .generic_elements
        .values()
        .any(|e| is_hazardous_event(graph, e))
    {
        return true;
    }
    if graph
        .requirements
        .values()
        .any(|r| is_safety_goal(graph, r) || is_fsr(graph, r) || is_tsr(graph, r))
    {
        return true;
    }
    graph.metadata_annotations.iter().any(|a| {
        let s = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        s.eq_ignore_ascii_case("Asil") || s.eq_ignore_ascii_case("AsilDecomposition")
    })
}

/// Runs normative ISO 26262 functional safety lint checks over a parsed workspace graph.
pub fn run_iso26262_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !workspace_uses_iso26262(graph) {
        return Vec::new();
    }
    let mut diags = Vec::new();
    let rows = extract_hara_rows(graph);

    for row in &rows {
        if let (Some(decl), Some(comp)) = (row.declared_asil, row.computed_asil) {
            if decl != comp {
                let s = row.severity.map(Severity::label).unwrap_or("?");
                let e = row.exposure.map(Exposure::label).unwrap_or("?");
                let c = row
                    .controllability
                    .map(Controllability::label)
                    .unwrap_or("?");
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "ISO 26262-3 ASIL mismatch on HazardousEvent `{}`: ({s}, {e}, {c}) computes {} (declared {})",
                        row.event_name,
                        comp.short_label(),
                        decl.short_label()
                    ),
                    span: row.span.clone(),
                    rule: Some("iso26262-asil-mismatch".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }

        if row.effective_asil().is_some_and(|lvl| lvl != AsilLevel::Qm)
            && row.safety_goal_id.is_none()
        {
            let eff = row
                .effective_asil()
                .map(AsilLevel::short_label)
                .unwrap_or("ASIL");
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 26262-3: HazardousEvent `{}` ({eff}) has no linked SafetyGoal (mitigatedHazard or trace link)",
                    row.event_name
                ),
                span: row.span.clone(),
                rule: Some("iso26262-missing-safety-goal".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for req in graph.requirements.values() {
        if !is_safety_goal(graph, req) {
            continue;
        }
        let lvl = req_attr_value(req, "asil")
            .and_then(|v| AsilLevel::parse_str(&v))
            .or_else(|| asil_from_annotations(graph, &req.id));
        if lvl.is_none_or(|l| l == AsilLevel::Qm) {
            continue;
        }
        let missing_ftti = req_attr_value(req, "ftti").is_none();
        let missing_safe = req_attr_value(req, "safeState").is_none();
        if missing_ftti || missing_safe {
            let mut missing = Vec::new();
            if missing_ftti {
                missing.push("ftti");
            }
            if missing_safe {
                missing.push("safeState");
            }
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 26262-3: SafetyGoal `{}` ({}) is missing {}",
                    req.name,
                    lvl.unwrap().short_label(),
                    missing.join(" and ")
                ),
                span: req.span.clone(),
                rule: Some("iso26262-safety-goal-incomplete".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for ann in &graph.metadata_annotations {
        let elem_id = &ann.target;
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AsilDecomposition") {
            continue;
        }
        let orig = ann
            .properties
            .get("original")
            .and_then(|s| AsilLevel::parse_str(s));
        let part_a = ann
            .properties
            .get("partA")
            .and_then(|s| AsilLevel::parse_str(s));
        let part_b = ann
            .properties
            .get("partB")
            .and_then(|s| AsilLevel::parse_str(s));
        let independent = ann
            .properties
            .get("independent")
            .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));
        if !independent {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: format!(
                    "ISO 26262-9 ASIL decomposition on `{}` requires sufficient independence (`independent = true`)",
                    elem_id.short_name()
                ),
                span: ann.span.clone(),
                rule: Some("iso26262-invalid-decomposition".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        } else if let (Some(o), Some(a), Some(b)) = (orig, part_a, part_b) {
            if !is_valid_asil_decomposition(o, a, b) {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "ISO 26262-9 invalid ASIL decomposition on `{}`: {} cannot decompose to {} + {}",
                        elem_id.short_name(),
                        o.short_label(),
                        a.short_label(),
                        b.short_label()
                    ),
                    span: ann.span.clone(),
                    rule: Some("iso26262-invalid-decomposition".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

/// Formats the HARA table as GitHub-flavored Markdown.
pub fn format_hara_markdown(rows: &[HaraRow]) -> String {
    let mut out = String::from(
        "| Event | Malfunctioning Behavior | Operational Situation | S | E | C | ASIL | Safety Goal | FTTI | Safe State | FSR / TSR |\n\
         |---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for r in rows {
        let mut reqs = Vec::new();
        reqs.extend(r.derived_fsrs.iter().cloned());
        reqs.extend(r.derived_tsrs.iter().cloned());
        let asil = match (r.computed_asil, r.declared_asil) {
            (Some(c), Some(d)) if c != d => {
                format!("{} (decl: {})", c.short_label(), d.short_label())
            }
            (Some(c), _) => c.short_label().to_string(),
            (None, Some(d)) => d.short_label().to_string(),
            (None, None) => "—".to_string(),
        };
        let event_lbl = match &r.event_short_id {
            Some(sid) => format!("[{sid}] {}", r.event_name),
            None => r.event_name.clone(),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            event_lbl.replace('|', "\\|"),
            r.malfunction.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.situation.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.severity.map_or("—", Severity::label),
            r.exposure.map_or("—", Exposure::label),
            r.controllability.map_or("—", Controllability::label),
            asil.replace('|', "\\|"),
            r.safety_goal_name
                .as_deref()
                .unwrap_or("—")
                .replace('|', "\\|"),
            r.ftti.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.safe_state.as_deref().unwrap_or("—").replace('|', "\\|"),
            if reqs.is_empty() {
                "—".to_string()
            } else {
                reqs.join(", ").replace('|', "\\|")
            },
        ));
    }
    out
}

/// Formats the HARA table as RFC-4180 CSV.
pub fn format_hara_csv(rows: &[HaraRow]) -> String {
    let mut out = String::from(
        "Event,MalfunctioningBehavior,OperationalSituation,Severity,Exposure,Controllability,ComputedASIL,DeclaredASIL,SafetyGoal,FTTI,SafeState,FSR_TSR\n",
    );
    for r in rows {
        let mut reqs = Vec::new();
        reqs.extend(r.derived_fsrs.iter().cloned());
        reqs.extend(r.derived_tsrs.iter().cloned());
        let event_lbl = match &r.event_short_id {
            Some(sid) => format!("[{sid}] {}", r.event_name),
            None => r.event_name.clone(),
        };
        let fields = [
            crate::csv::csv_escape(&event_lbl),
            crate::csv::csv_escape(r.malfunction.as_deref().unwrap_or("")),
            crate::csv::csv_escape(r.situation.as_deref().unwrap_or("")),
            crate::csv::csv_escape(r.severity.map_or("", Severity::label)),
            crate::csv::csv_escape(r.exposure.map_or("", Exposure::label)),
            crate::csv::csv_escape(r.controllability.map_or("", Controllability::label)),
            crate::csv::csv_escape(r.computed_asil.map_or("", AsilLevel::short_label)),
            crate::csv::csv_escape(r.declared_asil.map_or("", AsilLevel::short_label)),
            crate::csv::csv_escape(r.safety_goal_name.as_deref().unwrap_or("")),
            crate::csv::csv_escape(r.ftti.as_deref().unwrap_or("")),
            crate::csv::csv_escape(r.safe_state.as_deref().unwrap_or("")),
            crate::csv::csv_escape(&reqs.join("; ")),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

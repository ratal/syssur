use super::*;

// ---------------------------------------------------------------------------
// Exports (CSV & Markdown)
// ---------------------------------------------------------------------------

pub fn format_req_analysis_csv(report: &RequirementsEngineeringReport) -> String {
    let mut out = String::from(
        "Requirement,ShortId,IdStatus,SuggestedId,QualityScore,GlossaryTerms,Findings,SuggestedConstraint\n",
    );
    for it in &report.items {
        let findings: Vec<String> = it
            .findings
            .iter()
            .map(|f| format!("{}: {}", f.kind.label(), f.message))
            .collect();
        let sug = it
            .suggestions
            .first()
            .map(|s| s.sysml_snippet.replace('\n', " "))
            .unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            crate::csv::csv_escape(&it.name),
            crate::csv::csv_escape(it.short_id.as_deref().unwrap_or("")),
            it.id_status.label(),
            crate::csv::csv_escape(it.suggested_id.as_deref().unwrap_or("")),
            it.quality_score,
            crate::csv::csv_escape(&it.matched_glossary_terms.join("; ")),
            crate::csv::csv_escape(&findings.join(" | ")),
            crate::csv::csv_escape(&sug),
        ));
    }
    out
}

pub fn format_req_analysis_markdown(report: &RequirementsEngineeringReport) -> String {
    let mut out = format!(
        "### Requirements Engineering & Glossary Analysis\n\n\
         - **Requirements:** {}\n\
         - **Duplicate IDs:** {}\n\
         - **Missing IDs:** {}\n\
         - **Average Quality Score:** {}/100\n\
         - **Formalizable Requirements:** {}\n\
         - **Glossary Entries:** {}\n\n\
         | ID | Status | Requirement | Quality | Glossary Terms | Suggested Constraint |\n\
         |---|---|---|---|---|---|\n",
        report.items.len(),
        report.duplicate_id_count,
        report.missing_id_count,
        report.avg_quality_score,
        report.formalizable_count,
        report.glossary.len(),
    );
    for it in &report.items {
        let terms = if it.matched_glossary_terms.is_empty() {
            "—".to_string()
        } else {
            it.matched_glossary_terms.join(", ")
        };
        let sug = it
            .suggestions
            .first()
            .map(|s| format!("`{}`", s.sysml_snippet.replace('\n', " ")))
            .unwrap_or_else(|| "—".to_string());
        out.push_str(&format!(
            "| {} | {} | {} | {}/100 | {} | {} |\n",
            it.short_id.as_deref().unwrap_or("—").replace('|', "\\|"),
            it.id_status.label(),
            it.name.replace('|', "\\|"),
            it.quality_score,
            terms.replace('|', "\\|"),
            sug.replace('|', "\\|"),
        ));
    }
    out
}

use super::*;

/// Runs normative ISO/SAE 21434 cybersecurity lint rules over the parsed workspace graph.
pub fn run_iso21434_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !workspace_uses_iso21434(graph) {
        return Vec::new();
    }
    let tara = generate_tara(graph);
    let mut diags = Vec::new();

    for th in &tara.threats {
        if th.inferred {
            continue;
        }
        if th.risk_value >= 4
            && !matches!(
                th.treatment,
                Some(RiskTreatment::Retain | RiskTreatment::Share)
            )
            && th.controls.is_empty()
            && th.cyber_goal.is_none()
        {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: format!(
                    "ISO 21434 Clause 15: High-risk threat `{}` (Risk {}/5 on `{}`) has no mitigating @CyberControl or CybersecurityGoal",
                    th.name, th.risk_value, th.target_asset
                ),
                span: th.span.clone(),
                rule: Some("iso21434-unmitigated-high-risk".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
        if th.treatment.is_none() {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 21434 §15.8: Threat `{}` is missing a risk treatment decision (Avoid/Reduce/Share/Retain)",
                    th.name
                ),
                span: th.span.clone(),
                rule: Some("iso21434-missing-treatment".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
        if th.unece_r155.is_none() && th.cwe_id.is_none() {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 21434 / UNECE R155: Threat `{}` lacks both UNECE R155 Annex 5 category and MITRE CWE identifier",
                    th.name
                ),
                span: th.span.clone(),
                rule: Some("iso21434-missing-cwe-or-r155".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for asset in &tara.assets {
        if asset.linked_safety_asil.is_some_and(|a| a >= AsilLevel::B) {
            let asset_threats: Vec<&ThreatScenarioRow> = tara
                .threats
                .iter()
                .filter(|t| {
                    !t.inferred
                        && (t.target_asset.eq_ignore_ascii_case(&asset.name)
                            || t.element_id == asset.element_id)
                })
                .collect();
            if !asset_threats.is_empty()
                && asset_threats
                    .iter()
                    .all(|t| t.impact.safety == ImpactLevel::Negligible)
            {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Warning,
                    message: format!(
                        "ISO 21434 / ISO 26262 bridge: Safety-critical asset `{}` ({}) has cybersecurity threats with Negligible safety impact",
                        asset.name,
                        asset.linked_safety_asil.unwrap().short_label()
                    ),
                    span: Span::default(),
                    rule: Some("iso21434-unlinked-safety-damage".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

/// Builds the combined UNECE R155 Annex 5 coverage + ISO 21434 compliance report.
pub fn generate_compliance_report(graph: &DefinitionGraph) -> Iso21434ComplianceReport {
    let uses = workspace_uses_iso21434(graph);
    let tara = generate_tara(graph);
    let lint_diags = run_iso21434_lint(graph);

    let mut unece_coverage = Vec::new();
    let mut categories_addressed = 0usize;
    let mut categories_mitigated = 0usize;

    for cat in UneceR155Category::ALL {
        let matching: Vec<&ThreatScenarioRow> = tara
            .threats
            .iter()
            .filter(|t| t.unece_r155 == Some(cat))
            .collect();
        let threat_count = matching.len();
        let mitigated_count = matching
            .iter()
            .filter(|t| {
                !t.controls.is_empty()
                    || t.cyber_goal.is_some()
                    || matches!(
                        t.treatment,
                        Some(RiskTreatment::Retain | RiskTreatment::Share)
                    )
            })
            .count();
        let max_risk = matching.iter().map(|t| t.risk_value).max().unwrap_or(0);
        let status = if threat_count == 0 {
            "Not Addressed"
        } else if mitigated_count == threat_count {
            "Mitigated"
        } else {
            "Exposed"
        };
        if threat_count > 0 {
            categories_addressed += 1;
        }
        if threat_count > 0 && mitigated_count == threat_count {
            categories_mitigated += 1;
        }
        unece_coverage.push(UneceR155CoverageRow {
            category: cat,
            code: cat.code().to_string(),
            title: cat.title().to_string(),
            threat_count,
            mitigated_count,
            max_risk,
            status: status.to_string(),
        });
    }

    let compliance_pct = if tara.threats.is_empty() {
        0
    } else {
        let error_penalty = lint_diags
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
            .count()
            * 20;
        let warn_penalty = lint_diags
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Warning))
            .count()
            * 5;
        let base = ((categories_addressed * 100) / UneceR155Category::ALL.len()).min(100);
        base.saturating_sub(error_penalty + warn_penalty) as u8
    };

    let findings = lint_diags
        .into_iter()
        .map(|d| Iso21434Finding {
            rule: d.rule.unwrap_or_else(|| "iso21434".to_string()),
            severity: format!("{:?}", d.severity),
            message: d.message,
            element_id: None,
            file: d.span.file,
            line: d.span.start,
        })
        .collect();

    Iso21434ComplianceReport {
        uses_iso21434: uses,
        unece_coverage,
        categories_addressed,
        categories_mitigated,
        compliance_pct,
        findings,
    }
}

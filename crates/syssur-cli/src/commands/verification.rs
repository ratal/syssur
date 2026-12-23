use crate::cli_args::{Command, ReportFormat, SimpleFormat};
use crate::commands::reports::{print_lint_human, print_trace_human, print_verify_human};
use crate::commands::{print_json, CommandError, CommandOutcome, CommandResult};
use serde_json::json;
use syssur_cli::analysis::{
    impact_analysis, lint_report, to_sarif, traceability_report, verify_report,
};
use syssur_cli::policy::LocalPolicy;
use syssur_cli::workspace::WorkspaceSession;

struct CheckOptions {
    format: ReportFormat,
    deny_warnings: bool,
    min_satisfy_coverage: Option<f64>,
    min_verify_coverage: Option<f64>,
    strict: bool,
}

pub(crate) fn is_family(command: &Command) -> bool {
    matches!(
        command,
        Command::Lint { .. }
            | Command::Trace { .. }
            | Command::Verify { .. }
            | Command::Check { .. }
            | Command::Impact { .. }
            | Command::Safety { .. }
            | Command::Cyber { .. }
            | Command::Mbple { .. }
            | Command::Suspect { .. }
            | Command::Req { .. }
            | Command::Sim { .. }
    )
}

pub(crate) async fn run(
    session: &mut WorkspaceSession,
    policy: &LocalPolicy,
    command: Command,
) -> CommandResult {
    match command {
        Command::Lint {
            format,
            deny_warnings,
        } => run_lint(session, policy, format, deny_warnings),
        Command::Trace {
            format,
            kind,
            min_satisfy_coverage,
            min_verify_coverage,
        } => run_trace(
            session,
            policy,
            format,
            kind,
            min_satisfy_coverage,
            min_verify_coverage,
        ),
        Command::Verify {
            format,
            strict,
            solve,
        } => run_verify(session, policy, format, strict, solve),
        Command::Check {
            format,
            deny_warnings,
            min_satisfy_coverage,
            min_verify_coverage,
            strict,
        } => run_check(
            session,
            policy,
            CheckOptions {
                format,
                deny_warnings,
                min_satisfy_coverage,
                min_verify_coverage,
                strict,
            },
        ),
        Command::Impact {
            target,
            depth,
            format,
        } => run_impact(session, policy, target, depth, format),
        Command::Safety { action } => run_safety(session, action),
        Command::Cyber { action } => run_cyber(session, action),
        Command::Mbple { action } => Ok(CommandOutcome::from_exit_code(
            super::analysis_cmds::run_mbple_command(&session.graph, action),
        )),
        Command::Suspect { action } => Ok(CommandOutcome::from_exit_code(
            super::analysis_cmds::run_suspect_command(session, action).await,
        )),
        Command::Req { action } => Ok(CommandOutcome::from_exit_code(
            super::analysis_cmds::run_req_command(session, action).await,
        )),
        Command::Sim { action } => Ok(CommandOutcome::from_exit_code(
            super::analysis_cmds::run_sim_command(&session.graph, action),
        )),
        _ => unreachable!("non-verification command passed to verification handler"),
    }
}

fn run_lint(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    format: ReportFormat,
    deny_warnings: bool,
) -> CommandResult {
    let report = lint_report(&session.files, &session.graph, policy, deny_warnings);
    match format {
        ReportFormat::Human => print_lint_human(&report),
        ReportFormat::Json => print_json(&report)?,
        ReportFormat::Sarif => print_json(&to_sarif(Some(&report), None, None))?,
    }
    Ok(CommandOutcome::passed(report.passed))
}

fn run_trace(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    format: ReportFormat,
    kind: Option<String>,
    min_satisfy_coverage: Option<f64>,
    min_verify_coverage: Option<f64>,
) -> CommandResult {
    let report = traceability_report(
        &session.graph,
        policy,
        kind.as_deref(),
        min_satisfy_coverage,
        min_verify_coverage,
    );
    match format {
        ReportFormat::Human => print_trace_human(&report),
        ReportFormat::Json => print_json(&report)?,
        ReportFormat::Sarif => print_json(&to_sarif(None, None, Some(&report)))?,
    }
    Ok(CommandOutcome::passed(report.passed))
}

fn run_verify(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    format: ReportFormat,
    strict: bool,
    solve: bool,
) -> CommandResult {
    let report = verify_report(&session.files, &session.graph, policy, strict);
    let solver = solve.then(|| {
        syssur_analysis::eval::verify_workspace_with_solver(
            &session.files,
            &session.external_libraries,
            true,
        )
    });
    let solver_passed = solver.as_ref().is_none_or(|result| {
        result.violated == 0
            && (!strict || result.undecided == 0)
            && result
                .asil_decompositions
                .iter()
                .all(|decomposition| decomposition.overall_valid)
    });
    let passed = report.passed && solver_passed;

    match format {
        ReportFormat::Human => {
            print_verify_human(&report);
            if let Some(result) = solver.as_ref() {
                print_solver_human(result);
            }
        }
        ReportFormat::Json => {
            if let Some(result) = solver.as_ref() {
                print_json(&json!({
                    "passed": passed,
                    "verify": report,
                    "solver": result,
                }))?;
            } else {
                print_json(&report)?;
            }
        }
        ReportFormat::Sarif => print_json(&to_sarif(None, Some(&report), None))?,
    }
    Ok(CommandOutcome::passed(passed))
}

fn print_solver_human(result: &syssur_analysis::eval::SmtVerifyResponse) {
    println!(
        "Solver ({}): satisfied={} violated={} undecided={}",
        result.engine, result.satisfied, result.violated, result.undecided
    );
    for constraint in &result.constraints {
        println!(
            "  [{}] {} ({}): eval={}{}{}",
            constraint.file,
            constraint.name,
            constraint.element_type,
            constraint.eval_status,
            constraint
                .propagate_status
                .as_deref()
                .map(|status| format!(", propagate={status}"))
                .unwrap_or_default(),
            constraint
                .smt_status
                .as_deref()
                .map(|status| format!(", smt={status}"))
                .unwrap_or_default(),
        );
        if !constraint.witnesses.is_empty() {
            let witness: Vec<String> = constraint
                .witnesses
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            println!("    witness: {}", witness.join(", "));
        }
    }
    if !result.narrowed_ranges.is_empty() {
        println!("  Narrowed feature domains:");
        for range in &result.narrowed_ranges {
            println!("    {}: {}", range.feature, range.range);
        }
    }
    if !result.asil_decompositions.is_empty() {
        println!(
            "  ISO 26262-9 ASIL decompositions ({}):",
            result.asil_decompositions.len()
        );
        for decomposition in &result.asil_decompositions {
            let badge = if decomposition.overall_valid {
                "PASS"
            } else {
                "FAIL"
            };
            println!(
                "    [{badge}] {} ({}) — {} [algebraic: {}, FFI: {}]",
                decomposition.source_element,
                decomposition.kind,
                decomposition.formula,
                decomposition.algebraic_status,
                if decomposition.independence.verified {
                    "verified"
                } else {
                    "violated"
                }
            );
            if !decomposition.witnesses.is_empty() {
                let witness: Vec<String> = decomposition
                    .witnesses
                    .iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect();
                println!("      witness: {}", witness.join(", "));
            }
            for finding in &decomposition.independence.findings {
                println!("      ffi finding: {finding}");
            }
            for justification in &decomposition.independence.ffi_justifications {
                println!("      ffi ok: {justification}");
            }
        }
    }
}

fn run_check(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    options: CheckOptions,
) -> CommandResult {
    let CheckOptions {
        format,
        deny_warnings,
        min_satisfy_coverage,
        min_verify_coverage,
        strict,
    } = options;
    let lint = lint_report(&session.files, &session.graph, policy, deny_warnings);
    let trace = traceability_report(
        &session.graph,
        policy,
        None,
        min_satisfy_coverage,
        min_verify_coverage,
    );
    let verify = verify_report(&session.files, &session.graph, policy, strict);
    let passed = lint.passed && trace.passed && verify.passed;

    match format {
        ReportFormat::Human => {
            print_lint_human(&lint);
            print_trace_human(&trace);
            print_verify_human(&verify);
        }
        ReportFormat::Json => print_json(&json!({
            "passed": passed,
            "lint": lint,
            "trace": trace,
            "verify": verify,
        }))?,
        ReportFormat::Sarif => print_json(&to_sarif(Some(&lint), Some(&verify), Some(&trace)))?,
    }
    Ok(CommandOutcome::passed(passed))
}

fn run_impact(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    target: String,
    depth: usize,
    format: SimpleFormat,
) -> CommandResult {
    let report =
        impact_analysis(&session.graph, policy, &target, depth).map_err(CommandError::plain)?;
    match format {
        SimpleFormat::Human => {
            println!(
                "Impact root: {} (depth <= {})",
                report.root, report.max_depth
            );
            println!("  Upstream: {}", report.upstream.join(", "));
            println!("  Downstream: {}", report.downstream.join(", "));
            if !report.affected_requirements.is_empty() {
                println!(
                    "  Affected requirements: {}",
                    report.affected_requirements.join(", ")
                );
            }
            if !report.affected_views.is_empty() {
                println!("  Affected views: {}", report.affected_views.join(", "));
            }
        }
        SimpleFormat::Json => print_json(&report)?,
    }
    Ok(CommandOutcome::SUCCESS)
}

fn run_safety(
    session: &WorkspaceSession,
    action: crate::cli_args::SafetySubcommand,
) -> CommandResult {
    use crate::cli_args::{FmeaFormat, FtaFormat, SafetySubcommand};
    match action {
        SafetySubcommand::Fmea { format } => {
            let report = syssur_analysis::safety_analysis::generate_fmea(&session.graph);
            match format {
                FmeaFormat::Json => print_json(&report)?,
                FmeaFormat::Csv => print!(
                    "{}",
                    syssur_analysis::safety_analysis::format_fmea_csv(&report)
                ),
                FmeaFormat::Markdown => print!(
                    "{}",
                    syssur_analysis::safety_analysis::format_fmea_markdown(&report)
                ),
                FmeaFormat::Human => print_fmea_human(&report),
            }
        }
        SafetySubcommand::Fta {
            format,
            mission_hours,
            top_event,
        } => {
            let mut report =
                syssur_analysis::safety_analysis::generate_fta(&session.graph, mission_hours);
            if let Some(query) = top_event {
                let query = query.to_ascii_lowercase();
                report.trees.retain(|tree| {
                    tree.top_event_name.to_ascii_lowercase().contains(&query)
                        || tree
                            .top_event_id
                            .as_str()
                            .to_ascii_lowercase()
                            .contains(&query)
                });
            }
            match format {
                FtaFormat::Json => print_json(&report)?,
                FtaFormat::Mermaid => {
                    for tree in &report.trees {
                        println!("%% {}", tree.top_event_name);
                        print!(
                            "{}",
                            syssur_analysis::safety_analysis::format_fta_mermaid(tree)
                        );
                    }
                }
                FtaFormat::Svg => {
                    if let Some(tree) = report.trees.first() {
                        print!("{}", syssur_analysis::safety_analysis::format_fta_svg(tree));
                    }
                }
                FtaFormat::OpenPsa => {
                    if let Some(tree) = report.trees.first() {
                        print!(
                            "{}",
                            syssur_analysis::safety_analysis::format_fta_open_psa_xml(tree)
                        );
                    }
                }
                FtaFormat::Human => print_fta_human(&report),
            }
        }
    }
    Ok(CommandOutcome::SUCCESS)
}

fn print_fmea_human(report: &syssur_analysis::safety_analysis::FmeaReport) {
    println!(
        "FMEA/FMECA: {} row(s) (High AP: {}, Med AP: {}, Low AP: {}, Max RPN: {}, Total Residual FIT: {})",
        report.rows.len(),
        report.high_ap_count,
        report.medium_ap_count,
        report.low_ap_count,
        report
            .max_rpn
            .map_or("—".to_string(), |value| value.to_string()),
        report
            .total_residual_fit
            .map_or("—".to_string(), |value| format!("{value:.2}")),
    );
    for row in &report.rows {
        println!(
            "  [{}] {} | {} | {} | RPN={} AP={} FIT_res={}",
            row.id,
            row.instance_path,
            row.function_or_action,
            row.failure_mode,
            row.rpn.map_or("—".to_string(), |value| value.to_string()),
            row.action_priority.map_or("—", |priority| priority.label()),
            row.residual_fit
                .map_or("—".to_string(), |value| format!("{value:.2}")),
        );
    }
}

fn print_fta_human(report: &syssur_analysis::safety_analysis::FtaReport) {
    println!(
        "FTA: {} tree(s) (mission = {:.0} h)",
        report.trees.len(),
        report.mission_hours
    );
    for tree in &report.trees {
        println!(
            "  [{}] target={:?} PMHF={} target_FIT={} complies={:?} | MCS={} (SPF={}, DPF={})",
            tree.top_event_name,
            tree.target_asil,
            tree.computed_pmhf_fit
                .map_or("—".to_string(), |value| format!("{value:.3} FIT")),
            tree.pmhf_target_fit
                .map_or("—".to_string(), |value| format!("{value:.1} FIT")),
            tree.pmhf_meets_target,
            tree.minimal_cut_sets.len(),
            tree.spf_count,
            tree.dpf_count,
        );
        for cut_set in tree.minimal_cut_sets.iter().take(12) {
            println!(
                "    MCS[ord={}]: {} (FIT_eq={})",
                cut_set.order,
                cut_set.events.join(" AND "),
                cut_set
                    .equivalent_fit
                    .map_or("—".to_string(), |value| format!("{value:.4}")),
            );
        }
    }
}

fn run_cyber(
    session: &WorkspaceSession,
    action: crate::cli_args::CyberSubcommand,
) -> CommandResult {
    use crate::cli_args::{AttackFormat, ComplianceFormat, CyberSubcommand, TaraFormat};
    match action {
        CyberSubcommand::Tara { format } => {
            let report = syssur_analysis::cyber::generate_tara(&session.graph);
            match format {
                TaraFormat::Json => {
                    print_json(&report)?;
                }
                TaraFormat::Csv => print!("{}", syssur_analysis::cyber::format_tara_csv(&report)),
                TaraFormat::Markdown => {
                    print!("{}", syssur_analysis::cyber::format_tara_markdown(&report))
                }
                TaraFormat::Human => print_tara_human(&report),
            }
            Ok(CommandOutcome::SUCCESS)
        }
        CyberSubcommand::Attacks { format, target } => {
            let mut report = syssur_analysis::cyber::generate_attack_paths(&session.graph);
            if let Some(query) = target {
                let query = query.to_ascii_lowercase();
                report.trees.retain(|tree| {
                    tree.target_asset.to_ascii_lowercase().contains(&query)
                        || tree.title.to_ascii_lowercase().contains(&query)
                });
                report.multi_hop_paths.retain(|path| {
                    path.target_asset.to_ascii_lowercase().contains(&query)
                        || path.entry_asset.to_ascii_lowercase().contains(&query)
                });
            }
            match format {
                AttackFormat::Json => {
                    print_json(&report)?;
                }
                AttackFormat::Mermaid => {
                    for tree in &report.trees {
                        println!("%% {}", tree.title);
                        print!(
                            "{}",
                            syssur_analysis::cyber::format_attack_tree_mermaid(tree)
                        );
                    }
                }
                AttackFormat::Svg => {
                    if let Some(tree) = report.trees.first() {
                        print!("{}", syssur_analysis::cyber::format_attack_tree_svg(tree));
                    }
                }
                AttackFormat::Human => print_attacks_human(&report),
            }
            Ok(CommandOutcome::SUCCESS)
        }
        CyberSubcommand::Compliance { format } => {
            let report = syssur_analysis::cyber::generate_compliance_report(&session.graph);
            let failed = report
                .findings
                .iter()
                .any(|finding| finding.severity == "Error");
            match format {
                ComplianceFormat::Json => {
                    print_json(&report)?;
                }
                ComplianceFormat::Markdown => print!(
                    "{}",
                    syssur_analysis::cyber::format_compliance_markdown(&report)
                ),
                ComplianceFormat::Human => print_compliance_human(&report),
            }
            Ok(CommandOutcome::passed(!failed))
        }
    }
}

fn print_tara_human(report: &syssur_analysis::cyber::TaraReport) {
    println!(
        "TARA: {} asset(s), {} threat(s) (Max Risk: {}/5, High/Critical: {}, Unmitigated High: {}, Safety-linked: {})",
        report.assets.len(),
        report.threats.len(),
        report.max_risk,
        report.critical_high_count,
        report.unmitigated_high_count,
        report.safety_linked_count,
    );
    for threat in &report.threats {
        println!(
            "  [{}] {} | asset={} | STRIDE={} | CWE={} | Risk={}/5 -> {} ({})",
            threat.id,
            threat.name,
            threat.target_asset,
            threat.stride.label(),
            threat.cwe_id.as_deref().unwrap_or("—"),
            threat.risk_value,
            threat.residual_risk,
            threat.cal.label(),
        );
    }
}

fn print_attacks_human(report: &syssur_analysis::cyber::AttackPathReport) {
    println!(
        "Attack Paths: {} tree(s), {} multi-hop path(s)",
        report.trees.len(),
        report.multi_hop_paths.len(),
    );
    for tree in &report.trees {
        println!(
            "  [{}] asset={} | feasibility={} | steps={} (unmitigated={})",
            tree.title,
            tree.target_asset,
            tree.overall_feasibility.label(),
            tree.step_count,
            tree.unmitigated_steps,
        );
    }
    for path in &report.multi_hop_paths {
        println!(
            "    {}: {} [feas={}, CWE={}]",
            path.id,
            path.hops.join(" -> "),
            path.estimated_feasibility.label(),
            path.cwe_hints.join(", "),
        );
    }
}

fn print_compliance_human(report: &syssur_analysis::cyber::Iso21434ComplianceReport) {
    println!(
        "ISO 21434 / UNECE R155: {}/7 categories addressed ({} mitigated), score={}%",
        report.categories_addressed, report.categories_mitigated, report.compliance_pct,
    );
    for category in &report.unece_coverage {
        println!(
            "  [{}] {} — {} (threats={}, mitigated={}, max_risk={})",
            category.code,
            category.title,
            category.status,
            category.threat_count,
            category.mitigated_count,
            category.max_risk
        );
    }
    for finding in &report.findings {
        println!(
            "  [{}] {}: {}",
            finding.severity, finding.rule, finding.message
        );
    }
}

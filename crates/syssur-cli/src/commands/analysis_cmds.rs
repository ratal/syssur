use crate::*;

pub(crate) fn parse_select_pairs(pairs: &[String]) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for pair in pairs {
        if let Some((k, v)) = pair.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                map.insert(kt.to_string(), vt.to_string());
            }
        }
    }
    map
}

pub(crate) fn run_mbple_command(
    graph: &syssur_model::DefinitionGraph,
    action: MbpleSubcommand,
) -> ExitCode {
    let model = syssur_analysis::variability::extract_variability_model(graph);
    match action {
        MbpleSubcommand::List { format } => {
            let empty = std::collections::BTreeMap::new();
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &empty);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&model).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_csv(&model, &eval, &empty)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_markdown(
                            &model, &eval, &empty
                        )
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "MBPLE Variability Model: {} variation point(s), {} constraint(s), {} named config(s)",
                        model.points.len(),
                        model.constraints.len(),
                        model.configurations.len()
                    );
                    for p in &model.points {
                        let names: Vec<&str> = p.variants.iter().map(|v| v.name.as_str()).collect();
                        println!(
                            "  [{}] {} => [{}]",
                            p.discipline.label(),
                            p.name,
                            names.join(", ")
                        );
                    }
                    for c in &model.constraints {
                        println!("  [{}] {}: {}", c.kind.label(), c.name, c.expression);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        MbpleSubcommand::Check { select, z3, format } => {
            let sel = parse_select_pairs(&select);
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &sel);
            let z3_rep = if z3 {
                Some(syssur_analysis::variability::verify_configuration_with_z3(
                    &model, &sel,
                ))
            } else {
                None
            };
            match format {
                MbpleListFormat::Json => {
                    let payload = serde_json::json!({
                        "evaluation": eval,
                        "z3": z3_rep,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&payload).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_csv(&model, &eval, &sel)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_markdown(
                            &model, &eval, &sel
                        )
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "MBPLE Check: consistent={}, complete={}, blocked={}",
                        eval.is_consistent,
                        eval.is_complete,
                        eval.blocked_choices.len()
                    );
                    if let Some(ref zr) = z3_rep {
                        println!("  Solver [{}]: {}", zr.engine, zr.sat_status);
                    }
                    for o in &eval.outcomes {
                        println!("  [{}] {}: {}", o.status.label(), o.name, o.expression);
                    }
                    for b in &eval.blocked_choices {
                        println!(
                            "  BLOCKED {}.{} => {}",
                            b.point_name,
                            b.variant_name,
                            b.reasons.join("; ")
                        );
                    }
                }
            }
            if eval.is_consistent {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        MbpleSubcommand::Solve { select, format } => {
            let sel = parse_select_pairs(&select);
            let Some(completed) =
                syssur_analysis::variability::autocomplete_configuration(&model, &sel)
            else {
                eprintln!("UNSAT: no valid completion exists for the provided selections.");
                return ExitCode::from(1);
            };
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &completed);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&completed).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_csv(
                            &model, &eval, &completed
                        )
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_analysis::variability::format_variability_markdown(
                            &model, &eval, &completed
                        )
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "SAT witness configuration ({} selections):",
                        completed.len()
                    );
                    for (k, v) in &completed {
                        println!("  {k} = {v}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        MbpleSubcommand::Materialize {
            name,
            base_def,
            select,
        } => {
            let sel = parse_select_pairs(&select);
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &sel);
            if !eval.is_consistent {
                eprintln!(
                    "Cannot materialize inconsistent configuration: {}",
                    eval.unsat_core.join("; ")
                );
                return ExitCode::from(1);
            }
            let snippet = syssur_analysis::variability::materialize_configuration_sysml(
                &model, &name, &base_def, &sel,
            );
            println!("{snippet}");
            ExitCode::SUCCESS
        }
    }
}

pub(crate) async fn run_suspect_command(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    action: SuspectSubcommand,
) -> ExitCode {
    match action {
        SuspectSubcommand::Status {
            format,
            fail_on_suspect,
        } => {
            let rep = syssur_analysis::suspect::analyze_suspect_links(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                }
                MbpleListFormat::Csv => {
                    print!("{}", syssur_analysis::suspect::format_suspect_csv(&rep));
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_analysis::suspect::format_suspect_markdown(&rep)
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "Suspect Links: direct={}, transitive={}, clean={}, unbaselined={}",
                        rep.direct_suspect_count,
                        rep.transitive_suspect_count,
                        rep.clean_count,
                        rep.unbaselined_count
                    );
                    for l in &rep.links {
                        println!(
                            "  [{}] {} ({} -> {}) path=[{}]",
                            l.status.label(),
                            l.kind.label(),
                            l.upstream_name,
                            l.downstream_name,
                            l.propagation_path.join(" -> ")
                        );
                        for d in &l.diffs {
                            println!("    diff {}: '{}' -> '{}'", d.field, d.before, d.after);
                        }
                    }
                }
            }
            if fail_on_suspect && rep.total_suspect_count() > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        SuspectSubcommand::Baseline { actor, dry_run } => {
            let actor_name = actor
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "syssur-cli".to_string());
            let ts = syssur_analysis::suspect::utc_timestamp_now();
            let updates = syssur_analysis::suspect::plan_baseline_edits(
                &session.files,
                &session.graph,
                &actor_name,
                &ts,
            );
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
        SuspectSubcommand::Ack {
            link,
            all,
            reviewer,
            rationale,
            dry_run,
        } => {
            let rep = syssur_analysis::suspect::analyze_suspect_links(&session.graph);
            let target_ids: Vec<String> = if all {
                rep.links
                    .iter()
                    .filter(|l| l.status.is_suspect())
                    .map(|l| l.id.clone())
                    .collect()
            } else {
                link
            };
            if target_ids.is_empty() {
                println!("No matching suspect links to acknowledge.");
                return ExitCode::SUCCESS;
            }
            let rev = reviewer
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "syssur-cli".to_string());
            let rat = rationale.unwrap_or_else(|| "Verified and acknowledged via CLI".to_string());
            let ts = syssur_analysis::suspect::utc_timestamp_now();
            let updates = syssur_analysis::suspect::plan_acknowledge_edits(
                &session.files,
                &session.graph,
                &target_ids,
                &rev,
                &ts,
                &rat,
            );
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
    }
}

pub(crate) async fn apply_cli_suspect_updates(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    updates: BTreeMap<String, String>,
    dry_run: bool,
) -> ExitCode {
    if updates.is_empty() {
        println!("No workspace edits required.");
        return ExitCode::SUCCESS;
    }
    if dry_run {
        println!("Dry-run: would update {} file(s):", updates.len());
        for f in updates.keys() {
            println!("  {f}");
        }
        return ExitCode::SUCCESS;
    }
    let changed: Vec<String> = updates.keys().cloned().collect();
    let mut next_files = session.files.clone();
    for (f, content) in updates {
        next_files.insert(f, content);
    }
    match session.commit_files(next_files, &changed).await {
        Ok(()) => {
            println!("Updated {} file(s).", changed.len());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Failed to commit suspect updates: {err}");
            ExitCode::from(1)
        }
    }
}

pub(crate) async fn run_req_command(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    action: ReqSubcommand,
) -> ExitCode {
    match action {
        ReqSubcommand::Check {
            format,
            fail_on_duplicate,
        } => {
            let rep = syssur_analysis::req_engineering::analyze_requirements(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_analysis::req_engineering::format_req_analysis_csv(&rep)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_analysis::req_engineering::format_req_analysis_markdown(&rep)
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "Requirements: total={}, duplicates={}, missing_ids={}, avg_quality={}/100, formalizable={}, glossary={}",
                        rep.items.len(),
                        rep.duplicate_id_count,
                        rep.missing_id_count,
                        rep.avg_quality_score,
                        rep.formalizable_count,
                        rep.glossary.len()
                    );
                    for it in &rep.items {
                        println!(
                            "  [{}] {} ({}) quality={}/100 terms=[{}]",
                            it.id_status.label(),
                            it.short_id.as_deref().unwrap_or("—"),
                            it.name,
                            it.quality_score,
                            it.matched_glossary_terms.join(", ")
                        );
                        for sug in &it.suggestions {
                            println!(
                                "    suggest ({}%): {}",
                                sug.confidence_pct,
                                sug.sysml_snippet.replace('\n', " ")
                            );
                        }
                    }
                }
            }
            if fail_on_duplicate && rep.duplicate_id_count > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        ReqSubcommand::Number {
            fix_duplicates,
            dry_run,
        } => {
            let mut updates = syssur_analysis::req_engineering::plan_assign_missing_ids(
                &session.files,
                &session.graph,
            );
            if fix_duplicates {
                let mut staged = session.files.clone();
                for (f, c) in &updates {
                    staged.insert(f.clone(), c.clone());
                }
                let next_graph = session.parse_files(&staged);
                let dup_updates =
                    syssur_analysis::req_engineering::plan_fix_duplicate_ids(&staged, &next_graph);
                for (f, c) in dup_updates {
                    updates.insert(f, c);
                }
            }
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
        ReqSubcommand::Glossary { format } => {
            let entries = syssur_analysis::req_engineering::extract_glossary(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&entries).unwrap_or_default()
                    );
                }
                _ => {
                    println!("Glossary entries: {}", entries.len());
                    for g in &entries {
                        println!(
                            "  [{}] {} -> {} ({}) aliases=[{}]",
                            g.source.label(),
                            g.term,
                            g.binds_to,
                            g.unit,
                            g.aliases.join(", ")
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        ReqSubcommand::Formalize {
            req,
            apply,
            dry_run,
        } => {
            let rep = syssur_analysis::req_engineering::analyze_requirements(&session.graph);
            let target_item = rep.items.iter().find(|it| {
                !it.suggestions.is_empty()
                    && req.as_deref().is_none_or(|q| {
                        it.name.eq_ignore_ascii_case(q)
                            || it
                                .short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(q))
                            || it.id.as_str().eq_ignore_ascii_case(q)
                    })
            });
            let Some(item) = target_item else {
                println!("No matching formalizable requirement found.");
                return ExitCode::SUCCESS;
            };
            let sug = &item.suggestions[0];
            println!("Requirement `{}` -> {}", item.name, sug.sysml_snippet);
            if apply {
                let updates = syssur_analysis::req_engineering::plan_insert_formalized_constraint(
                    &session.files,
                    &session.graph,
                    &item.id,
                    sug,
                );
                return apply_cli_suspect_updates(session, updates, dry_run).await;
            }
            ExitCode::SUCCESS
        }
    }
}

pub(crate) fn run_sim_command(
    graph: &syssur_model::DefinitionGraph,
    action: SimSubcommand,
) -> ExitCode {
    match action {
        SimSubcommand::Run {
            target,
            steps,
            dt,
            triggers,
            format,
        } => {
            let targets = syssur_sim::behavior::list_executable_behaviors(graph);
            let chosen = if let Some(ref q) = target {
                targets.into_iter().find(|t| {
                    t.element_id().short_name().eq_ignore_ascii_case(q)
                        || t.element_id().as_str().eq_ignore_ascii_case(q)
                })
            } else {
                targets.into_iter().next()
            };
            let Some(chosen) = chosen else {
                eprintln!("No executable Action, State, or Sequence behavior found in workspace.");
                return ExitCode::from(2);
            };
            let mut eng = syssur_sim::behavior::SysmlBehaviorEngine::new(graph, chosen);
            if let Some(trig_csv) = triggers {
                for s in trig_csv.split(',') {
                    eng.inject_signal(s);
                }
            }
            eng.run_until_breakpoint(graph, steps, dt);
            match format.to_ascii_lowercase().as_str() {
                "json" => println!(
                    "{}",
                    serde_json::to_string_pretty(&eng.snapshots).unwrap_or_default()
                ),
                "csv" => println!("{}", eng.export_csv()),
                "sysml" => println!("{}", eng.export_sysml_snapshots()),
                _ => {
                    println!(
                        "Behavior {}: {} step(s), t={:.2}s, active=[{}]",
                        eng.target.display_label(),
                        eng.step,
                        eng.sim_time_s,
                        eng.active_nodes
                            .iter()
                            .map(|id| id.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
            }
            ExitCode::SUCCESS
        }
        SimSubcommand::Fmu {
            fmu,
            script,
            mode,
            ode,
            duration,
            dt,
            out,
        } => {
            if let Some(fmu_path) = fmu {
                let bytes = match std::fs::read(&fmu_path) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("Failed to read FMU {}: {e}", fmu_path.display());
                        return ExitCode::from(2);
                    }
                };
                let cfg = syssur_sim::fmi::FmuRunConfig {
                    mode: syssur_sim::fmi::archive::FmiMode::parse_str(&mode)
                        .unwrap_or(syssur_sim::fmi::archive::FmiMode::CoSimulation),
                    ode_method: syssur_sim::fmi::ode::OdeMethod::parse_str(&ode)
                        .unwrap_or(syssur_sim::fmi::ode::OdeMethod::Rk4),
                    duration_s: duration,
                    step_size_s: dt,
                    parameters: BTreeMap::new(),
                };
                match syssur_sim::fmi::run_fmu_bytes(&bytes, &cfg) {
                    Ok(res) => {
                        if let Some(dest) = out {
                            if let Err(e) = std::fs::write(&dest, res.series.to_csv()) {
                                eprintln!("Write error: {e}");
                                return ExitCode::from(2);
                            }
                            println!("Wrote {} steps to {}", res.steps, dest.display());
                        } else {
                            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("FMU run failed: {e}");
                        ExitCode::from(2)
                    }
                }
            } else {
                let src = if let Some(sp) = script {
                    match std::fs::read_to_string(&sp) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("Failed to read Rhai script {}: {e}", sp.display());
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    syssur_sim::rhai_sil::DEFAULT_EV_SIL_RHAI_SCRIPT.to_string()
                };
                let res = syssur_sim::rhai_sil::run_rhai_sil_script(graph, &src);
                if !res.success {
                    eprintln!("Rhai SIL failed: {}", res.error.unwrap_or_default());
                    return ExitCode::from(2);
                }
                if let Some(dest) = out {
                    if let Err(e) = std::fs::write(&dest, res.series.to_csv()) {
                        eprintln!("Write error: {e}");
                        return ExitCode::from(2);
                    }
                    println!("Wrote SIL time series to {}", dest.display());
                } else {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                }
                ExitCode::SUCCESS
            }
        }
        SimSubcommand::TradeStudy { study, format } => {
            let rep =
                syssur_sim::study::run_trade_study(graph, study.as_deref(), &[], &BTreeMap::new());
            match format.to_ascii_lowercase().as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                "markdown" | "md" => println!("{}", rep.to_markdown()),
                "csv" => println!("{}", rep.to_csv()),
                _ => println!("{}", rep.to_markdown()),
            }
            ExitCode::SUCCESS
        }
        SimSubcommand::MonteCarlo {
            samples,
            seed,
            lhs,
            format,
        } => {
            let mut cfg = syssur_sim::study::default_monte_carlo_from_graph(graph);
            cfg.samples = samples;
            cfg.seed = seed;
            cfg.latin_hypercube = lhs;
            match syssur_sim::study::run_monte_carlo(&cfg) {
                Ok(rep) => {
                    match format.to_ascii_lowercase().as_str() {
                        "json" => {
                            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default())
                        }
                        "csv" => println!("{}", rep.to_csv()),
                        _ => println!("{}", rep.to_markdown()),
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Monte-Carlo failed: {e}");
                    ExitCode::from(2)
                }
            }
        }
        SimSubcommand::Solver {
            backend,
            script,
            endpoint,
        } => {
            let Some(bk) = syssur_sim::solvers::SolverBackend::parse_str(&backend) else {
                eprintln!("Unknown solver backend '{backend}'");
                return ExitCode::from(2);
            };
            let resp = syssur_sim::solvers::evaluate_external_solver(
                &syssur_sim::solvers::SolverRequest {
                    backend: bk,
                    script_or_expression: script,
                    inputs: BTreeMap::new(),
                    endpoint_url: endpoint,
                    timeout_ms: 15_000,
                },
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&resp).unwrap_or_default()
            );
            if resp.success {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
    }
}

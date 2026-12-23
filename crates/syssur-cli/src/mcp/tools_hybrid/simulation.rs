use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "sim_execute_behavior" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let target_q = args.get("target").and_then(Value::as_str);
            let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(10) as usize;
            let dt = args.get("dt").and_then(Value::as_f64).unwrap_or(0.5);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let targets = syssur_sim::behavior::list_executable_behaviors(filtered.as_ref());
            let chosen = if let Some(q) = target_q {
                targets.into_iter().find(|t| {
                    t.element_id().short_name().eq_ignore_ascii_case(q)
                        || t.element_id().as_str().eq_ignore_ascii_case(q)
                })
            } else {
                targets.into_iter().next()
            };
            let Some(chosen) = chosen else {
                return hybrid_ok(json!({
                    "executed": false,
                    "message": "No executable Action, State, or Sequence behavior found in workspace"
                }));
            };
            let mut eng = syssur_sim::behavior::SysmlBehaviorEngine::new(filtered.as_ref(), chosen);
            if let Some(arr) = args.get("triggers").and_then(Value::as_array) {
                for s in arr.iter().filter_map(Value::as_str) {
                    eng.inject_signal(s);
                }
            }
            eng.run_until_breakpoint(filtered.as_ref(), steps, dt);
            match fmt {
                "sysml" => {
                    hybrid_ok(json!({ "format": "sysml", "content": eng.export_sysml_snapshots() }))
                }
                "csv" => hybrid_ok(json!({ "format": "csv", "content": eng.export_csv() })),
                _ => hybrid_ok(json!({
                    "target": eng.target.display_label(),
                    "steps": eng.step,
                    "sim_time_s": eng.sim_time_s,
                    "active_nodes": eng.active_nodes.iter().map(|i| i.as_str()).collect::<Vec<_>>(),
                    "occurrences": eng.occurrences,
                })),
            }
        }
        "sim_run_fmu" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            if let Some(b64) = args.get("fmu_base64").and_then(Value::as_str) {
                use base64::Engine as _;
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
                    return hybrid_err("Invalid base64 in 'fmu_base64'");
                };
                let cfg = syssur_sim::fmi::FmuRunConfig {
                    mode: args
                        .get("mode")
                        .and_then(Value::as_str)
                        .and_then(syssur_sim::fmi::archive::FmiMode::parse_str)
                        .unwrap_or(syssur_sim::fmi::archive::FmiMode::ModelExchange),
                    ode_method: args
                        .get("ode")
                        .and_then(Value::as_str)
                        .and_then(syssur_sim::fmi::ode::OdeMethod::parse_str)
                        .unwrap_or(syssur_sim::fmi::ode::OdeMethod::Rk4),
                    duration_s: args.get("duration").and_then(Value::as_f64).unwrap_or(5.0),
                    step_size_s: args.get("dt").and_then(Value::as_f64).unwrap_or(0.25),
                    parameters: BTreeMap::new(),
                };
                match syssur_sim::fmi::run_fmu_bytes_typed(&bytes, &cfg) {
                    Ok(res) => hybrid_ok(json!(res)),
                    Err(e) => hybrid_err(e.to_string()),
                }
            } else {
                let script = args
                    .get("script")
                    .and_then(Value::as_str)
                    .unwrap_or(syssur_sim::rhai_sil::DEFAULT_EV_SIL_RHAI_SCRIPT);
                let res = syssur_sim::rhai_sil::run_rhai_sil_script(filtered.as_ref(), script);
                if res.success {
                    hybrid_ok(json!(res))
                } else {
                    hybrid_err(res.error.unwrap_or_else(|| "Rhai SIL failed".to_string()))
                }
            }
        }
        "sim_run_trade_study" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let study = args.get("study").and_then(Value::as_str);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep =
                syssur_sim::study::run_trade_study(filtered.as_ref(), study, &[], &BTreeMap::new());
            match fmt {
                "markdown" => {
                    hybrid_ok(json!({ "format": "markdown", "content": rep.to_markdown() }))
                }
                "csv" => hybrid_ok(json!({ "format": "csv", "content": rep.to_csv() })),
                _ => hybrid_ok(json!(rep)),
            }
        }
        "sim_run_monte_carlo" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let mut cfg = syssur_sim::study::default_monte_carlo_from_graph(filtered.as_ref());
            cfg.samples = args.get("samples").and_then(Value::as_u64).unwrap_or(200) as usize;
            cfg.seed = args.get("seed").and_then(Value::as_u64).unwrap_or(42);
            cfg.latin_hypercube = args.get("lhs").and_then(Value::as_bool).unwrap_or(true);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            match syssur_sim::study::run_monte_carlo(&cfg) {
                Ok(rep) => match fmt {
                    "markdown" => {
                        hybrid_ok(json!({ "format": "markdown", "content": rep.to_markdown() }))
                    }
                    "csv" => hybrid_ok(json!({ "format": "csv", "content": rep.to_csv() })),
                    _ => hybrid_ok(json!(rep)),
                },
                Err(e) => hybrid_err(e),
            }
        }
        "sim_eval_solver" => {
            if args
                .get("probe_only")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || args.get("backend").is_none()
            {
                return hybrid_ok(json!({
                    "solvers": syssur_sim::solvers::probe_solver_capabilities()
                }));
            }
            let Some(bk_str) = args.get("backend").and_then(Value::as_str) else {
                return hybrid_err("Missing 'backend'");
            };
            let Some(bk) = syssur_sim::solvers::SolverBackend::parse_str(bk_str) else {
                return hybrid_err(format!("Unknown backend '{bk_str}'"));
            };
            let req = syssur_sim::solvers::SolverRequest {
                backend: bk,
                script_or_expression: args
                    .get("script")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                inputs: BTreeMap::new(),
                endpoint_url: args
                    .get("endpoint_url")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                timeout_ms: 15_000,
            };
            hybrid_ok(json!(syssur_sim::solvers::evaluate_external_solver(&req)))
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}

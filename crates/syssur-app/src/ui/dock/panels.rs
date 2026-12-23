use super::*;

pub(super) fn show_panel_tab(
    viewer: &mut CenterTabViewer<'_>,
    ui: &mut Ui,
    tab: CenterTab,
    locale: crate::i18n::Locale,
) {
    match tab {
        CenterTab::Traceability => {
            let default_rev = viewer.app.net.local_display_name.clone();
            if let Some(action) = crate::ui::traceability::show_traceability_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.traceability,
                &default_rev,
                locale,
            ) {
                match action {
                    crate::ui::traceability::TraceabilityAction::SelectElement(elem_id) => {
                        viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                        viewer.app.inspector.draft.invalidate();
                        viewer.app.inspector.open = true;
                    }
                    crate::ui::traceability::TraceabilityAction::InitializeBaseline => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let ts = syssur_analysis::suspect::utc_timestamp_now();
                        let updates = syssur_analysis::suspect::plan_baseline_edits(
                            &texts,
                            &viewer.app.graph,
                            &default_rev,
                            &ts,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            "Initialize suspect links baseline",
                        );
                    }
                    crate::ui::traceability::TraceabilityAction::AcknowledgeLinks {
                        link_ids,
                        reviewer,
                        rationale,
                    } => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let ts = syssur_analysis::suspect::utc_timestamp_now();
                        let updates = syssur_analysis::suspect::plan_acknowledge_edits(
                            &texts,
                            &viewer.app.graph,
                            &link_ids,
                            &reviewer,
                            &ts,
                            &rationale,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            format!("Acknowledge {} suspect link(s)", link_ids.len()),
                        );
                        viewer.app.panels.traceability.selected_links.clear();
                    }
                    crate::ui::traceability::TraceabilityAction::ReflagLinks { link_ids } => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let updates = syssur_analysis::suspect::plan_reflag_edits(
                            &texts,
                            &viewer.app.graph,
                            &link_ids,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            format!("Re-flag {} traceability link(s)", link_ids.len()),
                        );
                    }
                    crate::ui::traceability::TraceabilityAction::AssignMissingIds => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let updates = syssur_analysis::req_engineering::plan_assign_missing_ids(
                            &texts,
                            &viewer.app.graph,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            "Assign missing requirement IDs",
                        );
                    }
                    crate::ui::traceability::TraceabilityAction::FixDuplicateIds => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let updates = syssur_analysis::req_engineering::plan_fix_duplicate_ids(
                            &texts,
                            &viewer.app.graph,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            "Resolve duplicate requirement IDs",
                        );
                    }
                    crate::ui::traceability::TraceabilityAction::AddGlossaryTerm {
                        pkg_id,
                        entry,
                    } => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let term_lbl = entry.term.clone();
                        let updates = syssur_analysis::req_engineering::plan_add_glossary_term(
                            &texts,
                            &viewer.app.graph,
                            &pkg_id,
                            &entry,
                        );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            format!("Add @GlossaryTerm '{term_lbl}'"),
                        );
                    }
                    crate::ui::traceability::TraceabilityAction::InsertFormalizedConstraint {
                        req_id,
                        suggestion,
                    } => {
                        let texts = viewer.app.collab.snapshot_texts();
                        let req_name = req_id.short_name().to_string();
                        let updates =
                            syssur_analysis::req_engineering::plan_insert_formalized_constraint(
                                &texts,
                                &viewer.app.graph,
                                &req_id,
                                &suggestion,
                            );
                        apply_suspect_updates(
                            viewer.app,
                            &texts,
                            updates,
                            format!("Formalize constraint on '{req_name}'"),
                        );
                    }
                }
            }
        }
        CenterTab::Verification => {
            crate::ui::verification::show_verification_panel(ui, viewer.app);
        }
        CenterTab::Hara => {
            if let Some(action) = crate::ui::hara::show_hara_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.hara,
                viewer.app.panels.verification.solver_report.as_ref(),
                locale,
            ) {
                match action {
                    crate::ui::hara::HaraAction::SelectElement(elem_id) => {
                        viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                        viewer.app.inspector.draft.invalidate();
                        viewer.app.inspector.open = true;
                    }
                    crate::ui::hara::HaraAction::TriggerSmtVerify => {
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            let texts = viewer.app.collab.snapshot_texts();
                            let res = syssur_analysis::eval::verify_workspace_with_solver(
                                &texts,
                                &viewer.app.external_libraries,
                                viewer.app.panels.verification.use_z3,
                            );
                            let ok_cnt = res
                                .asil_decompositions
                                .iter()
                                .filter(|d| d.overall_valid)
                                .count();
                            let total = res.asil_decompositions.len();
                            viewer.app.panels.verification.solver_error = None;
                            viewer.app.panels.verification.solver_report = Some(res);
                            viewer.app.panels.hara.status_msg = Some(format!(
                                "ASIL SMT: {ok_cnt}/{total} decomposition(s) verified"
                            ));
                        }
                        #[cfg(target_arch = "wasm32")]
                        {
                            viewer.app.trigger_server_verify(ui.ctx());
                        }
                    }
                    crate::ui::hara::HaraAction::OpenVerificationTab => {
                        viewer.app.panels.hara.open_verification_requested = true;
                    }
                }
            }
        }
        CenterTab::Tara => {
            if let Some(elem_id) = crate::ui::tara::show_tara_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.tara,
                locale,
            ) {
                viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                viewer.app.inspector.draft.invalidate();
                viewer.app.inspector.open = true;
            }
        }
        CenterTab::Variability => {
            if let Some(action) = crate::ui::variability::show_variability_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.variability,
                locale,
            ) {
                match action {
                    crate::ui::variability::VariabilityAction::SelectElement(elem_id) => {
                        viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                        viewer.app.inspector.draft.invalidate();
                        viewer.app.inspector.open = true;
                    }
                    crate::ui::variability::VariabilityAction::VerifyZ3 => {
                        let model = syssur_analysis::variability::extract_variability_model(
                            &viewer.app.graph,
                        );
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            let res = syssur_analysis::variability::verify_configuration_with_z3(
                                &model,
                                &viewer.app.panels.variability.active_selections,
                            );
                            viewer.app.panels.variability.status_msg =
                                Some(format!("{} [{}]", res.sat_status, res.engine));
                            viewer.app.panels.variability.z3_result = Some(res);
                        }
                        #[cfg(target_arch = "wasm32")]
                        {
                            let eval = syssur_analysis::variability::evaluate_configuration(
                                &model,
                                &viewer.app.panels.variability.active_selections,
                            );
                            viewer.app.panels.variability.status_msg =
                                Some(if eval.is_consistent {
                                    "CSP/SAT Consistent (Browser)".to_string()
                                } else {
                                    "UNSAT Conflict (Browser)".to_string()
                                });
                        }
                    }
                    crate::ui::variability::VariabilityAction::MaterializeConfig {
                        name,
                        base_def,
                        selections,
                    } => {
                        let model = syssur_analysis::variability::extract_variability_model(
                            &viewer.app.graph,
                        );
                        let snippet = syssur_analysis::variability::materialize_configuration_sysml(
                            &model,
                            &name,
                            &base_def,
                            &selections,
                        );
                        let target_file = model
                            .points
                            .first()
                            .map(|p| p.span.file.clone())
                            .filter(|f| viewer.app.collab.files.contains_key(f))
                            .unwrap_or_else(|| viewer.app.active_file.clone());
                        if let Some(doc) = viewer.app.collab.files.get(&target_file) {
                            let before = doc.text();
                            let after = if let Some(last_brace) = before.rfind('}') {
                                let (head, tail) = before.split_at(last_brace);
                                let sep = if head.ends_with('\n') { "" } else { "\n" };
                                format!("{head}{sep}\n{snippet}\n{tail}")
                            } else {
                                format!("{before}\n{snippet}\n")
                            };
                            viewer.app.history.record(syssur_cmd::HistoryEntry::single(
                                format!("Materialize MBPLE config '{name}'"),
                                target_file.clone(),
                                before,
                                after.clone(),
                            ));
                            viewer.app.apply_and_broadcast_text(&target_file, &after);
                            viewer.app.panels.variability.status_msg =
                                Some(format!("Materialized `{name}` into {target_file}"));
                        }
                    }
                }
            }
        }
        CenterTab::Simulation => {
            if let Some(action) = crate::ui::simulation::show_simulation_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.simulation,
                locale,
            ) {
                match action {
                    crate::ui::simulation::SimulationAction::SelectElement(elem_id) => {
                        viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                        viewer.app.inspector.draft.invalidate();
                        viewer.app.inspector.open = true;
                    }
                    crate::ui::simulation::SimulationAction::ExportText {
                        filename,
                        ext,
                        content,
                    } => {
                        let msg = crate::io::export_text_ext(&filename, &ext, &content);
                        viewer.app.panels.simulation.status_msg = Some(msg);
                    }
                }
            }
        }
        CenterTab::TradeStudies => {
            if let Some(action) = crate::ui::trade_studies::show_trade_studies_view(
                ui,
                &viewer.app.graph,
                &mut viewer.app.panels.trade_studies,
                locale,
            ) {
                match action {
                    crate::ui::trade_studies::TradeStudiesAction::ExportText {
                        filename,
                        ext,
                        content,
                    } => {
                        let msg = crate::io::export_text_ext(&filename, &ext, &content);
                        viewer.app.panels.trade_studies.status_msg = Some(msg);
                    }
                }
            }
        }
        CenterTab::View(_) => {}
    }
}

fn apply_suspect_updates(
    app: &mut SyssurApp,
    before_texts: &std::collections::BTreeMap<String, String>,
    updates: std::collections::BTreeMap<String, String>,
    summary: impl Into<String>,
) {
    if updates.is_empty() {
        app.panels.traceability.status_msg = Some("No traceability edits needed".to_string());
        return;
    }
    let deltas: Vec<syssur_cmd::FileTextDelta> = updates
        .iter()
        .filter_map(|(file, after)| {
            let before = before_texts.get(file)?.clone();
            if before == *after {
                None
            } else {
                Some(syssur_cmd::FileTextDelta {
                    file: file.clone(),
                    existed_before: true,
                    exists_after: true,
                    before,
                    after: after.clone(),
                })
            }
        })
        .collect();
    if deltas.is_empty() {
        app.panels.traceability.status_msg = Some("No traceability edits needed".to_string());
        return;
    }
    let summary_str = summary.into();
    if let Some(entry) = syssur_cmd::HistoryEntry::from_deltas(summary_str.clone(), deltas) {
        app.history.record(entry);
    }
    let pairs: Vec<(&str, &str)> = updates
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let count = pairs.len();
    app.apply_and_broadcast_texts(&pairs);
    app.panels.traceability.status_msg = Some(format!("{summary_str} ({count} file(s))"));
}

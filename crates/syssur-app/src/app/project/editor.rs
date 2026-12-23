use super::*;

impl SyssurApp {
    pub(crate) fn apply_diagnostic_fix(&mut self, fix: syssur_model::DiagnosticFix) {
        let before_texts = self.collab.snapshot_texts();
        let updated = syssur_lang::lint::apply_diagnostic_fix(&before_texts, &fix);
        if updated.is_empty() {
            self.status_line = format!(
                "Quick Fix '{}' could not be applied (stale span)",
                fix.label
            );
            return;
        }
        let mut applied_files = Vec::new();
        for (file, after) in updated {
            let Some(before) = before_texts.get(&file).cloned() else {
                continue;
            };
            if before == after {
                continue;
            }
            self.history.record(HistoryEntry::single(
                format!("Quick Fix: {}", fix.label),
                file.clone(),
                before,
                after.clone(),
            ));
            self.apply_and_broadcast_text(&file, &after);
            applied_files.push(file);
        }
        if !applied_files.is_empty() {
            self.status_line = format!("Applied fix '{}'", fix.label);
        }
    }

    pub(crate) fn flush_pending_editor_reparse(&mut self) {
        if self.reparse.pending_at.take().is_some() {
            self.reparse_and_relayout();
        }
    }

    pub(crate) fn apply_editor_text_debounced(
        &mut self,
        file: &str,
        new_text: &str,
        immediate: bool,
        now: f64,
        ctx: &egui::Context,
    ) {
        let mut any_changed = false;
        if self.collab.files.contains_key(file) {
            if let Ok(Some(delta)) = self.collab.set_file_text(file, new_text) {
                self.has_unsaved_changes = true;
                self.send_sync_msg(&SyncMessage::Delta {
                    file: file.to_string(),
                    bytes: delta,
                });
                any_changed = true;
            }
        } else if self.collab.open_file(file, new_text).is_ok() {
            self.has_unsaved_changes = true;
            if let Some(doc) = self.collab.files.get(file) {
                if let Ok(bytes) = doc.export_snapshot() {
                    self.send_sync_msg(&SyncMessage::Delta {
                        file: file.to_string(),
                        bytes,
                    });
                }
            }
            any_changed = true;
        }
        if any_changed {
            if immediate || cfg!(test) {
                self.reparse_and_relayout();
            } else {
                self.reparse.pending_at = Some(now + 0.18);
                ctx.request_repaint_after(std::time::Duration::from_millis(180));
            }
        }
    }

    pub(super) fn refresh_analysis(&mut self) -> bool {
        let texts = self.collab.snapshot_texts();
        let lint_options = self.current_lint_options();
        let update =
            self.reparse
                .analysis
                .analyze_live(&texts, &self.external_libraries, &lint_options);
        let generation = update.snapshot.generation();
        if self.reparse.applied_generation == Some(generation) {
            return false;
        }

        self.graph = std::sync::Arc::clone(&update.snapshot.graph);
        self.reparse.last_preview_mode = update.snapshot.preview_mode.clone();
        self.reparse.applied_generation = Some(generation);
        true
    }

    pub(crate) fn reparse_and_relayout(&mut self) {
        self.reparse.pending_at = None;
        let explicit_hint = self.reparse.pending_rename_hint.take();
        let previous_index = self.reparse.element_index.take();
        let pending_anchors: Vec<super::super::live_sync::ElementIdentity> = self
            .view_tabs
            .values()
            .filter_map(|t| t.last_valid_anchor.clone())
            .collect();

        let texts = self.collab.snapshot_texts();
        let analysis_changed = self.refresh_analysis();
        let (new_index, rename_map) = if analysis_changed {
            let new_index = super::super::live_sync::build_element_index(&self.graph);
            let rename_map = previous_index
                .as_ref()
                .map(|old_index| {
                    super::super::live_sync::compute_rename_map(
                        old_index,
                        &new_index,
                        &pending_anchors,
                        explicit_hint.as_ref(),
                    )
                })
                .unwrap_or_default();
            (new_index, rename_map)
        } else {
            (
                previous_index
                    .unwrap_or_else(|| super::super::live_sync::build_element_index(&self.graph)),
                BTreeMap::new(),
            )
        };

        if !rename_map.is_empty() {
            if let Some(new_root) = rename_map.get(&self.active_root) {
                self.active_root = new_root.clone();
            }
            super::super::live_sync::remap_selected_target(
                &mut self.inspector.selected_target,
                &rename_map,
            );
            for tab in self.view_tabs.values_mut() {
                if let Some((new_scope, old_id, new_id)) =
                    super::super::live_sync::remap_view_scope(&tab.scope, &rename_map)
                {
                    if tab.title == old_id.short_name() {
                        tab.title = new_id.short_name().to_string();
                    }
                    tab.scope = new_scope;
                }
                super::super::live_sync::remap_tab_overrides(tab, &rename_map);
            }
        }

        if self.reparse.last_preview_mode == syssur_lang::LivePreviewMode::Exact
            && self.graph.resolve_part_def(&self.active_root).is_none()
            && !self.graph.top_level_parts.contains_key(&self.active_root)
        {
            if let Some(first) = self
                .graph
                .part_defs
                .keys()
                .next()
                .or_else(|| self.graph.top_level_parts.keys().next())
            {
                self.active_root = first.clone();
            }
        }

        let tab_ids: Vec<usize> = self.view_tabs.keys().copied().collect();
        let mut fallback_notice: Option<String> = None;
        for tab_id in tab_ids {
            let mut hold_frozen = false;
            if let Some(tab_mut) = self.view_tabs.get_mut(&tab_id) {
                let exists =
                    super::super::live_sync::scope_exists_in_graph(&self.graph, &tab_mut.scope);
                if exists {
                    if let Some(id) = super::super::live_sync::scope_element_id(&tab_mut.scope) {
                        tab_mut.last_valid_anchor = new_index.get(id).cloned();
                    } else {
                        tab_mut.last_valid_anchor = None;
                    }
                } else {
                    let anchor_file = tab_mut.last_valid_anchor.as_ref().map(|a| a.file.as_str());
                    let blank_rename = tab_mut.last_valid_anchor.as_ref().is_some_and(|anchor| {
                        texts.get(&anchor.file).is_some_and(|src| {
                            super::super::live_sync::source_has_blank_declaration_near(
                                src,
                                anchor.span_start,
                            )
                        })
                    });
                    let syntax_broken = blank_rename
                        || self.reparse.last_preview_mode != syssur_lang::LivePreviewMode::Exact
                        || super::super::live_sync::has_syntax_errors_for_file(
                            &self.graph,
                            anchor_file,
                        );
                    if syntax_broken {
                        // Hold tab & keep its last valid layout and anchor while editing.
                        hold_frozen = !tab_mut.layout.nodes.is_empty();
                        if hold_frozen {
                            tab_mut.preview_banner =
                                Some(crate::app::TabPreviewBanner::FrozenLastValid);
                            tab_mut.layout_dirty = false;
                        }
                    } else {
                        // Genuine deletion under valid syntax: fall back to nearest parent / Workspace.
                        let old_short = super::super::live_sync::scope_element_id(&tab_mut.scope)
                            .map(|id| id.short_name().to_string())
                            .unwrap_or_else(|| tab_mut.title.clone());
                        let (new_scope, new_title) =
                            super::super::live_sync::nearest_existing_parent_scope(
                                &self.graph,
                                &tab_mut.scope,
                            );
                        tab_mut.scope = new_scope;
                        tab_mut.title = new_title.clone();
                        tab_mut.last_valid_anchor =
                            super::super::live_sync::scope_element_id(&tab_mut.scope)
                                .and_then(|id| new_index.get(id).cloned());
                        tab_mut.needs_fit = true;
                        fallback_notice = Some(format!(
                            "Element '{old_short}' removed — switched view to '{new_title}'"
                        ));
                    }
                }

                if hold_frozen {
                    continue;
                }

                if let ViewScope::SysmlView(ref vid) = tab_mut.scope {
                    if let Some(v) = self.graph.views.get(vid) {
                        if v.layout_data != tab_mut.source_layout_raw
                            && !tab_mut.has_unsaved_layout_changes()
                        {
                            tab_mut.hydrate_from_saved_layout(v.layout_data.as_deref());
                        }
                    }
                }
                tab_mut.layout_dirty = true;
            }
            let needs_immediate = self.view_tabs.get(&tab_id).is_some_and(|tab| {
                Some(tab_id) == self.active_view_tab || tab.layout.nodes.is_empty()
            });
            if needs_immediate {
                self.rebuild_tab_layout(tab_id);
            }
        }
        if let Some(msg) = fallback_notice {
            self.status_line = msg;
        }
        self.reparse.element_index = Some(new_index);
        self.inspector.draft.invalidate();
    }

    pub(crate) fn mount_external_libraries(&mut self, files: Vec<(String, String)>) {
        if files.is_empty() {
            return;
        }
        for (name, content) in files {
            self.explorer.cached_lib_symbols.remove(&name);
            self.external_libraries.insert(name, content);
        }
        self.reparse_and_relayout();
    }

    pub(crate) fn unmount_external_library(&mut self, name: &str) {
        self.external_libraries.remove(name);
        self.explorer.cached_lib_symbols.remove(name);
        self.reparse_and_relayout();
    }

    pub(crate) fn apply_and_broadcast_text(&mut self, file: &str, new_text: &str) {
        self.apply_and_broadcast_texts(&[(file, new_text)]);
    }

    pub(crate) fn apply_and_broadcast_texts(&mut self, updates: &[(&str, &str)]) {
        let ops: Vec<(&str, Option<&str>)> = updates.iter().map(|&(f, t)| (f, Some(t))).collect();
        self.apply_and_broadcast_file_ops(&ops);
    }

    pub(crate) fn apply_and_broadcast_file_ops(&mut self, ops: &[(&str, Option<&str>)]) {
        let mut any_changed = false;
        for &(file, maybe_text) in ops {
            match maybe_text {
                Some(new_text) => {
                    if self.collab.files.contains_key(file) {
                        if let Ok(Some(delta)) = self.collab.set_file_text(file, new_text) {
                            self.has_unsaved_changes = true;
                            self.send_sync_msg(&SyncMessage::Delta {
                                file: file.to_string(),
                                bytes: delta,
                            });
                            any_changed = true;
                        }
                    } else if self.collab.open_file(file, new_text).is_ok() {
                        self.has_unsaved_changes = true;
                        if let Some(doc) = self.collab.files.get(file) {
                            if let Ok(bytes) = doc.export_snapshot() {
                                self.send_sync_msg(&SyncMessage::Delta {
                                    file: file.to_string(),
                                    bytes,
                                });
                            }
                        }
                        any_changed = true;
                    }
                }
                None => {
                    if self.collab.files.remove(file).is_some() {
                        self.has_unsaved_changes = true;
                        if self.active_file == file {
                            if let Some(next_file) = self.collab.files.keys().next().cloned() {
                                self.active_file = next_file;
                            }
                        }
                        any_changed = true;
                    }
                }
            }
        }
        if any_changed {
            self.reparse_and_relayout();
        }
    }
}

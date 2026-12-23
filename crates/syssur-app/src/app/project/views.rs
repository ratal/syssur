use super::*;

impl SyssurApp {
    pub(crate) fn open_or_focus_view(&mut self, view_id: &ElementId) {
        if let Some((&tab_id, _)) = self
            .view_tabs
            .iter()
            .find(|(_, t)| matches!(&t.scope, ViewScope::SysmlView(id) if id == view_id))
        {
            self.active_view_tab = Some(tab_id);
            self.ensure_tab_layout(tab_id);
            self.focus_center_tab(CenterTab::View(tab_id));
            return;
        }
        let (title, kind, is_textual) = self
            .graph
            .views
            .get(view_id)
            .map(|v| {
                let textual = v
                    .rendering
                    .as_deref()
                    .map(|r| r.rsplit("::").next().unwrap_or(r))
                    .is_some_and(|s| s.eq_ignore_ascii_case("asTextualNotation"));
                (v.name.clone(), v.kind, textual)
            })
            .unwrap_or_else(|| (view_id.short_name().to_string(), ViewKind::General, false));
        let tab_id = self.allocate_view_tab(title, ViewScope::SysmlView(view_id.clone()), kind);
        if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
            tab.render_as_textual = is_textual;
        }
        self.active_view_tab = Some(tab_id);
        self.center_dock
            .push_to_focused_leaf(CenterTab::View(tab_id));
        self.focus_center_tab(CenterTab::View(tab_id));
        self.reparse_and_relayout();
    }

    pub(crate) fn open_or_focus_root(&mut self, root_id: &ElementId, kind: ViewKind) {
        self.active_root = root_id.clone();
        if let Some((&tab_id, tab)) = self
            .view_tabs
            .iter_mut()
            .find(|(_, t)| matches!(&t.scope, ViewScope::AdHocRoot(id) if id == root_id))
        {
            tab.view_kind = kind;
            tab.view_mode = TabViewMode::from_view_kind(kind);
            tab.direction = default_direction_for_view(kind);
            tab.needs_fit = true;
            self.active_view_tab = Some(tab_id);
            self.focus_center_tab(CenterTab::View(tab_id));
            self.reparse_and_relayout();
            return;
        }
        let tab_id = self.allocate_view_tab(
            root_id.short_name().to_string(),
            ViewScope::AdHocRoot(root_id.clone()),
            kind,
        );
        self.active_view_tab = Some(tab_id);
        self.center_dock
            .push_to_focused_leaf(CenterTab::View(tab_id));
        self.focus_center_tab(CenterTab::View(tab_id));
        self.reparse_and_relayout();
    }

    pub(crate) fn focus_center_tab(&mut self, target: CenterTab) {
        if let Some(tab_path) = self.center_dock.find_tab(&target) {
            self.center_dock
                .set_focused_node_and_surface(tab_path.node_path());
            let _ = self.center_dock.set_active_tab(tab_path);
        } else {
            self.center_dock.push_to_focused_leaf(target);
            if let Some(tab_path) = self.center_dock.find_tab(&target) {
                self.center_dock
                    .set_focused_node_and_surface(tab_path.node_path());
                let _ = self.center_dock.set_active_tab(tab_path);
            }
        }
    }

    pub(crate) fn rebuild_tab_layout(&mut self, tab_id: usize) {
        if let Some(tab) = self.view_tabs.get(&tab_id) {
            let (input, meta) = if tab.view_mode == TabViewMode::UseCase {
                build_use_case_layout_input(&self.graph, &tab.scope, tab.direction)
            } else {
                build_layout_input_for_view(&self.graph, &tab.scope, tab.view_kind, tab.direction)
            };
            let is_broken = self.reparse.last_preview_mode != syssur_lang::LivePreviewMode::Exact;
            if let Some(tab_mut) = self.view_tabs.get_mut(&tab_id) {
                if input.nodes.is_empty() && !tab_mut.layout.nodes.is_empty() && is_broken {
                    tab_mut.layout_dirty = false;
                    tab_mut.preview_banner = Some(crate::app::TabPreviewBanner::FrozenLastValid);
                    return;
                }
                tab_mut.base_input = input;
                tab_mut.node_meta = meta;
                tab_mut.recompute_layout_only();
                tab_mut.preview_banner = match self.reparse.last_preview_mode {
                    syssur_lang::LivePreviewMode::Exact => None,
                    syssur_lang::LivePreviewMode::ShadowRepaired { .. } => {
                        Some(crate::app::TabPreviewBanner::DraftPreview)
                    }
                    syssur_lang::LivePreviewMode::RawWithSyntaxErrors { .. } => {
                        Some(crate::app::TabPreviewBanner::PartialPreview)
                    }
                };
            }
        }
    }

    pub(crate) fn ensure_tab_layout(&mut self, tab_id: usize) {
        if self.view_tabs.get(&tab_id).is_some_and(|t| t.layout_dirty) {
            self.rebuild_tab_layout(tab_id);
        }
    }

    pub(crate) fn current_lint_options(&self) -> syssur_lang::lint::LintOptions {
        syssur_lang::lint::LintOptions {
            enabled: self.settings.editor.linter_enabled,
            config_json: None,
        }
    }
}

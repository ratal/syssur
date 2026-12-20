use super::SyssurApp;
use crate::ui::inspector::SelectedTarget;
use crate::views::split_port_ref;
use syssur_cmd::SyssurCommand;
use syssur_model::{ElementId, PartUsage, RelationshipKind, Span};

fn find_part_span_rec(parts: &[&PartUsage], eid: &ElementId) -> Option<Span> {
    for p in parts {
        if &p.id == eid {
            return Some(p.span.clone());
        }
        let nested: Vec<&PartUsage> = p.nested_parts.iter().collect();
        if let Some(found) = find_part_span_rec(&nested, eid) {
            return Some(found);
        }
    }
    None
}

impl SyssurApp {
    pub(crate) fn span_for_element(&self, eid: &ElementId) -> Option<Span> {
        self.graph
            .packages
            .get(eid)
            .map(|p| p.span.clone())
            .or_else(|| self.graph.views.get(eid).map(|v| v.span.clone()))
            .or_else(|| self.graph.resolve_part_def(eid).map(|p| p.span.clone()))
            .or_else(|| self.graph.port_defs.get(eid).map(|p| p.span.clone()))
            .or_else(|| self.graph.requirements.get(eid).map(|r| r.span.clone()))
            .or_else(|| self.graph.generic_elements.get(eid).map(|g| g.span.clone()))
            .or_else(|| self.graph.top_level_parts.get(eid).map(|p| p.span.clone()))
            .or_else(|| {
                let top: Vec<&PartUsage> = self.graph.top_level_parts.values().collect();
                find_part_span_rec(&top, eid)
            })
            .or_else(|| self.graph.resolve_action(eid).map(|a| a.span.clone()))
            .or_else(|| self.graph.resolve_state(eid).map(|s| s.span.clone()))
    }

    pub(crate) fn file_for_element(&self, eid: &ElementId) -> String {
        self.span_for_element(eid)
            .map(|s| s.file)
            .unwrap_or_else(|| self.active_file.clone())
    }

    /// Returns `eid` itself if it is a package, or the nearest enclosing package in `self.graph`.
    pub(crate) fn enclosing_package_for(&self, eid: &ElementId) -> Option<ElementId> {
        if self.graph.packages.contains_key(eid) {
            return Some(eid.clone());
        }
        self.graph
            .packages
            .keys()
            .filter(|pid| eid.as_str().starts_with(&format!("{}::", pid.as_str())))
            .max_by_key(|pid| pid.as_str().len())
            .cloned()
    }

    pub(crate) fn resolve_edge_target(
        &self,
        tab_id: usize,
        index: usize,
    ) -> Option<SelectedTarget> {
        let tab = self.view_tabs.get(&tab_id)?;
        let edge = tab.layout.edges.get(index)?;
        if let Some(conn) = self
            .graph
            .connections
            .iter()
            .enumerate()
            .find(|(i, c)| format!("{}#{i}", c.id) == edge.id)
            .map(|(_, c)| c)
        {
            let (_, sp) = split_port_ref(&conn.source_path);
            let (_, tp) = split_port_ref(&conn.target_path);
            Some(SelectedTarget::Edge {
                name: conn.name.clone(),
                source: conn.source_path.clone(),
                target: conn.target_path.clone(),
                source_port: sp.map(str::to_string),
                target_port: tp.map(str::to_string),
                kind: conn.kind,
                type_name: conn
                    .interface_def
                    .as_ref()
                    .map(|d| d.short_name().to_string()),
                owner_scope: Some(conn.owner_scope.as_str().to_string()),
                trigger: None,
                guard: edge.guard.clone(),
                effect: None,
                span: (conn.span.start < conn.span.end).then(|| conn.span.clone()),
                file: conn.span.file.clone(),
            })
        } else if let Some(succ) = self
            .graph
            .successions
            .iter()
            .enumerate()
            .find(|(i, s)| format!("{}#{i}", s.id) == edge.id)
            .map(|(_, s)| s)
        {
            Some(SelectedTarget::Edge {
                name: None,
                source: succ.source.clone(),
                target: succ.target.clone(),
                source_port: None,
                target_port: None,
                kind: RelationshipKind::Succession,
                type_name: None,
                owner_scope: Some(succ.owner_scope.as_str().to_string()),
                trigger: None,
                guard: succ.guard.clone(),
                effect: None,
                span: (succ.span.start < succ.span.end).then(|| succ.span.clone()),
                file: succ.span.file.clone(),
            })
        } else if let Some(tr) = self
            .graph
            .transitions
            .iter()
            .enumerate()
            .find(|(i, t)| format!("{}#{i}", t.id) == edge.id)
            .map(|(_, t)| t)
        {
            Some(SelectedTarget::Edge {
                name: tr.name.clone(),
                source: tr.source.clone(),
                target: tr.target.clone(),
                source_port: None,
                target_port: None,
                kind: RelationshipKind::Transition,
                type_name: None,
                owner_scope: Some(tr.owner_scope.as_str().to_string()),
                trigger: tr.trigger.clone(),
                guard: tr.guard.clone(),
                effect: tr.effect.clone(),
                span: (tr.span.start < tr.span.end).then(|| tr.span.clone()),
                file: tr.span.file.clone(),
            })
        } else if let Some(link) = self
            .graph
            .trace_links
            .iter()
            .enumerate()
            .find(|(i, _)| format!("trace#{i}") == edge.id)
            .map(|(_, l)| l)
        {
            Some(SelectedTarget::Edge {
                name: None,
                source: link.target.clone(),
                target: link.requirement.as_str().to_string(),
                source_port: None,
                target_port: None,
                kind: link.kind,
                type_name: None,
                owner_scope: None,
                trigger: None,
                guard: None,
                effect: None,
                span: (link.span.start < link.span.end).then(|| link.span.clone()),
                file: link.span.file.clone(),
            })
        } else if let Some(spec) = tab.base_input.edges.iter().find(|e| e.id == edge.id) {
            Some(SelectedTarget::Edge {
                name: spec.label.clone(),
                source: spec.source_node.to_string(),
                target: spec.target_node.to_string(),
                source_port: spec.source_port.clone(),
                target_port: spec.target_port.clone(),
                kind: spec.kind,
                type_name: None,
                owner_scope: None,
                trigger: None,
                guard: spec.guard.clone(),
                effect: None,
                span: (spec.span.start < spec.span.end).then(|| spec.span.clone()),
                file: spec.span.file.clone(),
            })
        } else {
            Some(SelectedTarget::Edge {
                name: edge.label.clone(),
                source: edge.id.clone(),
                target: edge.label.clone().unwrap_or_default(),
                source_port: None,
                target_port: None,
                kind: edge.kind,
                type_name: None,
                owner_scope: None,
                trigger: None,
                guard: edge.guard.clone(),
                effect: None,
                span: None,
                file: self.active_file.clone(),
            })
        }
    }

    pub(crate) fn clear_edge_selection(&mut self) {
        self.inspector.selected_target = SelectedTarget::None;
        for tab in self.view_tabs.values_mut() {
            tab.canvas.selected_edge = None;
        }
    }

    pub(crate) fn delete_edge_target(&mut self, target: &SelectedTarget) {
        if let SelectedTarget::Edge {
            kind,
            source,
            target: dst,
            span,
            file,
            ..
        } = target
        {
            if let Some(sp) = span {
                self.execute_command(SyssurCommand::DeleteSpan {
                    file: file.clone(),
                    start: sp.start,
                    end: sp.end,
                    label: format!("{kind:?} {source} -> {dst}"),
                });
                self.clear_edge_selection();
            } else {
                self.status_line = "Cannot delete inferred connector without source span".into();
            }
        }
    }
}

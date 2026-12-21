//! Single-row clickable Scope Pill and categorized View Selector popover
//! for the diagram tab toolbar (zero extra vertical space, zero redundancy with the Left Rail).

use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::icons::{paint_icon, UiIcon};
use crate::ui::theme::ThemePalette;
use crate::views::{TabViewMode, ViewScope};
use egui::{
    vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui,
};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, PartUsage, StateNode, SysmlElementKind,
    ViewKind,
};

#[derive(Clone, Debug)]
pub(crate) struct ViewSelectorUiState {
    pub(crate) structural_open: bool,
    pub(crate) behavioural_open: bool,
    pub(crate) insight_open: bool,
    pub(crate) scope_expanded: BTreeSet<String>,
    pub(crate) scope_popup_open: BTreeMap<usize, bool>,
}

impl Default for ViewSelectorUiState {
    fn default() -> Self {
        Self {
            structural_open: true,
            behavioural_open: true,
            insight_open: true,
            scope_expanded: BTreeSet::new(),
            scope_popup_open: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScopeChild {
    pub(crate) label: String,
    pub(crate) tag: String,
    pub(crate) scope: ViewScope,
    pub(crate) preferred_mode: Option<TabViewMode>,
    pub(crate) has_children: bool,
}

const MAX_SCOPE_DRILL_DEPTH: usize = 6;

fn scope_key(scope: &ViewScope) -> String {
    match scope {
        ViewScope::Workspace => "__workspace__".to_string(),
        ViewScope::AdHocRoot(id) => format!("root:{}", id.as_str()),
        ViewScope::SysmlView(id) => format!("view:{}", id.as_str()),
    }
}

fn is_stdlib_id(graph: &DefinitionGraph, id: &ElementId) -> bool {
    let top_pkg = id.as_str().split("::").next().unwrap_or(id.as_str());
    let top_id = ElementId::new(top_pkg);
    graph
        .packages
        .get(&top_id)
        .is_some_and(|p| p.is_library && p.is_standard)
}

fn is_direct_child_id(parent: Option<&ElementId>, child: &ElementId) -> bool {
    match parent {
        None => !child.as_str().contains("::"),
        Some(pid) => child
            .as_str()
            .strip_prefix(&format!("{}::", pid.as_str()))
            .is_some_and(|rest| !rest.contains("::")),
    }
}

fn find_part_usage_by_id<'a>(parts: &'a [PartUsage], target: &ElementId) -> Option<&'a PartUsage> {
    for p in parts {
        if &p.id == target {
            return Some(p);
        }
        if let Some(found) = find_part_usage_by_id(&p.nested_parts, target) {
            return Some(found);
        }
    }
    None
}

fn find_part_usage_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a PartUsage> {
    if let Some(p) = graph.top_level_parts.get(target) {
        return Some(p);
    }
    for p in graph.top_level_parts.values() {
        if let Some(found) = find_part_usage_by_id(&p.nested_parts, target) {
            return Some(found);
        }
    }
    for def in graph.part_defs.values() {
        if let Some(found) = find_part_usage_by_id(&def.parts, target) {
            return Some(found);
        }
    }
    None
}

fn find_action_by_id<'a>(actions: &'a [ActionNode], target: &ElementId) -> Option<&'a ActionNode> {
    for a in actions {
        if &a.id == target {
            return Some(a);
        }
        if let Some(found) = find_action_by_id(&a.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_action_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a ActionNode> {
    if let Some(a) = graph.actions.get(target) {
        return Some(a);
    }
    for a in graph.actions.values() {
        if let Some(found) = find_action_by_id(&a.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_state_by_id<'a>(states: &'a [StateNode], target: &ElementId) -> Option<&'a StateNode> {
    for s in states {
        if &s.id == target {
            return Some(s);
        }
        if let Some(found) = find_state_by_id(&s.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_state_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a StateNode> {
    if let Some(s) = graph.states.get(target) {
        return Some(s);
    }
    for s in graph.states.values() {
        if let Some(found) = find_state_by_id(&s.children, target) {
            return Some(found);
        }
    }
    None
}

fn generic_scope_tag(kind: SysmlElementKind) -> Option<&'static str> {
    match kind {
        SysmlElementKind::Comment
        | SysmlElementKind::Alias
        | SysmlElementKind::Attribute
        | SysmlElementKind::TextualRep => None,
        SysmlElementKind::Enum => Some("enum"),
        SysmlElementKind::Item => Some("item"),
        SysmlElementKind::Occurrence => Some("occ"),
        SysmlElementKind::Connection => Some("conn"),
        SysmlElementKind::Interface => Some("iface"),
        SysmlElementKind::Allocation => Some("alloc"),
        SysmlElementKind::Flow => Some("flow"),
        SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint => Some("constraint"),
        SysmlElementKind::Concern => Some("concern"),
        SysmlElementKind::Calc => Some("calc"),
        SysmlElementKind::Case => Some("case"),
        SysmlElementKind::UseCase | SysmlElementKind::IncludeUseCase => Some("use case"),
        SysmlElementKind::AnalysisCase => Some("analysis"),
        SysmlElementKind::VerificationCase => Some("verify"),
        SysmlElementKind::Viewpoint => Some("viewpoint"),
        SysmlElementKind::Rendering => Some("rendering"),
        SysmlElementKind::Metadata => Some("metadata"),
        SysmlElementKind::Filter => Some("filter"),
        SysmlElementKind::PerformAction => Some("perform"),
        SysmlElementKind::AcceptAction => Some("accept"),
        SysmlElementKind::SendAction => Some("send"),
        SysmlElementKind::AssignAction => Some("assign"),
        SysmlElementKind::TerminateAction => Some("terminate"),
        SysmlElementKind::IfAction => Some("if"),
        SysmlElementKind::LoopAction => Some("loop"),
        SysmlElementKind::ExhibitState => Some("exhibit"),
        SysmlElementKind::Subject => Some("subject"),
        SysmlElementKind::Actor => Some("actor"),
        SysmlElementKind::Stakeholder => Some("stakeholder"),
        SysmlElementKind::EventOccurrence => Some("event"),
        SysmlElementKind::Timeslice => Some("timeslice"),
        SysmlElementKind::Snapshot => Some("snapshot"),
        SysmlElementKind::RefUsage => Some("ref"),
    }
}

fn scope_direct_children_raw(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<(String, String, ViewScope, Option<TabViewMode>)> {
    let mut out: Vec<(String, String, ViewScope, Option<TabViewMode>)> = Vec::new();
    let mut seen: BTreeSet<ElementId> = BTreeSet::new();

    if let ViewScope::SysmlView(vid) = scope {
        if let Some(view) = graph.views.get(vid) {
            let mut children: Vec<_> = view.child_views.iter().collect();
            children.sort_by(|a, b| a.as_str().cmp(b.as_str()));
            for cid in children {
                if !seen.insert(cid.clone()) {
                    continue;
                }
                let (label, mode) = match graph.views.get(cid) {
                    Some(cv) => (cv.name.clone(), Some(TabViewMode::from_view_kind(cv.kind))),
                    None => (cid.short_name().to_string(), None),
                };
                out.push((
                    label,
                    "view".to_string(),
                    ViewScope::SysmlView(cid.clone()),
                    mode,
                ));
            }
        }
        return out;
    }

    let parent: Option<&ElementId> = match scope {
        ViewScope::Workspace => None,
        ViewScope::AdHocRoot(id) => Some(id),
        ViewScope::SysmlView(_) => unreachable!(),
    };

    // 1. Non-stdlib packages.
    let mut pkgs: Vec<_> = graph
        .packages
        .values()
        .filter(|p| !(p.is_library && p.is_standard))
        .filter(|p| is_direct_child_id(parent, &p.id))
        .filter(|p| !is_stdlib_id(graph, &p.id))
        .collect();
    pkgs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for p in pkgs {
        if seen.insert(p.id.clone()) {
            out.push((
                p.name.clone(),
                "pkg".to_string(),
                ViewScope::AdHocRoot(p.id.clone()),
                None,
            ));
        }
    }

    // 2. Declared view usages.
    let mut views: Vec<_> = graph
        .views
        .values()
        .filter(|v| v.is_usage)
        .filter(|v| is_direct_child_id(parent, &v.id))
        .filter(|v| !is_stdlib_id(graph, &v.id))
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for v in views {
        if seen.insert(v.id.clone()) {
            out.push((
                v.name.clone(),
                "view".to_string(),
                ViewScope::SysmlView(v.id.clone()),
                Some(TabViewMode::from_view_kind(v.kind)),
            ));
        }
    }

    // 3. Part definitions.
    let mut part_defs: Vec<_> = graph
        .part_defs
        .values()
        .filter(|d| is_direct_child_id(parent, &d.id))
        .filter(|d| !is_stdlib_id(graph, &d.id))
        .collect();
    part_defs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for d in part_defs {
        if seen.insert(d.id.clone()) {
            out.push((
                d.name.clone(),
                "part def".to_string(),
                ViewScope::AdHocRoot(d.id.clone()),
                None,
            ));
        }
    }

    // 4. Part usages (top-level or nested inside a PartDef/PartUsage).
    let mut part_usages: Vec<&PartUsage> = graph
        .top_level_parts
        .values()
        .filter(|p| is_direct_child_id(parent, &p.id))
        .filter(|p| !is_stdlib_id(graph, &p.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(def) = graph.part_defs.get(pid) {
            part_usages.extend(def.parts.iter());
        } else if let Some(pu) = find_part_usage_in_graph(graph, pid) {
            part_usages.extend(pu.nested_parts.iter());
        }
    }
    part_usages.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for p in part_usages {
        if seen.insert(p.id.clone()) {
            out.push((
                p.name.clone(),
                "part".to_string(),
                ViewScope::AdHocRoot(p.id.clone()),
                None,
            ));
        }
    }

    // 5. Actions (excluding control nodes).
    let mut actions: Vec<&ActionNode> = graph
        .actions
        .values()
        .filter(|a| is_direct_child_id(parent, &a.id))
        .filter(|a| !is_stdlib_id(graph, &a.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(act) = find_action_in_graph(graph, pid) {
            actions.extend(
                act.children
                    .iter()
                    .filter(|c| c.kind == ActionNodeKind::Action),
            );
        }
    }
    actions.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for a in actions {
        if seen.insert(a.id.clone()) {
            out.push((
                a.name.clone(),
                "action".to_string(),
                ViewScope::AdHocRoot(a.id.clone()),
                None,
            ));
        }
    }

    // 6. States.
    let mut states: Vec<&StateNode> = graph
        .states
        .values()
        .filter(|s| is_direct_child_id(parent, &s.id))
        .filter(|s| !is_stdlib_id(graph, &s.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(st) = find_state_in_graph(graph, pid) {
            states.extend(st.children.iter());
        }
    }
    states.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for s in states {
        if seen.insert(s.id.clone()) {
            out.push((
                s.name.clone(),
                "state".to_string(),
                ViewScope::AdHocRoot(s.id.clone()),
                None,
            ));
        }
    }

    // 7. Sequences.
    let mut seqs: Vec<_> = graph
        .sequences
        .values()
        .filter(|s| is_direct_child_id(parent, &s.id))
        .filter(|s| !is_stdlib_id(graph, &s.id))
        .collect();
    seqs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for s in seqs {
        if seen.insert(s.id.clone()) {
            out.push((
                s.name.clone(),
                "seq".to_string(),
                ViewScope::AdHocRoot(s.id.clone()),
                None,
            ));
        }
    }

    // 8. Requirements.
    let mut reqs: Vec<_> = graph
        .requirements
        .values()
        .filter(|r| is_direct_child_id(parent, &r.id))
        .filter(|r| !is_stdlib_id(graph, &r.id))
        .collect();
    reqs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for r in reqs {
        if seen.insert(r.id.clone()) {
            out.push((
                r.name.clone(),
                "req".to_string(),
                ViewScope::AdHocRoot(r.id.clone()),
                None,
            ));
        }
    }

    // 9. Generic scope-worthy elements.
    let mut generics: Vec<_> = graph
        .generic_elements
        .values()
        .filter(|g| is_direct_child_id(parent, &g.id))
        .filter(|g| !is_stdlib_id(graph, &g.id))
        .filter_map(|g| generic_scope_tag(g.kind).map(|tag| (g, tag)))
        .collect();
    generics.sort_by(|a, b| a.0.name.cmp(&b.0.name).then_with(|| a.0.id.cmp(&b.0.id)));
    for (g, tag) in generics {
        if seen.insert(g.id.clone()) {
            out.push((
                g.name.clone(),
                tag.to_string(),
                ViewScope::AdHocRoot(g.id.clone()),
                None,
            ));
        }
    }

    out
}

fn scope_has_children(graph: &DefinitionGraph, scope: &ViewScope) -> bool {
    !scope_direct_children_raw(graph, scope).is_empty()
}

/// Returns direct drill-down children for `scope` in the Scope Path popover.
pub(crate) fn scope_direct_children(graph: &DefinitionGraph, scope: &ViewScope) -> Vec<ScopeChild> {
    scope_direct_children_raw(graph, scope)
        .into_iter()
        .map(|(label, tag, child_scope, preferred_mode)| {
            let has_children = scope_has_children(graph, &child_scope);
            ScopeChild {
                label,
                tag,
                scope: child_scope,
                preferred_mode,
                has_children,
            }
        })
        .collect()
}

struct ViewOption {
    mode: TabViewMode,
    icon: UiIcon,
    title_key: TextKey,
    desc_key: TextKey,
}

const STRUCTURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::General,
        icon: UiIcon::ViewGeneral,
        title_key: TextKey::General,
        desc_key: TextKey::ViewDescGeneral,
    },
    ViewOption {
        mode: TabViewMode::Interconnection,
        icon: UiIcon::ViewInterconnection,
        title_key: TextKey::Interconnection,
        desc_key: TextKey::ViewDescInterconnection,
    },
    ViewOption {
        mode: TabViewMode::Geometry,
        icon: UiIcon::ViewGeometry,
        title_key: TextKey::Geometry,
        desc_key: TextKey::ViewDescGeometry,
    },
];

const BEHAVIOURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::ActionFlow,
        icon: UiIcon::ViewActionFlow,
        title_key: TextKey::ActionFlow,
        desc_key: TextKey::ViewDescActionFlow,
    },
    ViewOption {
        mode: TabViewMode::StateTransition,
        icon: UiIcon::ViewState,
        title_key: TextKey::StateTransition,
        desc_key: TextKey::ViewDescStateTransition,
    },
    ViewOption {
        mode: TabViewMode::Sequence,
        icon: UiIcon::ViewSequence,
        title_key: TextKey::Sequence,
        desc_key: TextKey::ViewDescSequence,
    },
    ViewOption {
        mode: TabViewMode::UseCase,
        icon: UiIcon::ViewUseCase,
        title_key: TextKey::UseCase,
        desc_key: TextKey::ViewDescUseCase,
    },
];

const INSIGHT_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::Grid,
        icon: UiIcon::ViewGrid,
        title_key: TextKey::Grid,
        desc_key: TextKey::ViewDescGrid,
    },
    ViewOption {
        mode: TabViewMode::Heatmap,
        icon: UiIcon::ViewHeatmap,
        title_key: TextKey::Heatmap,
        desc_key: TextKey::ViewDescHeatmap,
    },
    ViewOption {
        mode: TabViewMode::Flow,
        icon: UiIcon::ViewFlow,
        title_key: TextKey::Flow,
        desc_key: TextKey::ViewDescFlow,
    },
    ViewOption {
        mode: TabViewMode::Analytics,
        icon: UiIcon::ViewAnalytics,
        title_key: TextKey::Analytics,
        desc_key: TextKey::ViewDescAnalytics,
    },
];

pub(crate) fn view_mode_meta(mode: TabViewMode) -> (UiIcon, TextKey) {
    for opt in STRUCTURAL_OPTIONS
        .iter()
        .chain(BEHAVIOURAL_OPTIONS.iter())
        .chain(INSIGHT_OPTIONS.iter())
    {
        if opt.mode == mode {
            return (opt.icon, opt.title_key);
        }
    }
    (UiIcon::Explorer, TextKey::Browser)
}

/// Builds the clickable containment chain for the active scope:
/// `(display_label, kind_tag, target_scope)`.
pub(crate) fn scope_ancestor_chain(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<(String, String, ViewScope)> {
    let mut chain = vec![(
        "Workspace".to_string(),
        "all".to_string(),
        ViewScope::Workspace,
    )];
    let target_id = match scope {
        ViewScope::Workspace => return chain,
        ViewScope::AdHocRoot(id) | ViewScope::SysmlView(id) => id,
    };
    let parts: Vec<&str> = target_id.as_str().split("::").collect();
    let mut acc = String::new();
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            acc.push_str("::");
        }
        acc.push_str(part);
        let eid = ElementId::new(&acc);
        let is_last = idx + 1 == parts.len();
        let (tag, node_scope) = if is_last && matches!(scope, ViewScope::SysmlView(_)) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.packages.contains_key(&eid) {
            ("pkg".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.views.contains_key(&eid) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.part_defs.contains_key(&eid) {
            ("part def".to_string(), ViewScope::AdHocRoot(eid))
        } else if find_part_usage_in_graph(graph, &eid).is_some() {
            ("part".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.requirements.contains_key(&eid) {
            ("req".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.actions.contains_key(&eid) || find_action_in_graph(graph, &eid).is_some() {
            ("action".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.states.contains_key(&eid) || find_state_in_graph(graph, &eid).is_some() {
            ("state".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.sequences.contains_key(&eid) {
            ("seq".to_string(), ViewScope::AdHocRoot(eid))
        } else {
            ("elem".to_string(), ViewScope::AdHocRoot(eid))
        };
        chain.push(((*part).to_string(), tag, node_scope));
    }
    chain
}

fn kind_short_label(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::General => "General",
        ViewKind::Interconnection => "Interconn.",
        ViewKind::ActionFlow => "Action",
        ViewKind::StateTransition => "State",
        ViewKind::Sequence => "Sequence",
        ViewKind::Geometry => "Geometry",
        ViewKind::Grid => "Grid",
        ViewKind::Browser => "Browser",
    }
}

fn pill_button(
    ui: &mut Ui,
    id: egui::Id,
    icon: UiIcon,
    label: &str,
    is_open: bool,
    accent_style: bool,
    palette: &ThemePalette,
) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), palette.text_primary);
    let w = (galley.size().x + 48.0).clamp(96.0, 220.0);
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let _ = id;

    if ui.is_rect_visible(rect) {
        let fill = if accent_style || is_open {
            palette.accent_soft
        } else if resp.hovered() {
            palette.elevated_bg
        } else {
            palette.input_bg
        };
        let border = if accent_style || is_open {
            palette.accent
        } else if resp.hovered() {
            palette.text_muted.gamma_multiply(0.6)
        } else {
            palette.border_hairline
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let icon_color = if accent_style || is_open {
            palette.accent
        } else {
            palette.text_muted
        };
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
            vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, icon_color);
        let text_max = (w - 46.0).max(36.0);
        let text_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 5.0, rect.top()),
            Pos2::new(icon_rect.right() + 5.0 + text_max, rect.bottom()),
        );
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(text_rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            palette.text_primary,
        );
        let chev = if is_open { "▴" } else { "▾" };
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::CENTER_CENTER,
            chev,
            FontId::proportional(11.0),
            palette.text_muted,
        );
    }
    resp
}

fn dynamic_popup_max_height(ctx: &egui::Context, anchor_rect: Rect) -> f32 {
    let vp = ctx.content_rect();
    let below = vp.bottom() - anchor_rect.bottom() - 24.0;
    let above = anchor_rect.top() - vp.top() - 24.0;
    below.max(above).clamp(220.0, 640.0)
}

struct ScopeRowParams<'a> {
    depth: usize,
    label: &'a str,
    tag: &'a str,
    is_active: bool,
    in_chain: bool,
    has_children: bool,
    is_expanded: bool,
    child_count: usize,
}

enum ScopeRowOutcome {
    None,
    ToggleExpand,
    Select,
}

fn render_scope_row(
    ui: &mut Ui,
    params: &ScopeRowParams<'_>,
    locale: Locale,
    palette: &ThemePalette,
) -> ScopeRowOutcome {
    let row_w = ui.available_width().max(240.0);
    let row_h = 22.0;
    let indent_px = (params.depth as f32 * 12.0).min(72.0);
    let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());

    let chev_w = 18.0;
    let chev_rect = Rect::from_min_size(
        Pos2::new(row_rect.left() + indent_px, row_rect.top() + 1.0),
        vec2(chev_w, row_h - 2.0),
    );
    let body_rect = Rect::from_min_max(Pos2::new(chev_rect.right(), row_rect.top()), row_rect.max);

    let mut outcome = ScopeRowOutcome::None;
    let body_resp = ui.interact(
        body_rect,
        ui.scope_id()
            .with(("scope_row_body", params.depth, params.label, params.tag)),
        Sense::click(),
    );
    let chev_resp = if params.has_children {
        let r = ui.interact(
            chev_rect,
            ui.scope_id()
                .with(("scope_row_chev", params.depth, params.label, params.tag)),
            Sense::click(),
        );
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let tip = tr_args(
            locale,
            "scope-drill-down-tip",
            &[
                ("name", FluentValue::from(params.label)),
                ("count", FluentValue::from(params.child_count)),
            ],
        );
        Some(r.on_hover_text(tip))
    } else {
        None
    };

    if body_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if ui.is_rect_visible(row_rect) {
        if params.is_active {
            ui.painter().rect_filled(row_rect, 4.0, palette.accent_soft);
        } else if body_resp.hovered() {
            ui.painter().rect_filled(row_rect, 4.0, palette.elevated_bg);
        }

        if let Some(ref cr) = chev_resp {
            if cr.hovered() {
                ui.painter()
                    .rect_filled(chev_rect, 3.0, palette.accent_soft);
            }
            let chev_glyph = if params.is_expanded { "▾" } else { ">" };
            let chev_color = if params.is_expanded || cr.hovered() {
                palette.accent
            } else {
                palette.text_muted
            };
            ui.painter().text(
                chev_rect.center(),
                Align2::CENTER_CENTER,
                chev_glyph,
                FontId::proportional(11.5),
                chev_color,
            );
        }

        if params.is_active {
            ui.painter().circle_filled(
                Pos2::new(body_rect.left() + 6.0, body_rect.center().y),
                3.0,
                palette.accent,
            );
        }

        let tag_galley = ui.painter().layout_no_wrap(
            params.tag.to_string(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
        let text_left = body_rect.left() + if params.is_active { 14.0 } else { 4.0 };
        let text_right = (body_rect.right() - tag_galley.size().x - 14.0).max(text_left + 20.0);
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, body_rect.top()),
            Pos2::new(text_right, body_rect.bottom()),
        );
        let text_color = if params.is_active || params.in_chain {
            palette.accent
        } else {
            palette.text_primary
        };
        ui.painter().with_clip_rect(text_clip).text(
            Pos2::new(text_left, body_rect.center().y),
            Align2::LEFT_CENTER,
            params.label,
            FontId::proportional(12.0),
            text_color,
        );
        ui.painter().galley(
            Pos2::new(
                body_rect.right() - tag_galley.size().x - 8.0,
                body_rect.center().y - tag_galley.size().y * 0.5,
            ),
            tag_galley,
            palette.text_muted,
        );
    }

    if chev_resp.is_some_and(|r| r.clicked()) {
        outcome = ScopeRowOutcome::ToggleExpand;
    } else if body_resp.clicked() {
        outcome = ScopeRowOutcome::Select;
    }
    outcome
}

struct ScopeTreeCtx<'a> {
    graph: &'a DefinitionGraph,
    current_scope: &'a ViewScope,
    chain_keys: &'a BTreeSet<String>,
    locale: Locale,
    palette: &'a ThemePalette,
}

fn render_scope_children_tree(
    ui: &mut Ui,
    ctx: &ScopeTreeCtx<'_>,
    parent_scope: &ViewScope,
    depth: usize,
    expanded: &mut BTreeSet<String>,
) -> Option<(ViewScope, Option<TabViewMode>, String)> {
    if depth > MAX_SCOPE_DRILL_DEPTH {
        return None;
    }
    let children = scope_direct_children(ctx.graph, parent_scope);
    let mut picked = None;
    for child in children {
        let key = scope_key(&child.scope);
        let is_expanded = expanded.contains(&key);
        let child_count = if child.has_children {
            scope_direct_children_raw(ctx.graph, &child.scope).len()
        } else {
            0
        };
        ui.push_id(&key, |ui| {
            let outcome = render_scope_row(
                ui,
                &ScopeRowParams {
                    depth,
                    label: &child.label,
                    tag: &child.tag,
                    is_active: &child.scope == ctx.current_scope,
                    in_chain: ctx.chain_keys.contains(&key),
                    has_children: child.has_children,
                    is_expanded,
                    child_count,
                },
                ctx.locale,
                ctx.palette,
            );
            match outcome {
                ScopeRowOutcome::ToggleExpand => {
                    if !expanded.remove(&key) {
                        expanded.insert(key.clone());
                    }
                    ui.ctx().request_repaint();
                }
                ScopeRowOutcome::Select => {
                    picked = Some((
                        child.scope.clone(),
                        child.preferred_mode,
                        child.label.clone(),
                    ));
                }
                ScopeRowOutcome::None => {}
            }
            if expanded.contains(&key) && picked.is_none() {
                if let Some(sub) =
                    render_scope_children_tree(ui, ctx, &child.scope, depth + 1, expanded)
                {
                    picked = Some(sub);
                }
            }
        });
        if picked.is_some() {
            break;
        }
    }
    picked
}

/// Renders the compact clickable Scope Pill opening ancestor path with `>` drill-down
/// + declared SysML `view`s.
pub(crate) fn show_scope_pill(
    ui: &mut Ui,
    tab_id: usize,
    graph: &DefinitionGraph,
    current_scope: &ViewScope,
    selector_state: &mut ViewSelectorUiState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<(ViewScope, Option<TabViewMode>, String)> {
    let scope_label = match current_scope {
        ViewScope::SysmlView(id) | ViewScope::AdHocRoot(id) => id.short_name().to_string(),
        ViewScope::Workspace => "Workspace".to_string(),
    };
    let popup_id = ui.scope_id().with(("scope_pill_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let was_open = selector_state
        .scope_popup_open
        .insert(tab_id, is_open)
        .unwrap_or(false);
    if is_open && !was_open {
        selector_state.scope_expanded.clear();
    }

    let btn = pill_button(
        ui,
        popup_id,
        UiIcon::ScopePin,
        &scope_label,
        is_open,
        false,
        palette,
    );
    let max_popup_h = dynamic_popup_max_height(ui.ctx(), btn.rect);
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(310.0)
        .show(|ui| {
            ScrollArea::vertical()
                .min_scrolled_height(max_popup_h)
                .max_height(max_popup_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(locale, TextKey::ScopePathHeader))
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.add_space(2.0);
                    let chain = scope_ancestor_chain(graph, current_scope);
                    let chain_keys: BTreeSet<String> =
                        chain.iter().map(|(_, _, sc)| scope_key(sc)).collect();
                    let tree_ctx = ScopeTreeCtx {
                        graph,
                        current_scope,
                        chain_keys: &chain_keys,
                        locale,
                        palette,
                    };
                    for (depth, (label, tag, scope_target)) in chain.into_iter().enumerate() {
                        let is_active = &scope_target == current_scope;
                        let key = scope_key(&scope_target);
                        let child_count = scope_direct_children_raw(graph, &scope_target).len();
                        let has_children = child_count > 0;
                        let is_expanded = selector_state.scope_expanded.contains(&key);
                        let disp = if depth == 0 {
                            tr(locale, TextKey::ScopeWorkspaceAll).to_string()
                        } else {
                            label.clone()
                        };
                        ui.push_id(("chain", &key), |ui| {
                            let outcome = render_scope_row(
                                ui,
                                &ScopeRowParams {
                                    depth,
                                    label: &disp,
                                    tag: &tag,
                                    is_active,
                                    in_chain: true,
                                    has_children,
                                    is_expanded,
                                    child_count,
                                },
                                locale,
                                palette,
                            );
                            match outcome {
                                ScopeRowOutcome::ToggleExpand => {
                                    if !selector_state.scope_expanded.remove(&key) {
                                        selector_state.scope_expanded.insert(key.clone());
                                    }
                                    ui.ctx().request_repaint();
                                }
                                ScopeRowOutcome::Select => {
                                    picked = Some((scope_target.clone(), None, label.clone()));
                                    selector_state.scope_expanded.clear();
                                    ui.close();
                                }
                                ScopeRowOutcome::None => {}
                            }
                            if selector_state.scope_expanded.contains(&key) && picked.is_none() {
                                if let Some(sub) = render_scope_children_tree(
                                    ui,
                                    &tree_ctx,
                                    &scope_target,
                                    depth + 1,
                                    &mut selector_state.scope_expanded,
                                ) {
                                    picked = Some(sub);
                                    selector_state.scope_expanded.clear();
                                    ui.close();
                                }
                            }
                        });
                        if picked.is_some() {
                            break;
                        }
                    }

                    let mut views: Vec<_> = graph.views.values().filter(|v| v.is_usage).collect();
                    views.sort_by(|a, b| a.id.cmp(&b.id));
                    if !views.is_empty() {
                        ui.add_space(4.0);
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "{} ({})",
                                tr(locale, TextKey::ScopeDeclaredViews),
                                views.len()
                            ))
                            .small()
                            .strong()
                            .color(palette.text_muted),
                        );
                        ui.add_space(2.0);
                        for v in views {
                            let target_scope = ViewScope::SysmlView(v.id.clone());
                            let is_active = &target_scope == current_scope;
                            let pkg =
                                v.id.as_str()
                                    .rsplit_once("::")
                                    .map(|(p, _)| p.rsplit("::").next().unwrap_or(p))
                                    .unwrap_or("");
                            let (rect, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width().max(220.0), 23.0),
                                Sense::click(),
                            );
                            if ui.is_rect_visible(rect) {
                                if is_active {
                                    ui.painter().rect_filled(rect, 4.0, palette.accent_soft);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, 4.0, palette.elevated_bg);
                                }
                                let label = if pkg.is_empty() {
                                    v.name.clone()
                                } else {
                                    format!("{} · {pkg}", v.name)
                                };
                                ui.painter().text(
                                    Pos2::new(rect.left() + 10.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(11.5),
                                    if is_active {
                                        palette.accent
                                    } else {
                                        palette.text_primary
                                    },
                                );
                                ui.painter().text(
                                    Pos2::new(rect.right() - 8.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    kind_short_label(v.kind),
                                    FontId::proportional(10.5),
                                    palette.text_muted,
                                );
                            }
                            if resp.clicked() {
                                picked = Some((
                                    target_scope,
                                    Some(TabViewMode::from_view_kind(v.kind)),
                                    v.name.clone(),
                                ));
                                ui.close();
                            }
                        }
                    }
                });
        });

    picked
}

struct CategorySection<'a> {
    header_key: TextKey,
    cat_icon: UiIcon,
    accent: Color32,
    options: &'a [ViewOption],
}

fn render_category_section(
    ui: &mut Ui,
    section: &CategorySection<'_>,
    is_open: &mut bool,
    current_mode: TabViewMode,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let header_key = section.header_key;
    let cat_icon = section.cat_icon;
    let accent = section.accent;
    let options = section.options;
    let mut picked = None;
    let w = ui.available_width().max(280.0);
    let (hrect, hresp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(hrect) {
        if hresp.hovered() {
            ui.painter().rect_filled(hrect, 4.0, palette.elevated_bg);
        }
        let arrow = if *is_open { "▾" } else { "▸" };
        ui.painter().text(
            Pos2::new(hrect.left() + 8.0, hrect.center().y),
            Align2::LEFT_CENTER,
            arrow,
            FontId::proportional(10.5),
            palette.text_muted,
        );
        let ir = Rect::from_min_size(
            Pos2::new(hrect.left() + 20.0, hrect.center().y - 6.0),
            vec2(12.0, 12.0),
        );
        paint_icon(ui.painter(), ir, cat_icon, accent);
        ui.painter().text(
            Pos2::new(ir.right() + 6.0, hrect.center().y),
            Align2::LEFT_CENTER,
            tr(locale, header_key).to_ascii_uppercase(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
        ui.painter().text(
            Pos2::new(hrect.right() - 10.0, hrect.center().y),
            Align2::RIGHT_CENTER,
            options.len().to_string(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
    }
    if hresp.clicked() {
        *is_open = !*is_open;
    }

    if *is_open {
        for opt in options {
            let active = opt.mode == current_mode;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
            if ui.is_rect_visible(rect) {
                if active {
                    ui.painter().rect_filled(rect, 5.0, palette.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, palette.elevated_bg);
                }
                let ir = Rect::from_min_size(
                    Pos2::new(rect.left() + 14.0, rect.center().y - 8.0),
                    vec2(16.0, 16.0),
                );
                paint_icon(
                    ui.painter(),
                    ir,
                    opt.icon,
                    if active {
                        palette.accent
                    } else {
                        palette.text_muted
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 12.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.title_key),
                    FontId::proportional(12.5),
                    if active {
                        palette.accent
                    } else {
                        palette.text_primary
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 27.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.desc_key),
                    FontId::proportional(10.5),
                    palette.text_muted,
                );
                if active {
                    ui.painter().circle_filled(
                        Pos2::new(rect.right() - 12.0, rect.center().y),
                        3.2,
                        palette.accent,
                    );
                }
            }
            if resp.clicked() {
                picked = Some(opt.mode);
                ui.close();
            }
        }
    }
    picked
}

/// Renders the categorized View Selector popover trigger (`[ icon View ▾ ]`).
pub(crate) fn show_view_selector_popover(
    ui: &mut Ui,
    tab_id: usize,
    current_mode: TabViewMode,
    selector_state: &mut ViewSelectorUiState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let (active_icon, active_key) = view_mode_meta(current_mode);
    let popup_id = ui.scope_id().with(("view_selector_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let btn = pill_button(
        ui,
        popup_id,
        active_icon,
        tr(locale, active_key),
        is_open,
        true,
        palette,
    );
    let max_popup_h = dynamic_popup_max_height(ui.ctx(), btn.rect);
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(318.0)
        .show(|ui| {
            ScrollArea::vertical()
                .min_scrolled_height(max_popup_h)
                .max_height(max_popup_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatStructural,
                            cat_icon: UiIcon::ViewGeneral,
                            accent: palette.accent,
                            options: STRUCTURAL_OPTIONS,
                        },
                        &mut selector_state.structural_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                    ui.separator();
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatBehavioural,
                            cat_icon: UiIcon::ViewActionFlow,
                            accent: palette.success,
                            options: BEHAVIOURAL_OPTIONS,
                        },
                        &mut selector_state.behavioural_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                    ui.separator();
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatInsight,
                            cat_icon: UiIcon::ViewAnalytics,
                            accent: palette.warning,
                            options: INSIGHT_OPTIONS,
                        },
                        &mut selector_state.insight_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                });
        });

    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{PackageNode, Span, ViewDef};

    #[test]
    fn builds_scope_ancestor_chain_and_view_mode_round_trips() {
        let mut graph = DefinitionGraph::default();
        let pkg = ElementId::new("Pkg");
        graph.packages.insert(
            pkg.clone(),
            PackageNode {
                id: pkg.clone(),
                name: "Pkg".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let vid = ElementId::new("Pkg::overview");
        graph.views.insert(
            vid.clone(),
            ViewDef {
                id: vid.clone(),
                name: "overview".into(),
                kind: ViewKind::Interconnection,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![],
                include_relationships: vec![],
                span: Span::default(),
            },
        );

        let chain = scope_ancestor_chain(&graph, &ViewScope::SysmlView(vid.clone()));
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0].2, ViewScope::Workspace);
        assert_eq!(chain[1].2, ViewScope::AdHocRoot(pkg));
        assert_eq!(chain[2].2, ViewScope::SysmlView(vid));
        assert_eq!(chain[2].1, "view");

        assert!(TabViewMode::UseCase.is_diagram_canvas());
        assert!(!TabViewMode::Heatmap.is_diagram_canvas());
        assert!(!TabViewMode::Flow.is_diagram_canvas());
        assert!(!TabViewMode::Analytics.is_diagram_canvas());
        assert_eq!(
            TabViewMode::from_view_kind(ViewKind::Interconnection).to_view_kind(),
            ViewKind::Interconnection
        );
    }

    #[test]
    fn scope_direct_children_navigates_hierarchy_and_excludes_stdlib_and_control_nodes() {
        use syssur_model::{FeatureOrigin, PartDef, PartUsage, StateNode};

        let mut graph = DefinitionGraph::default();
        let std_pkg = ElementId::new("ScalarValues");
        graph.packages.insert(
            std_pkg.clone(),
            PackageNode {
                id: std_pkg,
                name: "ScalarValues".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: true,
                is_standard: true,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let root_pkg = ElementId::new("System");
        graph.packages.insert(
            root_pkg.clone(),
            PackageNode {
                id: root_pkg.clone(),
                name: "System".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let sub_pkg = ElementId::new("System::Sub");
        graph.packages.insert(
            sub_pkg.clone(),
            PackageNode {
                id: sub_pkg.clone(),
                name: "Sub".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let vehicle_id = ElementId::new("System::Sub::Vehicle");
        graph.part_defs.insert(
            vehicle_id.clone(),
            PartDef {
                id: vehicle_id.clone(),
                name: "Vehicle".into(),
                specializes: vec![],
                ports: vec![],
                parts: vec![PartUsage {
                    id: ElementId::new("System::Sub::Vehicle::wheel"),
                    name: "wheel".into(),
                    type_def: None,
                    multiplicity: None,
                    origin: FeatureOrigin::Owned,
                    ports: vec![],
                    nested_parts: vec![],
                    attributes: vec![],
                    owned_features: vec![],
                    doc: None,
                    span: Span::default(),
                }],
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::default(),
            },
        );
        let act_id = ElementId::new("System::Run");
        graph.actions.insert(
            act_id.clone(),
            ActionNode {
                id: act_id.clone(),
                name: "Run".into(),
                kind: ActionNodeKind::Action,
                is_def: true,
                type_def: None,
                specializes: vec![],
                params: vec![],
                detail: None,
                return_param: None,
                doc: None,
                children: vec![
                    ActionNode {
                        id: ElementId::new("System::Run::step"),
                        name: "step".into(),
                        kind: ActionNodeKind::Action,
                        is_def: false,
                        type_def: None,
                        specializes: vec![],
                        params: vec![],
                        detail: None,
                        return_param: None,
                        doc: None,
                        children: vec![],
                        span: Span::default(),
                    },
                    ActionNode {
                        id: ElementId::new("System::Run::start"),
                        name: "start".into(),
                        kind: ActionNodeKind::Start,
                        is_def: false,
                        type_def: None,
                        specializes: vec![],
                        params: vec![],
                        detail: None,
                        return_param: None,
                        doc: None,
                        children: vec![],
                        span: Span::default(),
                    },
                ],
                span: Span::default(),
            },
        );
        let st_id = ElementId::new("System::Mode");
        graph.states.insert(
            st_id.clone(),
            StateNode {
                id: st_id.clone(),
                name: "Mode".into(),
                is_def: true,
                type_def: None,
                specializes: vec![],
                is_parallel: false,
                entry_action: None,
                do_action: None,
                exit_action: None,
                owned_features: vec![],
                doc: None,
                children: vec![StateNode {
                    id: ElementId::new("System::Mode::Idle"),
                    name: "Idle".into(),
                    is_def: false,
                    type_def: None,
                    specializes: vec![],
                    is_parallel: false,
                    entry_action: None,
                    do_action: None,
                    exit_action: None,
                    owned_features: vec![],
                    doc: None,
                    children: vec![],
                    span: Span::default(),
                }],
                span: Span::default(),
            },
        );
        let parent_view = ElementId::new("System::overview");
        let child_view = ElementId::new("System::overview::detail");
        graph.views.insert(
            child_view.clone(),
            ViewDef {
                id: child_view.clone(),
                name: "detail".into(),
                kind: ViewKind::Interconnection,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![],
                include_relationships: vec![],
                span: Span::default(),
            },
        );
        graph.views.insert(
            parent_view.clone(),
            ViewDef {
                id: parent_view.clone(),
                name: "overview".into(),
                kind: ViewKind::General,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![child_view.clone()],
                include_relationships: vec![],
                span: Span::default(),
            },
        );

        let ws_children = scope_direct_children(&graph, &ViewScope::Workspace);
        assert_eq!(ws_children.len(), 1);
        assert_eq!(ws_children[0].label, "System");
        assert!(ws_children[0].has_children);

        let sys_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(root_pkg));
        let sys_labels: Vec<_> = sys_children
            .iter()
            .map(|c| (c.label.as_str(), c.tag.as_str(), c.has_children))
            .collect();
        assert_eq!(
            sys_labels,
            vec![
                ("Sub", "pkg", true),
                ("overview", "view", true),
                ("Run", "action", true),
                ("Mode", "state", true),
            ]
        );

        let veh_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(vehicle_id));
        assert_eq!(veh_children.len(), 1);
        assert_eq!(veh_children[0].label, "wheel");
        assert_eq!(veh_children[0].tag, "part");
        assert!(!veh_children[0].has_children);

        let run_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(act_id));
        assert_eq!(run_children.len(), 1);
        assert_eq!(run_children[0].label, "step");

        let mode_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(st_id));
        assert_eq!(mode_children.len(), 1);
        assert_eq!(mode_children[0].label, "Idle");

        let view_children = scope_direct_children(&graph, &ViewScope::SysmlView(parent_view));
        assert_eq!(view_children.len(), 1);
        assert_eq!(view_children[0].scope, ViewScope::SysmlView(child_view));
        assert_eq!(
            view_children[0].preferred_mode,
            Some(TabViewMode::Interconnection)
        );
    }

    #[test]
    fn scope_pill_popup_height_grows_dynamically_when_expanded() {
        let mut graph = DefinitionGraph::default();
        for i in 0..12 {
            let name = format!("Pkg{i:02}");
            let id = ElementId::new(&name);
            graph.packages.insert(
                id.clone(),
                PackageNode {
                    id,
                    name,
                    imports: vec![],
                    import_entries: vec![],
                    is_library: false,
                    is_standard: false,
                    filter_exprs: vec![],
                    filtered_members: vec![],
                    span: Span::default(),
                },
            );
        }

        let ctx = egui::Context::default();
        let palette = ThemePalette::from_visuals(&ctx.style_of(egui::Theme::Dark).visuals);
        let mut selector_state = ViewSelectorUiState::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            ..Default::default()
        };

        let mut popup_id = egui::Id::NULL;
        let run_frame = |selector_state: &mut ViewSelectorUiState,
                         popup_id_out: &mut egui::Id,
                         open_popup: bool| {
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::Panel::top("test_toolbar").show(ui, |ui| {
                    let pid = ui.scope_id().with(("scope_pill_popup", 0usize));
                    *popup_id_out = pid;
                    if open_popup {
                        egui::Popup::open_id(ui.ctx(), pid);
                    }
                    let _ = show_scope_pill(
                        ui,
                        0,
                        &graph,
                        &ViewScope::Workspace,
                        selector_state,
                        Locale::En,
                        &palette,
                    );
                });
            });
            out.textures_delta.clear();
        };

        // Initial open with collapsed Workspace row.
        run_frame(&mut selector_state, &mut popup_id, true);
        run_frame(&mut selector_state, &mut popup_id, false);
        let collapsed_h = ctx
            .read_response(popup_id)
            .expect("collapsed popup response")
            .rect
            .height();

        // Expand Workspace to reveal 12 packages.
        selector_state
            .scope_expanded
            .insert("__workspace__".to_string());
        run_frame(&mut selector_state, &mut popup_id, false);
        run_frame(&mut selector_state, &mut popup_id, false);
        let expanded_h = ctx
            .read_response(popup_id)
            .expect("expanded popup response")
            .rect
            .height();

        assert!(
            expanded_h > collapsed_h + 150.0,
            "expected popup to grow dynamically on expand (collapsed={collapsed_h}, expanded={expanded_h})"
        );
        assert!(
            expanded_h <= 660.0,
            "expected expanded popup height to stay capped within viewport (expanded={expanded_h})"
        );
    }
}

use super::*;

pub(in crate::ui::explorer) fn short_kind_tag(
    kind: SysmlElementKind,
    is_def: bool,
) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Attribute, true) => "attr def",
        (SysmlElementKind::Attribute, false) => "attr",
        (SysmlElementKind::Enum, _) => "enum def",
        (SysmlElementKind::Item, true) => "item def",
        (SysmlElementKind::Item, false) => "item",
        (SysmlElementKind::Occurrence, true) => "occ def",
        (SysmlElementKind::Occurrence, false) => "occ",
        (SysmlElementKind::Interface, true) => "iface def",
        (SysmlElementKind::Interface, false) => "iface",
        (SysmlElementKind::Allocation, true) => "alloc def",
        (SysmlElementKind::Allocation, false) => "alloc",
        (SysmlElementKind::Connection, true) => "conn def",
        (SysmlElementKind::Connection, false) => "conn",
        (SysmlElementKind::Flow, true) => "flow def",
        (SysmlElementKind::Flow, false) => "flow",
        (SysmlElementKind::Constraint, true) => "constr def",
        (SysmlElementKind::Constraint, false) => "constr",
        (SysmlElementKind::Concern, _) => "concern",
        (SysmlElementKind::Calc, true) => "calc def",
        (SysmlElementKind::Calc, false) => "calc",
        (SysmlElementKind::UseCase, true) => "use case def",
        (SysmlElementKind::UseCase, false) => "use case",
        (SysmlElementKind::AnalysisCase, _) => "analysis",
        (SysmlElementKind::VerificationCase, _) => "verif",
        (SysmlElementKind::Case, _) => "case",
        (SysmlElementKind::Viewpoint, _) => "viewpoint",
        (SysmlElementKind::Rendering, _) => "rendering",
        (SysmlElementKind::Metadata, _) => "metadata",
        (SysmlElementKind::Comment, _) => "comment",
        (SysmlElementKind::Alias, _) => "alias",
        _ => "elem",
    }
}

pub(super) fn generic_element_icon_spec(kind: SysmlElementKind) -> (CatalogCategory, &'static str) {
    match kind {
        SysmlElementKind::Attribute => (CatalogCategory::Structure, "attribute"),
        SysmlElementKind::Enum => (CatalogCategory::Structure, "enum"),
        SysmlElementKind::Item => (CatalogCategory::Structure, "item"),
        SysmlElementKind::Occurrence
        | SysmlElementKind::EventOccurrence
        | SysmlElementKind::Timeslice
        | SysmlElementKind::Snapshot
        | SysmlElementKind::RefUsage => (CatalogCategory::Structure, "occurrence"),
        SysmlElementKind::Interface
        | SysmlElementKind::Connection
        | SysmlElementKind::Allocation
        | SysmlElementKind::Flow => (CatalogCategory::PortsAndInterfaces, "interface"),
        SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint => {
            (CatalogCategory::CalcConstraintsRequirements, "constraint")
        }
        SysmlElementKind::Concern => (CatalogCategory::CalcConstraintsRequirements, "concern"),
        SysmlElementKind::Calc => (CatalogCategory::CalcConstraintsRequirements, "calc"),
        SysmlElementKind::UseCase | SysmlElementKind::IncludeUseCase => {
            (CatalogCategory::CasesAndVerification, "use case")
        }
        SysmlElementKind::AnalysisCase => (CatalogCategory::CasesAndVerification, "analysis"),
        SysmlElementKind::VerificationCase => {
            (CatalogCategory::CasesAndVerification, "verification")
        }
        SysmlElementKind::Actor => (CatalogCategory::CasesAndVerification, "actor"),
        SysmlElementKind::Case | SysmlElementKind::Subject | SysmlElementKind::Stakeholder => {
            (CatalogCategory::CasesAndVerification, "case")
        }
        SysmlElementKind::TerminateAction => (CatalogCategory::ActionsAndControl, "terminate"),
        SysmlElementKind::PerformAction
        | SysmlElementKind::AcceptAction
        | SysmlElementKind::SendAction
        | SysmlElementKind::AssignAction
        | SysmlElementKind::IfAction
        | SysmlElementKind::LoopAction => (CatalogCategory::ActionsAndControl, "action"),
        SysmlElementKind::ExhibitState => (CatalogCategory::StatesAndTransitions, "state"),
        SysmlElementKind::Viewpoint => (CatalogCategory::ViewsAndMetadata, "viewpoint"),
        SysmlElementKind::Rendering => (CatalogCategory::ViewsAndMetadata, "rendering"),
        SysmlElementKind::Metadata | SysmlElementKind::TextualRep => {
            (CatalogCategory::ViewsAndMetadata, "metadata")
        }
        SysmlElementKind::Comment => (CatalogCategory::NamespacesAndAnnotations, "comment"),
        SysmlElementKind::Alias => (CatalogCategory::NamespacesAndAnnotations, "alias"),
        SysmlElementKind::Filter => (CatalogCategory::NamespacesAndAnnotations, "filter"),
    }
}

pub(in crate::ui::explorer) const EXPLORER_INDENT_STEP: f32 = 14.0;
pub(in crate::ui::explorer) const EXPLORER_TOGGLE_W: f32 = 14.0;

pub(super) fn explorer_row_height(ui: &Ui) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    (font_id.size * 1.45).max(19.0)
}

pub(in crate::ui::explorer) fn explorer_gutter_width(depth: usize, has_toggle: bool) -> f32 {
    let base = (depth as f32) * EXPLORER_INDENT_STEP;
    if has_toggle {
        base
    } else {
        base + EXPLORER_TOGGLE_W
    }
}

pub(super) fn paint_tree_indent(ui: &mut Ui, depth: usize, row_height: f32, has_toggle: bool) {
    let gutter_w = explorer_gutter_width(depth, has_toggle);
    if gutter_w <= 0.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(gutter_w, row_height), egui::Sense::hover());
    if depth > 0 && ui.is_rect_visible(rect) {
        let guide_color = ui
            .visuals()
            .widgets
            .noninteractive
            .bg_stroke
            .color
            .gamma_multiply(0.55);
        for lvl in 0..depth {
            let x = rect.left() + (lvl as f32) * EXPLORER_INDENT_STEP + EXPLORER_TOGGLE_W * 0.5;
            ui.painter().line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                Stroke::new(1.0, guide_color),
            );
        }
    }
}

pub(super) fn paint_tree_chevron(ui: &Ui, rect: egui::Rect, openness: f32, hovered: bool) {
    let color = if hovered {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color().gamma_multiply(0.75)
    };
    let center = rect.center();
    let r = (rect.width().min(rect.height()) * 0.24).clamp(2.5, 4.5);
    let angle = std::f32::consts::FRAC_PI_2 * openness;
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let rot = |dx: f32, dy: f32| {
        egui::pos2(
            center.x + dx * cos_a - dy * sin_a,
            center.y + dx * sin_a + dy * cos_a,
        )
    };
    let pts = vec![rot(-r * 0.6, -r), rot(r * 0.85, 0.0), rot(-r * 0.6, r)];
    ui.painter()
        .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub(super) fn explorer_icon_row_inner(
    ui: &mut Ui,
    spec: ExplorerRowSpec<'_>,
    depth: usize,
    can_expand: bool,
    expanded: bool,
    navigation: &ExplorerNavigation,
) -> egui::Response {
    let ExplorerRowSpec {
        selected,
        category,
        keyword,
        is_def,
        label,
        payload,
        cut_tag,
    } = spec;
    let dimmed = cut_tag.is_some();
    let palette = ThemePalette::from_visuals(ui.visuals());
    let sense = if payload.is_some() {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let row_height = (font_id.size * 1.45).max(19.0);
    let icon_size = (font_id.size * 0.95).clamp(11.0, 22.0);
    let width = ui.available_width().max(40.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_height), sense);

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&resp, selected);
        if selected || resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
        }
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 3.0, rect.center().y - icon_size * 0.5),
            egui::vec2(icon_size, icon_size),
        );
        paint_kind_icon(ui.painter(), icon_rect, category, keyword, is_def, false);
        let text_color = if dimmed {
            palette.text_muted.gamma_multiply(0.75)
        } else {
            visuals.text_color()
        };
        let muted_color = palette.text_muted;
        let mut job = egui::text::LayoutJob::default();
        if let Some((head, type_suffix)) = label.split_once(" : ") {
            job.append(
                head,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: text_color,
                    ..Default::default()
                },
            );
            job.append(
                &format!(" : {type_suffix}"),
                0.0,
                egui::TextFormat {
                    font_id,
                    color: muted_color,
                    ..Default::default()
                },
            );
        } else {
            job.append(
                &label,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: text_color,
                    ..Default::default()
                },
            );
        }
        if let Some(tag) = cut_tag {
            job.append(
                &format!(" {tag}"),
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(11.0),
                    color: muted_color,
                    ..Default::default()
                },
            );
        }
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let galley_pos = egui::pos2(
            icon_rect.right() + 4.0,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(galley_pos, galley, text_color);
    }

    record_visible_row(
        &resp,
        payload.clone(),
        depth,
        can_expand,
        expanded,
        ui,
        navigation,
    );
    if let Some(p) = payload {
        let tip = p.as_str().to_string();
        resp.dnd_set_drag_payload(p);
        return resp.on_hover_text(tip);
    }
    resp
}

pub(super) fn explorer_icon_row(
    ui: &mut Ui,
    depth: usize,
    spec: ExplorerRowSpec<'_>,
    navigation: &ExplorerNavigation,
) -> egui::Response {
    let row_height = explorer_row_height(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        paint_tree_indent(ui, depth, row_height, false);
        explorer_icon_row_inner(ui, spec, depth, false, false, navigation)
    })
    .inner
}

pub(super) fn explorer_collapsing_with_icon(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    default_open: bool,
    depth: usize,
    spec: ExplorerRowSpec<'_>,
    navigation: ExplorerNavigation,
    add_body: impl FnOnce(&mut Ui),
) -> egui::Response {
    let id = ui.make_persistent_id(id_salt);
    let row_height = explorer_row_height(ui);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let row_id = spec.payload.as_ref();
    let mut requested_open = navigation.open_override;
    if let (Some(row_id), Some((target, open))) = (row_id, navigation.node_open.as_ref()) {
        if row_id == target {
            requested_open = Some(*open);
        }
    }
    if navigation.filter_active
        || row_id.is_some_and(|row_id| {
            navigation.reveal_target.as_ref().is_some_and(|target| {
                target == row_id
                    || target
                        .as_str()
                        .starts_with(&format!("{}::", row_id.as_str()))
            })
        })
    {
        requested_open = Some(true);
    }
    if let Some(open) = requested_open {
        state.set_open(open);
    }
    let expanded = state.is_open();
    let header_resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            paint_tree_indent(ui, depth, row_height, true);
            let (toggle_rect, toggle_resp) = ui.allocate_exact_size(
                egui::vec2(EXPLORER_TOGGLE_W, row_height),
                egui::Sense::click(),
            );
            if toggle_resp.clicked() {
                state.toggle(ui);
            }
            paint_tree_chevron(
                ui,
                toggle_rect,
                state.openness(ui.ctx()),
                toggle_resp.hovered(),
            );
            explorer_icon_row_inner(ui, spec, depth, true, expanded, &navigation)
        })
        .inner;
    state.show_body_unindented(ui, add_body);
    state.store(ui.ctx());
    header_resp
}

pub(super) fn record_visible_row(
    response: &egui::Response,
    payload: Option<ElementId>,
    depth: usize,
    can_expand: bool,
    expanded: bool,
    ui: &mut Ui,
    navigation: &ExplorerNavigation,
) {
    let Some(id) = payload else {
        return;
    };
    if response.clicked() {
        response.request_focus();
        *navigation.row_focus_request.borrow_mut() = Some(id.clone());
    }
    if navigation.pending_focus.as_ref() == Some(&id) {
        response.request_focus();
    }
    let keyboard_focused = navigation.focused_id.as_ref() == Some(&id)
        || navigation.row_focus_request.borrow().as_ref() == Some(&id);
    if keyboard_focused {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            3.0,
            Stroke::new(1.0, ui.visuals().strong_text_color().gamma_multiply(0.9)),
            StrokeKind::Inside,
        );
    }
    if navigation.scroll_target.as_ref() == Some(&id) {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    navigation
        .visible_rows
        .borrow_mut()
        .push(ExplorerVisibleRow {
            id,
            depth,
            can_expand,
            expanded,
            has_focus: response.has_focus(),
        });
}

use super::*;

pub(super) fn render_explorer_part(
    ui: &mut Ui,
    part: &syssur_model::PartUsage,
    depth: usize,
    is_top_level: bool,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &part.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &part.id);
    let label = match &part.type_def {
        Some(td) => format!("part {} : {}", part.name, td.short_name()),
        None => format!("part {}", part.name),
    };
    let inspect_kind = is_top_level.then_some(ViewKind::General);
    if part.nested_parts.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::Structure,
                keyword: "part",
                is_def: false,
                label,
                payload: Some(part.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(part.id.clone());
            if is_top_level {
                actions.open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_part", part.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::Structure,
                keyword: "part",
                is_def: false,
                label,
                payload: Some(part.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &part.nested_parts {
                    render_explorer_part(ui, child, depth + 1, false, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(part.id.clone());
            if is_top_level {
                actions.open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &header_resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            actions,
        );
    }
}

pub(super) fn render_explorer_action(
    ui: &mut Ui,
    act: &ActionNode,
    depth: usize,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &act.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &act.id);
    let prefix = match act.kind {
        ActionNodeKind::Action => "action",
        ActionNodeKind::Perform => "perform",
        ActionNodeKind::Accept => "accept",
        ActionNodeKind::Send => "send",
        ActionNodeKind::Assign => "assign",
        ActionNodeKind::If => "if",
        ActionNodeKind::WhileLoop => "while",
        ActionNodeKind::ForLoop => "for",
        ActionNodeKind::Start => "start",
        ActionNodeKind::Done => "done",
        ActionNodeKind::Fork => "fork",
        ActionNodeKind::Join => "join",
        ActionNodeKind::Decide => "decide",
        ActionNodeKind::Merge => "merge",
        ActionNodeKind::Terminate => "terminate",
    };
    let label = format!("{prefix} {}", act.name);
    let inspect_kind = (!act.children.is_empty()).then_some(ViewKind::ActionFlow);
    if act.children.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::ActionsAndControl,
                keyword: prefix,
                is_def: false,
                label,
                payload: Some(act.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(act.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_act", act.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::ActionsAndControl,
                keyword: prefix,
                is_def: false,
                label,
                payload: Some(act.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &act.children {
                    render_explorer_action(ui, child, depth + 1, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(act.id.clone());
            actions.open_root_id = Some((act.id.clone(), ViewKind::ActionFlow));
        }
        explorer_element_context_menu(
            &header_resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            actions,
        );
    }
}

pub(super) fn render_explorer_state(
    ui: &mut Ui,
    st: &StateNode,
    depth: usize,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &st.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &st.id);
    let kw = if st.is_def { "state def" } else { "state" };
    let label = format!("{kw} {}", st.name);
    let inspect_kind = (!st.children.is_empty()).then_some(ViewKind::StateTransition);
    if st.children.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::StatesAndTransitions,
                keyword: "state",
                is_def: st.is_def,
                label,
                payload: Some(st.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(st.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_st", st.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::StatesAndTransitions,
                keyword: "state",
                is_def: st.is_def,
                label,
                payload: Some(st.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &st.children {
                    render_explorer_state(ui, child, depth + 1, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(st.id.clone());
            actions.open_root_id = Some((st.id.clone(), ViewKind::StateTransition));
        }
        explorer_element_context_menu(
            &header_resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            actions,
        );
    }
}

pub(in crate::ui::explorer) fn render_instance_tree_ui(
    ui: &mut Ui,
    node: &InstanceNode,
    selected: &mut Option<InstancePath>,
) {
    let badge = match &node.origin {
        FeatureOrigin::Inherited(_) => "^ ",
        FeatureOrigin::Subsetted(_) => ":> ",
        FeatureOrigin::Redefined(_) => ":>> ",
        FeatureOrigin::Owned => "",
    };
    let text = match &node.type_def {
        Some(td) => format!("{badge}{} : {}", node.label, td.short_name()),
        None => format!("{badge}{}", node.label),
    };

    if node.children.is_empty() {
        let is_sel = selected.as_ref() == Some(&node.path);
        if ui.selectable_label(is_sel, text).clicked() {
            *selected = Some(node.path.clone());
        }
    } else {
        ui.collapsing(text, |ui| {
            for child in &node.children {
                render_instance_tree_ui(ui, child, selected);
            }
        });
    }
}

use super::SyssurApp;
use crate::canvas::{CanvasAction, PortEndpoint};
use crate::io::ProjectPreset;
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use syssur_layout::{LayoutDirection, Point2};
use syssur_model::{ElementId, ViewKind};

fn optional_ptc_25_04_31_fixture() -> Option<String> {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ptc-25-04-31.sysml"),
    )
    .ok()
}

#[test]
fn code_tab_selection_follows_element_source_and_promotes_its_file() {
    let mut app = SyssurApp::default();
    app.open_imported_files(
        vec![
            (
                "models/alpha.sysml".into(),
                "package Alpha { part def Sensor; }\n".into(),
            ),
            (
                "models/beta.sysml".into(),
                "package Beta { part def Motor; }\n".into(),
            ),
        ],
        true,
    );
    app.inspector.tab = InspectorTab::Code;

    let target = ElementId::new("Beta::Motor");
    app.select_model_target(SelectedTarget::Element(target.clone()));

    assert_eq!(app.inspector.tab, InspectorTab::Code);
    assert_eq!(app.active_file, "models/beta.sysml");
    assert_eq!(
        app.inspector
            .draft
            .code_editor
            .recent_files
            .first()
            .map(String::as_str),
        Some("models/beta.sysml")
    );
    assert_eq!(
        app.inspector.selected_target,
        SelectedTarget::Element(target)
    );
    let (file, start, end) = app
        .inspector
        .draft
        .code_editor
        .pending_jump
        .as_ref()
        .expect("selection should schedule an exact source jump");
    assert_eq!(file, "models/beta.sysml");
    assert!(*start < *end);
}

#[test]
fn workspace_replace_all_is_one_history_step_and_redo_restores_all_files() {
    let mut app = SyssurApp::default();
    let first_before = "package First {\n    part def OldPart;\n    part oldPart : OldPart;\n}\n";
    let second_before = "package Second {\n    part def OldPart;\n}\n";
    app.open_imported_files(
        vec![
            ("first.sysml".into(), first_before.into()),
            ("second.sysml".into(), second_before.into()),
        ],
        true,
    );
    let expected_versions = app.collab.encode_versions();

    app.apply_workspace_replacement(
        "OldPart",
        "NewPart",
        true,
        &crate::ui::code_editor::WorkspaceReplaceTarget::All { expected_versions },
    );

    assert_eq!(app.history.entries().len(), 1);
    assert!(app.has_unsaved_changes);
    assert_eq!(
        app.collab.files["first.sysml"].text(),
        "package First {\n    part def NewPart;\n    part oldPart : NewPart;\n}\n"
    );
    assert_eq!(
        app.collab.files["second.sysml"].text(),
        "package Second {\n    part def NewPart;\n}\n"
    );
    assert!(app.status_line.contains("3 occurrence"));

    app.undo();
    assert_eq!(app.collab.files["first.sysml"].text(), first_before);
    assert_eq!(app.collab.files["second.sysml"].text(), second_before);

    app.redo();
    assert!(app.collab.files["first.sysml"].text().contains("NewPart"));
    assert!(app.collab.files["second.sysml"].text().contains("NewPart"));
}

#[test]
fn workspace_replace_all_aborts_if_any_matched_file_is_read_only() {
    let mut app = SyssurApp::default();
    let first_before = "package First { part def OldPart; }\n";
    let second_before = "package Second { part def OldPart; }\n";
    app.open_imported_files(
        vec![
            ("first.sysml".into(), first_before.into()),
            ("second.sysml".into(), second_before.into()),
        ],
        true,
    );
    app.net.conn_status = crate::app::sync::ConnStatus::Online;
    app.modals
        .governance
        .read_only_files
        .insert("second.sysml".to_string());
    let expected_versions = app.collab.encode_versions();

    app.apply_workspace_replacement(
        "OldPart",
        "NewPart",
        true,
        &crate::ui::code_editor::WorkspaceReplaceTarget::All { expected_versions },
    );

    assert_eq!(app.collab.files["first.sysml"].text(), first_before);
    assert_eq!(app.collab.files["second.sysml"].text(), second_before);
    assert!(app.history.entries().is_empty());
    assert!(app.status_line.contains("second.sysml"));
}

#[test]
fn workspace_replace_all_rejects_a_stale_confirmation_snapshot() {
    let mut app = SyssurApp::default();
    let before = "package Demo { part def OldPart; }\n";
    app.open_imported_files(vec![("model.sysml".into(), before.into())], true);
    let expected_versions = app.collab.encode_versions();
    app.collab
        .set_file_text(
            "model.sysml",
            "package Demo { part def Inserted; part def OldPart; }\n",
        )
        .expect("edit current file")
        .expect("delta");

    app.apply_workspace_replacement(
        "OldPart",
        "NewPart",
        true,
        &crate::ui::code_editor::WorkspaceReplaceTarget::All { expected_versions },
    );

    assert!(app.collab.files["model.sysml"]
        .text()
        .contains("part def OldPart"));
    assert!(app.history.entries().is_empty());
    assert!(app.status_line.contains("changed after"));
}

#[test]
fn selection_opens_details_when_code_tab_is_not_active() {
    let mut app = SyssurApp::default();
    app.open_imported_files(
        vec![(
            "models/alpha.sysml".into(),
            "package Alpha { part def Sensor; }\n".into(),
        )],
        true,
    );
    app.inspector.tab = InspectorTab::Details;

    app.select_model_target(SelectedTarget::Element(ElementId::new("Alpha::Sensor")));

    assert_eq!(app.inspector.tab, InspectorTab::Details);
    assert!(app.inspector.draft.code_editor.pending_jump.is_none());
}

#[test]
fn doorbell_and_rover_presets_build_non_empty_layouts() {
    let app_rover = SyssurApp::default();
    assert!(!app_rover.view_tabs.is_empty());
    assert!(app_rover
        .view_tabs
        .values()
        .any(|t| !t.layout.nodes.is_empty()));

    let mut app_doorbell = SyssurApp::default();
    app_doorbell.load_preset(ProjectPreset::DoorbellSystem);
    let arrival = app_doorbell
        .view_tabs
        .values()
        .find(|t| t.title == "Visitor Arrival")
        .expect("Visitor Arrival tab");
    assert_eq!(arrival.view_kind, ViewKind::ActionFlow);
    assert_eq!(arrival.direction, LayoutDirection::TopToBottom);
    assert!(!arrival.layout.nodes.is_empty());
    assert!(!arrival.layout.edges.is_empty());
}

#[test]
fn opening_ptc_25_04_31_displays_non_empty_diagram() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut app = SyssurApp::default();
    app.open_imported_files(vec![("ptc-25-04-31.sysml".into(), src)], true);
    let active_tid = app.active_view_tab.expect("active view tab after import");
    let active_tab = app.view_tabs.get(&active_tid).expect("active tab state");
    assert!(
        active_tab.layout.nodes.len() >= 5,
        "expected >= 5 diagram nodes in initial tab, got {}",
        active_tab.layout.nodes.len()
    );
    assert!(
        !active_tab.layout.edges.is_empty(),
        "expected non-empty diagram edges in initial tab"
    );

    let safety_vid = app
        .graph
        .views
        .keys()
        .find(|id| id.short_name() == "vehiclePartsTree_Safety")
        .cloned()
        .expect("vehiclePartsTree_Safety view");
    app.open_or_focus_view(&safety_vid);
    let safety_tid = app.active_view_tab.expect("safety view tab");
    let safety_tab = app.view_tabs.get(&safety_tid).expect("safety tab state");
    assert!(
        !safety_tab.layout.nodes.is_empty(),
        "expected vehiclePartsTree_Safety view to display non-empty diagram nodes"
    );
}

#[test]
fn ptc_25_04_31_all_views_and_viewpoints_switch_and_render() {
    use crate::ui::dock::CenterTab;
    use crate::views::ViewScope;

    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut app = SyssurApp::default();
    app.open_imported_files(vec![("ptc-25-04-31.sysml".into(), src)], true);

    let expected_views = [
        ("TreeView", ViewKind::General),
        ("NestedView", ViewKind::Interconnection),
        ("RelationshipView", ViewKind::General),
        ("TableView", ViewKind::General),
        ("PartsTreeView", ViewKind::General),
        ("PartsInterconnection", ViewKind::Interconnection),
        ("vehiclePartsTree_Safety", ViewKind::General),
    ];

    for (view_name, expected_kind) in expected_views {
        let vid = app
            .graph
            .views
            .keys()
            .find(|id| id.short_name() == view_name)
            .cloned()
            .unwrap_or_else(|| panic!("missing view {view_name}"));
        app.open_or_focus_view(&vid);
        let active_tid = app
            .active_view_tab
            .unwrap_or_else(|| panic!("expected active_view_tab after opening {view_name}"));
        let focused = app.center_dock.find_active_focused();
        assert!(
            matches!(focused, Some((_, CenterTab::View(tid))) if *tid == active_tid),
            "expected center_dock active tab to match {active_tid} for {view_name}"
        );
        let tab = app
            .view_tabs
            .get(&active_tid)
            .expect("active view tab state");
        assert_eq!(tab.scope, ViewScope::SysmlView(vid));
        assert_eq!(
            tab.view_kind, expected_kind,
            "unexpected ViewKind for {view_name}"
        );
        assert!(
            !tab.layout.nodes.is_empty(),
            "expected non-empty layout nodes for view {view_name}"
        );
    }

    for vp_name in ["BehaviorViewpoint", "SafetyViewpoint"] {
        let vp_id = app
            .graph
            .generic_elements
            .keys()
            .find(|id| id.short_name() == vp_name)
            .cloned()
            .unwrap_or_else(|| panic!("missing viewpoint {vp_name}"));
        app.open_or_focus_root(&vp_id, ViewKind::General);
        let active_tid = app
            .active_view_tab
            .unwrap_or_else(|| panic!("expected active_view_tab after opening {vp_name}"));
        let focused = app.center_dock.find_active_focused();
        assert!(
            matches!(focused, Some((_, CenterTab::View(tid))) if *tid == active_tid),
            "expected center_dock active tab to match {active_tid} for {vp_name}"
        );
        let tab = app
            .view_tabs
            .get(&active_tid)
            .expect("active viewpoint tab state");
        assert_eq!(tab.scope, ViewScope::AdHocRoot(vp_id));
        assert!(
            !tab.layout.nodes.is_empty(),
            "expected at least 1 layout node for viewpoint {vp_name}"
        );
    }

    // Simulate closing TreeView tab from dock and reopening via open_or_focus_view
    let tree_vid = app
        .graph
        .views
        .keys()
        .find(|id| id.short_name() == "TreeView")
        .cloned()
        .expect("TreeView id");
    let tree_tid = app
        .view_tabs
        .iter()
        .find_map(|(&tid, t)| (t.scope == ViewScope::SysmlView(tree_vid.clone())).then_some(tid))
        .expect("TreeView tab id");
    let path = app
        .center_dock
        .find_tab(&CenterTab::View(tree_tid))
        .expect("TreeView tab in dock");
    app.center_dock.remove_tab(path);
    assert!(app
        .center_dock
        .find_tab(&CenterTab::View(tree_tid))
        .is_none());

    app.open_or_focus_view(&tree_vid);
    assert_eq!(app.active_view_tab, Some(tree_tid));
    let focused = app.center_dock.find_active_focused();
    assert!(
        matches!(focused, Some((_, CenterTab::View(tid))) if *tid == tree_tid),
        "expected closed TreeView tab to be restored and activated in dock"
    );
}

#[test]
fn creating_part_def_displays_new_block_in_rover_diagram() {
    let mut app = SyssurApp::default();
    let part_def_item = crate::catalog::SYSML_V2_CATALOG
        .iter()
        .find(|item| item.id == "part_def")
        .expect("part_def catalog item");
    app.place_catalog_item(part_def_item, None, app.active_file.clone());

    let active_tid = app.active_view_tab.expect("active view tab");
    let active_tab = app.view_tabs.get(&active_tid).expect("active tab state");
    assert!(
        active_tab
            .layout
            .nodes
            .values()
            .any(|n| n.label.starts_with("NewPartDef")),
        "expected newly created part def block to appear in active diagram"
    );
}

#[test]
fn creating_part_def_at_world_pos_places_block_at_drop_point() {
    let mut app = SyssurApp::default();
    let tab_id = app.active_view_tab.expect("active view tab");
    let part_def_item = crate::catalog::SYSML_V2_CATALOG
        .iter()
        .find(|item| item.id == "part_def")
        .expect("part_def catalog item");
    let drop_world = Point2 { x: 650.0, y: 420.0 };
    let ctx = egui::Context::default();
    app.handle_canvas_action(
        tab_id,
        CanvasAction::PlaceCatalogItem {
            item: part_def_item,
            container: None,
            file: app.active_file.clone(),
            world_pos: Some(drop_world),
        },
        &ctx,
    );

    let active_tab = app.view_tabs.get(&tab_id).expect("active tab state");
    let new_node = active_tab
        .layout
        .nodes
        .values()
        .find(|n| n.label.starts_with("NewPartDef"))
        .expect("newly placed part def node");
    let cx = new_node.rect.x + new_node.rect.w * 0.5;
    let cy = new_node.rect.y + new_node.rect.h * 0.5;
    assert!(
        (cx - drop_world.x).abs() < 1.0 && (cy - drop_world.y).abs() < 1.0,
        "expected node centered at ({}, {}), got ({cx}, {cy})",
        drop_world.x,
        drop_world.y
    );
}

#[test]
fn selecting_connection_edge_populates_relationship_type_and_endpoints() {
    let mut app = SyssurApp::default();
    let (tab_id, edge_idx) = app
        .view_tabs
        .iter()
        .find_map(|(&tid, tab)| {
            tab.layout
                .edges
                .iter()
                .enumerate()
                .find(|(_, e)| !e.id.starts_with("spec#"))
                .map(|(i, _)| (tid, i))
        })
        .expect("RoverSystem view with a routed relationship edge");

    let ctx = egui::Context::default();
    app.handle_canvas_action(tab_id, CanvasAction::SelectEdge { index: edge_idx }, &ctx);

    match &app.inspector.selected_target {
        SelectedTarget::Edge {
            source,
            target,
            kind,
            owner_scope,
            file,
            ..
        } => {
            assert!(!source.is_empty(), "expected non-empty source");
            assert!(!target.is_empty(), "expected non-empty target");
            assert!(
                !source.contains('#'),
                "source should be endpoint path, got {source}"
            );
            assert!(
                owner_scope.is_some(),
                "expected owner scope on connection edge"
            );
            assert!(!file.is_empty(), "expected source file");
            let (disp, kw, _) = crate::ui::inspector::relationship_kind_info(*kind);
            assert!(!disp.is_empty() && !kw.is_empty());
        }
        other => panic!("expected SelectedTarget::Edge, got {other:?}"),
    }
}

#[test]
fn resizing_block_updates_dimensions_and_pins_anchor_corner() {
    let mut app = SyssurApp::default();
    let tab_id = app.active_view_tab.expect("active view tab");
    let (node_key, orig_rect) = {
        let tab = app.view_tabs.get(&tab_id).expect("active tab");
        let (k, n) = tab.layout.nodes.iter().next().expect("at least one node");
        (k.clone(), n.rect)
    };
    let target_w = orig_rect.w + 90.0;
    let target_h = orig_rect.h + 55.0;
    let anchor_x = orig_rect.x + orig_rect.w;
    let anchor_y = orig_rect.y + orig_rect.h;
    let ctx = egui::Context::default();

    app.handle_canvas_action(
        tab_id,
        CanvasAction::ResizeNode {
            node_key: node_key.clone(),
            width: target_w,
            height: target_h,
            anchor_x,
            anchor_y,
            anchor_right: true,
            anchor_bottom: true,
        },
        &ctx,
    );

    let resized_rect = app.view_tabs[&tab_id].layout.nodes[&node_key].rect;
    assert!(
        (resized_rect.w - target_w).abs() < 1.0 && (resized_rect.h - target_h).abs() < 1.0,
        "expected resized ({target_w}, {target_h}), got ({}, {})",
        resized_rect.w,
        resized_rect.h
    );
    assert!(
        ((resized_rect.x + resized_rect.w) - anchor_x).abs() < 1.0
            && ((resized_rect.y + resized_rect.h) - anchor_y).abs() < 1.0,
        "expected bottom-right anchor ({anchor_x}, {anchor_y}) pinned, got ({}, {})",
        resized_rect.x + resized_rect.w,
        resized_rect.y + resized_rect.h
    );

    app.handle_canvas_action(tab_id, CanvasAction::AutoLayout, &ctx);
    assert!(app.view_tabs[&tab_id].node_size_overrides.is_empty());
}

#[test]
fn deleting_selected_edge_removes_connection_from_model() {
    let mut app = SyssurApp::default();
    let initial_conns = app.graph.connections.len();
    assert!(initial_conns > 0, "default Rover preset has connections");

    let (tab_id, edge_idx) = app
        .view_tabs
        .iter()
        .find_map(|(&tid, tab)| {
            tab.layout
                .edges
                .iter()
                .enumerate()
                .find(|(_, e)| !e.id.starts_with("spec#"))
                .map(|(i, _)| (tid, i))
        })
        .expect("routed non-spec connection edge");

    let ctx = egui::Context::default();
    app.handle_canvas_action(tab_id, CanvasAction::SelectEdge { index: edge_idx }, &ctx);
    assert!(
        matches!(
            &app.inspector.selected_target,
            SelectedTarget::Edge { span: Some(_), .. }
        ),
        "selected edge should carry source span for deletion"
    );

    app.delete_selected();
    assert_eq!(
        app.graph.connections.len(),
        initial_conns - 1,
        "deleting selected edge must remove one connection from model"
    );
    assert!(matches!(
        app.inspector.selected_target,
        SelectedTarget::None
    ));
}

#[test]
fn connecting_ports_creates_connection_in_model() {
    let mut app = SyssurApp::default();
    let initial_conns = app.graph.connections.len();

    let (src_ep, dst_ep) = app
        .view_tabs
        .values()
        .find_map(|tab| {
            let mut endpoints: Vec<PortEndpoint> = Vec::new();
            for node in tab.layout.nodes.values() {
                if let Some(p) = node.ports.first() {
                    endpoints.push(PortEndpoint {
                        node_path: node.path.clone(),
                        node_label: node.label.clone(),
                        port_name: p.name.clone(),
                        port_type: p.type_label.clone(),
                        direction: p.direction,
                        is_conjugated: p.is_conjugated,
                        world_pos: egui::Pos2::new(p.anchor.x, p.anchor.y),
                    });
                }
            }
            if endpoints.len() >= 2 {
                Some((endpoints[0].clone(), endpoints[1].clone()))
            } else {
                None
            }
        })
        .expect("at least two ported nodes in Rover preset");

    app.connect_ports(src_ep, dst_ep, Some("connection".to_string()));
    assert_eq!(
        app.graph.connections.len(),
        initial_conns + 1,
        "connecting two ports must add a connection to the parsed model"
    );
}

#[test]
fn lazy_tab_relayout_defers_inactive_tab_until_activated() {
    let mut app = SyssurApp::default();
    assert!(
        app.view_tabs.len() >= 2,
        "expected multiple tabs in Rover preset"
    );

    let active_id = app.active_view_tab.expect("active view tab");
    let inactive_id = app
        .view_tabs
        .iter()
        .find(|(&id, tab)| id != active_id && !tab.layout.nodes.is_empty())
        .map(|(&id, _)| id)
        .expect("at least one inactive non-empty view tab");

    app.reparse_and_relayout();

    assert!(
        !app.view_tabs[&active_id].layout_dirty,
        "active tab must be rebuilt immediately on reparse_and_relayout"
    );
    assert!(
        app.view_tabs[&inactive_id].layout_dirty,
        "inactive non-empty tab must defer layout until activated"
    );

    app.ensure_tab_layout(inactive_id);

    assert!(
        !app.view_tabs[&inactive_id].layout_dirty,
        "ensure_tab_layout must clear layout_dirty when activated"
    );
    assert!(!app.view_tabs[&inactive_id].layout.nodes.is_empty());
}

#[test]
fn identical_reparse_reuses_analysis_and_content_change_invalidates_it() {
    let mut app = SyssurApp::default();
    let file = app.active_file.clone();
    let source = app.collab.snapshot_texts()[&file].clone();
    let initial_graph = std::sync::Arc::clone(&app.graph);
    let initial_generation = app.reparse.applied_generation;

    app.reparse_and_relayout();

    assert!(std::sync::Arc::ptr_eq(&initial_graph, &app.graph));
    assert_eq!(app.reparse.applied_generation, initial_generation);

    let changed = format!("{source}\n// coordinator invalidation\n");
    let ctx = egui::Context::default();
    app.apply_editor_text_debounced(&file, &changed, true, 1.0, &ctx);
    assert!(!std::sync::Arc::ptr_eq(&initial_graph, &app.graph));
    assert!(
        app.reparse.applied_generation > initial_generation,
        "changed editor content must publish a newer generation"
    );

    let changed_graph = std::sync::Arc::clone(&app.graph);
    let changed_generation = app.reparse.applied_generation;
    app.apply_editor_text_debounced(&file, &changed, true, 2.0, &ctx);
    assert!(std::sync::Arc::ptr_eq(&changed_graph, &app.graph));
    assert_eq!(app.reparse.applied_generation, changed_generation);
}

#[test]
fn fast_node_move_updates_rect_and_finish_reroutes_orthogonally() {
    let mut app = SyssurApp::default();
    let tab_id = app
        .view_tabs
        .iter()
        .find(|(_, tab)| !tab.layout.nodes.is_empty() && !tab.layout.edges.is_empty())
        .map(|(&id, _)| id)
        .expect("tab with nodes and edges");
    let node_key = app.view_tabs[&tab_id]
        .layout
        .nodes
        .keys()
        .next()
        .cloned()
        .expect("node key");
    let init_rect = app.view_tabs[&tab_id].layout.nodes[&node_key].rect;
    let dx = 40.0;
    let dy = 25.0;
    let ctx = egui::Context::default();

    app.handle_canvas_action(
        tab_id,
        CanvasAction::MoveNodes {
            deltas: vec![(node_key.clone(), dx, dy)],
        },
        &ctx,
    );

    let moved_rect = app.view_tabs[&tab_id].layout.nodes[&node_key].rect;
    assert!((moved_rect.x - (init_rect.x + dx)).abs() < 1e-3);
    assert!((moved_rect.y - (init_rect.y + dy)).abs() < 1e-3);
    assert!((moved_rect.w - init_rect.w).abs() < 1e-3);
    assert!((moved_rect.h - init_rect.h).abs() < 1e-3);

    let pos = app.view_tabs[&tab_id].node_positions[&node_key];
    assert!((pos.x - (init_rect.x + dx)).abs() < 1e-3);
    assert!((pos.y - (init_rect.y + dy)).abs() < 1e-3);

    app.handle_canvas_action(tab_id, CanvasAction::FinishNodeMove, &ctx);

    let final_pos = app.view_tabs[&tab_id].node_positions[&node_key];
    assert!((final_pos.x - (init_rect.x + dx)).abs() < 1e-3);
    assert!((final_pos.y - (init_rect.y + dy)).abs() < 1e-3);
    assert!(app.view_tabs[&tab_id].layout.nodes.contains_key(&node_key));
    assert!(app.view_tabs[&tab_id]
        .layout
        .edges
        .iter()
        .all(|e| e.waypoints.len() >= 2));
}

#[test]
fn nested_children_clear_parent_attributes_in_simple_vehicle_model() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut app = SyssurApp::default();
    app.open_imported_files(vec![("ptc-25-04-31.sysml".into(), src)], true);
    let vehicle_id = app
        .graph
        .top_level_parts
        .keys()
        .find(|id| id.short_name() == "vehicle_a")
        .cloned()
        .expect("vehicle_a in ptc-25-04-31 top_level_parts");
    app.open_or_focus_root(&vehicle_id, ViewKind::Interconnection);

    let tab_id = app.active_view_tab.expect("active view tab");
    app.ensure_tab_layout(tab_id);
    let tab = app.view_tabs.get(&tab_id).expect("vehicle_a tab");

    let parent_spec = tab
        .base_input
        .nodes
        .iter()
        .find(|n| n.label == "vehicle_a")
        .expect("vehicle_a LayoutNodeSpec");
    let parent_key = parent_spec.path.canonical_key();
    let parent_meta = tab.node_meta.get(&parent_key).expect("vehicle_a NodeMeta");
    assert!(
        !parent_meta.attributes.is_empty(),
        "expected vehicle_a to display attributes"
    );
    assert!(
        parent_spec.header_height > 150.0,
        "expected vehicle_a header_height > 150.0 for attributes compartment, got {}",
        parent_spec.header_height
    );

    let parent_rect = tab.layout.nodes[&parent_key].rect;
    let child_keys: Vec<String> = tab
        .base_input
        .nodes
        .iter()
        .filter(|n| n.parent.as_ref().map(|p| p.canonical_key()).as_deref() == Some(&parent_key))
        .map(|n| n.path.canonical_key())
        .collect();
    assert!(
        !child_keys.is_empty(),
        "expected vehicle_a to have nested children in Interconnection view"
    );

    for ckey in &child_keys {
        let crect = tab.layout.nodes[ckey].rect;
        assert!(
                crect.y >= parent_rect.y + parent_spec.header_height - 0.5,
                "nested child {ckey} ({crect:?}) overlaps parent header/attributes (parent={parent_rect:?}, header_height={})",
                parent_spec.header_height
            );
    }

    for i in 0..child_keys.len() {
        for j in (i + 1)..child_keys.len() {
            let a = tab.layout.nodes[&child_keys[i]].rect;
            let b = tab.layout.nodes[&child_keys[j]].rect;
            assert!(
                a.x + a.w <= b.x + 0.5
                    || b.x + b.w <= a.x + 0.5
                    || a.y + a.h <= b.y + 0.5
                    || b.y + b.h <= a.y + 0.5,
                "direct children {} ({a:?}) and {} ({b:?}) overlap",
                child_keys[i],
                child_keys[j]
            );
        }
    }
}

#[test]
fn fast_node_move_keeps_container_edges_rigid_and_single_node_edges_orthogonal() {
    let mut app = SyssurApp::default();
    let tab_id = app
        .view_tabs
        .iter()
        .find(|(_, tab)| {
            let has_container = tab.base_input.nodes.iter().any(|n| n.parent.is_some());
            has_container && !tab.layout.edges.is_empty()
        })
        .map(|(&id, _)| id)
        .expect("Rover tab with compound containers and edges");
    app.ensure_tab_layout(tab_id);

    // Part A: moving a container and all descendants translates every internal edge waypoint rigidly.
    let (pkey, desc_keys, internal_edge_ids) = {
        let tab = &app.view_tabs[&tab_id];
        let mut found = None;
        for node in &tab.base_input.nodes {
            let candidate_key = node.path.canonical_key();
            let prefix = format!("{candidate_key}/");
            let descs: Vec<String> = tab
                .base_input
                .nodes
                .iter()
                .map(|n| n.path.canonical_key())
                .filter(|k| k.starts_with(&prefix))
                .collect();
            if descs.is_empty() {
                continue;
            }
            let internal_ids: Vec<String> = tab
                .base_input
                .edges
                .iter()
                .filter(|e| {
                    let sk = e.source_node.canonical_key();
                    let dk = e.target_node.canonical_key();
                    let s_in = sk == candidate_key || sk.starts_with(&prefix);
                    let d_in = dk == candidate_key || dk.starts_with(&prefix);
                    s_in && d_in
                })
                .map(|e| e.id.clone())
                .collect();
            if !internal_ids.is_empty() {
                found = Some((candidate_key, descs, internal_ids));
                break;
            }
        }
        found.expect("compound container with internal edges")
    };

    let init_internal_wps: Vec<(String, Vec<Point2>)> = internal_edge_ids
        .iter()
        .map(|eid| {
            let e = app.view_tabs[&tab_id]
                .layout
                .edges
                .iter()
                .find(|re| &re.id == eid)
                .expect("routed internal edge");
            (eid.clone(), e.waypoints.clone())
        })
        .collect();

    let dx_a = 45.0;
    let dy_a = 30.0;
    let mut container_deltas = vec![(pkey.clone(), dx_a, dy_a)];
    for dk in &desc_keys {
        container_deltas.push((dk.clone(), dx_a, dy_a));
    }
    let ctx = egui::Context::default();
    app.handle_canvas_action(
        tab_id,
        CanvasAction::MoveNodes {
            deltas: container_deltas,
        },
        &ctx,
    );

    for (eid, before_wps) in &init_internal_wps {
        let after = app.view_tabs[&tab_id]
            .layout
            .edges
            .iter()
            .find(|re| &re.id == eid)
            .expect("internal edge after move");
        assert_eq!(after.waypoints.len(), before_wps.len());
        for (b, a) in before_wps.iter().zip(after.waypoints.iter()) {
            assert!(
                (a.x - (b.x + dx_a)).abs() < 1e-3 && (a.y - (b.y + dy_a)).abs() < 1e-3,
                "internal edge {eid} waypoint did not translate rigidly: {b:?} -> {a:?}"
            );
        }
    }

    // Part B: moving a single connected node keeps all incident edges strictly orthogonal across consecutive deltas.
    let (single_key, incident_edges_init) = {
        let tab = &app.view_tabs[&tab_id];
        tab.base_input
            .edges
            .iter()
            .find_map(|e| {
                let sk = e.source_node.canonical_key();
                let dk = e.target_node.canonical_key();
                if sk == dk {
                    return None;
                }
                let incident: Vec<(String, bool, Vec<Point2>)> = tab
                    .base_input
                    .edges
                    .iter()
                    .filter_map(|oe| {
                        let osk = oe.source_node.canonical_key();
                        let odk = oe.target_node.canonical_key();
                        if osk == sk && odk != sk {
                            let wps = tab
                                .layout
                                .edges
                                .iter()
                                .find(|re| re.id == oe.id)?
                                .waypoints
                                .clone();
                            Some((oe.id.clone(), true, wps))
                        } else if odk == sk && osk != sk {
                            let wps = tab
                                .layout
                                .edges
                                .iter()
                                .find(|re| re.id == oe.id)?
                                .waypoints
                                .clone();
                            Some((oe.id.clone(), false, wps))
                        } else {
                            None
                        }
                    })
                    .collect();
                if incident.is_empty() {
                    None
                } else {
                    Some((sk, incident))
                }
            })
            .expect("connected node with incident edge")
    };

    let mut total_dx = 0.0f32;
    let mut total_dy = 0.0f32;
    for (step_dx, step_dy) in [(35.0f32, 20.0f32), (15.0f32, -40.0f32)] {
        total_dx += step_dx;
        total_dy += step_dy;
        app.handle_canvas_action(
            tab_id,
            CanvasAction::MoveNodes {
                deltas: vec![(single_key.clone(), step_dx, step_dy)],
            },
            &ctx,
        );
        for (eid, moved_is_start, init_wps) in &incident_edges_init {
            let re = app.view_tabs[&tab_id]
                .layout
                .edges
                .iter()
                .find(|e| &e.id == eid)
                .expect("incident edge");
            assert!(re.waypoints.len() >= 2);
            for seg in re.waypoints.windows(2) {
                let sdx = (seg[0].x - seg[1].x).abs();
                let sdy = (seg[0].y - seg[1].y).abs();
                assert!(
                    sdx < 0.2 || sdy < 0.2,
                    "edge {eid} became non-orthogonal after move: {:?} -> {:?}",
                    seg[0],
                    seg[1]
                );
            }
            let init_moved = if *moved_is_start {
                init_wps.first().unwrap()
            } else {
                init_wps.last().unwrap()
            };
            let init_fixed = if *moved_is_start {
                init_wps.last().unwrap()
            } else {
                init_wps.first().unwrap()
            };
            let cur_moved = if *moved_is_start {
                re.waypoints.first().unwrap()
            } else {
                re.waypoints.last().unwrap()
            };
            let cur_fixed = if *moved_is_start {
                re.waypoints.last().unwrap()
            } else {
                re.waypoints.first().unwrap()
            };
            assert!(
                (cur_moved.x - (init_moved.x + total_dx)).abs() < 1e-2
                    && (cur_moved.y - (init_moved.y + total_dy)).abs() < 1e-2
            );
            assert!(
                (cur_fixed.x - init_fixed.x).abs() < 1e-2
                    && (cur_fixed.y - init_fixed.y).abs() < 1e-2
            );
        }
    }

    app.handle_canvas_action(tab_id, CanvasAction::FinishNodeMove, &ctx);
    for e in &app.view_tabs[&tab_id].layout.edges {
        assert!(e.waypoints.len() >= 2);
        for seg in e.waypoints.windows(2) {
            let sdx = (seg[0].x - seg[1].x).abs();
            let sdy = (seg[0].y - seg[1].y).abs();
            assert!(
                sdx < 0.2 || sdy < 0.2,
                "edge {} non-orthogonal after FinishNodeMove: {:?} -> {:?}",
                e.id,
                seg[0],
                seg[1]
            );
        }
    }
}

#[test]
fn ptc_25_04_31_layout_optimizes_aspect_ratio_for_screen() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut app = SyssurApp::default();
    app.open_imported_files(vec![("ptc-25-04-31.sysml".into(), src)], true);
    let tab_id = app.active_view_tab.expect("active view tab after import");
    let viewport = egui::Vec2::new(1400.0, 800.0);
    {
        let tab = app.view_tabs.get_mut(&tab_id).expect("active tab");
        tab.last_fit_viewport = viewport;
        tab.recompute_layout_only();
        tab.canvas.fit_to_bounds(&tab.layout, viewport);
    }
    let tab = &app.view_tabs[&tab_id];
    let b = tab.layout.bounds;
    let ar = b.w / b.h.max(1.0);
    assert!(
            (0.7..=3.2).contains(&ar),
            "ptc-25-04-31 bounds aspect ratio should be balanced for 1400x800 screen: w={}, h={}, ar={ar}",
            b.w,
            b.h
        );
    assert!(
        tab.canvas.zoom >= 0.30,
        "ptc-25-04-31 fitted zoom on 1400x800 should be >= 0.30, got {} (bounds {b:?})",
        tab.canvas.zoom
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn open_edit_and_save_model_file_and_folder_round_trip() {
    let base_dir = std::env::temp_dir().join(format!("syssur_save_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_dir);
    std::fs::create_dir_all(&base_dir).expect("create temp test dir");

    // 1. Single-file open -> edit -> save
    let single_file = base_dir.join("single.sysml");
    std::fs::write(
        &single_file,
        "package SinglePkg {\n    part def Frame;\n}\n",
    )
    .expect("write initial single file");

    let mut app = SyssurApp::default();
    app.open_from_path(&single_file)
        .expect("open single sysml file");
    assert!(!app.has_unsaved_changes);
    assert!(matches!(
        app.save_target,
        Some(crate::io::SaveTarget::SingleFile { ref path, .. }) if path == &single_file
    ));

    app.execute_command(syssur_cmd::SyssurCommand::CreatePartDef {
        file: "single.sysml".into(),
        package: "SinglePkg".into(),
        name: "SensorMount".into(),
        specializes: None,
    });
    assert!(app.has_unsaved_changes);

    app.save_model();
    assert!(!app.has_unsaved_changes);
    let saved_single = std::fs::read_to_string(&single_file).expect("read saved single file");
    assert!(
        saved_single.contains("part def SensorMount"),
        "saved file should contain edited part def:\n{saved_single}"
    );

    // 2. Folder open -> edit -> save
    let folder = base_dir.join("folder_model");
    let sub = folder.join("sub");
    std::fs::create_dir_all(&sub).expect("create subfolder");
    let root_sysml = folder.join("main.sysml");
    let sub_sysml = sub.join("parts.sysml");
    std::fs::write(&root_sysml, "package MainPkg {\n    part def Root;\n}\n")
        .expect("write main.sysml");
    std::fs::write(&sub_sysml, "package PartsPkg {\n    part def Wheel;\n}\n")
        .expect("write sub/parts.sysml");

    app.open_from_path(&folder).expect("open model folder");
    assert!(!app.has_unsaved_changes);
    assert_eq!(
        app.save_target,
        Some(crate::io::SaveTarget::Folder(folder.clone()))
    );

    app.execute_command(syssur_cmd::SyssurCommand::CreatePartDef {
        file: "sub/parts.sysml".into(),
        package: "PartsPkg".into(),
        name: "Brake".into(),
        specializes: None,
    });
    assert!(app.has_unsaved_changes);

    app.save_model();
    assert!(!app.has_unsaved_changes);
    let saved_sub = std::fs::read_to_string(&sub_sysml).expect("read saved sub/parts.sysml");
    assert!(
        saved_sub.contains("part def Brake"),
        "saved sub/parts.sysml should contain Brake:\n{saved_sub}"
    );
    assert!(root_sysml.exists());

    let _ = std::fs::remove_dir_all(&base_dir);
}

#[test]
fn save_layout_persists_overrides_rehydrates_resets_and_handles_adhoc_views() {
    let mut app = SyssurApp::default();
    let ctx = egui::Context::default();
    let src = r#"package RoverLayoutPkg {
    port def PwrPort;
    part def Source {
        out port pOut : PwrPort;
    }
    part def Sink {
        in port pIn : ~PwrPort;
    }
    part def Rig {
        part src : Source;
        part snk : Sink;
        connect src.pOut to snk.pIn;
    }
    view RigView : InterconnectionView {
        expose RoverLayoutPkg::Rig;
    }
}
"#;
    app.open_imported_files(vec![("rover.sysml".into(), src.to_string())], true);
    let rig_view_id = syssur_model::ElementId::new("RoverLayoutPkg::RigView");
    app.open_or_focus_view(&rig_view_id);
    let tab_id = app.active_view_tab.expect("active view tab");
    app.ensure_tab_layout(tab_id);

    let src_key = "RoverLayoutPkg::Rig/RoverLayoutPkg::Rig::src".to_string();
    let edge_key = app.view_tabs[&tab_id].layout.edges[0].canonical_key.clone();
    assert!(!app.view_tabs[&tab_id].has_unsaved_layout_changes());

    // Move node, resize, pin port, and adjust manual wire bends
    app.handle_canvas_action(
        tab_id,
        CanvasAction::MoveNodes {
            deltas: vec![(src_key.clone(), 48.0, 24.0)],
        },
        &ctx,
    );
    app.handle_canvas_action(tab_id, CanvasAction::FinishNodeMove, &ctx);
    let moved_rect = app.view_tabs[&tab_id].layout.nodes[&src_key].rect;
    app.handle_canvas_action(
        tab_id,
        CanvasAction::ResizeNode {
            node_key: src_key.clone(),
            width: 220.0,
            height: 112.0,
            anchor_x: moved_rect.x,
            anchor_y: moved_rect.y,
            anchor_right: false,
            anchor_bottom: false,
        },
        &ctx,
    );
    app.handle_canvas_action(
        tab_id,
        CanvasAction::MovePort {
            node_key: src_key.clone(),
            port_name: "pOut".into(),
            placement: Some(syssur_layout::PortPlacement {
                side: syssur_layout::PortSide::Bottom,
                offset: 0.45,
            }),
        },
        &ctx,
    );
    app.handle_canvas_action(
        tab_id,
        CanvasAction::SetEdgeWaypoints {
            canonical_key: edge_key.clone(),
            waypoints: vec![Point2 { x: 180.0, y: 312.0 }, Point2 { x: 340.0, y: 312.0 }],
        },
        &ctx,
    );

    assert!(app.view_tabs[&tab_id].has_unsaved_layout_changes());
    let saved_src_rect = app.view_tabs[&tab_id].layout.nodes[&src_key].rect;
    let text_before_save = app.collab.snapshot_texts()["rover.sysml"].clone();
    assert!(
        !text_before_save.contains("@DiagramLayout"),
        "exploratory drags must not write .sysml before Save Layout"
    );

    // Save Layout writes compact single-line @DiagramLayout into RigView
    app.save_tab_layout(tab_id);
    assert!(!app.view_tabs[&tab_id].has_unsaved_layout_changes());
    let persisted_text = app.collab.snapshot_texts()["rover.sysml"].clone();
    assert!(
        persisted_text.contains("@DiagramLayout { data = \"v2;"),
        "expected compact @DiagramLayout line:\n{persisted_text}"
    );

    // Re-opening from the saved .sysml text hydrates exact layout without startup wipe
    let mut reopened = SyssurApp::default();
    reopened.open_imported_files(vec![("rover.sysml".into(), persisted_text.clone())], true);
    reopened.open_or_focus_view(&rig_view_id);
    let rt_id = reopened.active_view_tab.expect("reopened tab");
    reopened.ensure_tab_layout(rt_id);
    assert!(!reopened.view_tabs[&rt_id].startup_autolayout_pending);
    assert!(!reopened.view_tabs[&rt_id].has_unsaved_layout_changes());
    let rt_rect = reopened.view_tabs[&rt_id].layout.nodes[&src_key].rect;
    assert_eq!(rt_rect.w, 220.0);
    assert_eq!(rt_rect.h, 112.0);
    assert!(
        (rt_rect.x - saved_src_rect.x).abs() <= 1.0 && (rt_rect.y - saved_src_rect.y).abs() <= 1.0,
        "reopened rect {rt_rect:?} should match saved {saved_src_rect:?}"
    );
    assert!(
        reopened.view_tabs[&rt_id].layout.edges[0]
            .waypoints
            .windows(2)
            .any(|w| (w[0].y - 312.0).abs() < 0.5 && (w[1].y - 312.0).abs() < 0.5),
        "reopened wire must keep saved y=312 segment"
    );

    // Auto-Layout clears overrides in-memory only; Save Layout afterwards removes @DiagramLayout
    reopened.handle_canvas_action(rt_id, CanvasAction::AutoLayout, &ctx);
    assert!(reopened.view_tabs[&rt_id].has_unsaved_layout_changes());
    assert!(
        reopened.collab.snapshot_texts()["rover.sysml"].contains("@DiagramLayout"),
        "Auto-Layout alone must not mutate .sysml"
    );
    reopened.save_tab_layout(rt_id);
    assert!(!reopened.view_tabs[&rt_id].has_unsaved_layout_changes());
    assert!(
        !reopened.collab.snapshot_texts()["rover.sysml"].contains("@DiagramLayout"),
        "Save Layout after Auto-Layout must remove @DiagramLayout:\n{}",
        reopened.collab.snapshot_texts()["rover.sysml"]
    );

    // Ad-hoc tab Save Layout auto-creates a matching view block and switches tab scope
    let rig_id = syssur_model::ElementId::new("RoverLayoutPkg::Rig");
    reopened.open_or_focus_root(&rig_id, ViewKind::Interconnection);
    let adhoc_tid = reopened.active_view_tab.expect("adhoc tab");
    reopened.ensure_tab_layout(adhoc_tid);
    reopened.handle_canvas_action(
        adhoc_tid,
        CanvasAction::MoveNodes {
            deltas: vec![(src_key.clone(), 20.0, 12.0)],
        },
        &ctx,
    );
    reopened.handle_canvas_action(adhoc_tid, CanvasAction::FinishNodeMove, &ctx);
    reopened.save_tab_layout(adhoc_tid);
    assert!(matches!(
        reopened.view_tabs[&adhoc_tid].scope,
        crate::views::ViewScope::SysmlView(_)
    ));
    let after_adhoc = &reopened.collab.snapshot_texts()["rover.sysml"];
    assert!(
        after_adhoc.contains("view RigView2 : InterconnectionView")
            && after_adhoc.contains("expose RoverLayoutPkg::Rig;")
            && after_adhoc.contains("@DiagramLayout"),
        "expected auto-created view with expose + @DiagramLayout:\n{after_adhoc}"
    );
}

#[test]
fn editor_linter_toggle_and_quick_fix_are_undoable() {
    let mut app = SyssurApp::default();
    app.open_imported_files(
        vec![(
            "lint_demo.sysml".to_string(),
            "package demoPkg {\n    import ScalarValues::*;\n    part def bad_part;\n}\n"
                .to_string(),
        )],
        true,
    );

    assert!(
        app.graph.diagnostics.iter().any(|d| d.is_lint),
        "expected lint diagnostics by default"
    );
    let fix = app
        .graph
        .diagnostics
        .iter()
        .find(|d| d.is_lint && !d.fixes.is_empty())
        .and_then(|d| d.fixes.first().cloned())
        .expect("expected a lint Quick Fix");

    let before = app.collab.snapshot_texts()["lint_demo.sysml"].clone();
    app.apply_diagnostic_fix(fix);
    let after = app.collab.snapshot_texts()["lint_demo.sysml"].clone();
    assert_ne!(before, after, "Quick Fix must update file buffer");
    assert!(app.history.can_undo(), "Quick Fix must record undo step");

    app.undo();
    assert_eq!(
        app.collab.snapshot_texts()["lint_demo.sysml"],
        before,
        "Undo must restore pre-fix text"
    );

    app.settings.editor.linter_enabled = false;
    app.reparse_and_relayout();
    assert!(
        app.graph.diagnostics.iter().all(|d| !d.is_lint),
        "disabling linter must clear lint diagnostics"
    );
}

#[test]
fn presence_tracks_remote_peers_ignores_self_expires_stale_and_clears_on_disconnect() {
    let mut app = SyssurApp::default();
    let own_id = app.net.local_user_id.clone();

    // Own presence messages must be ignored.
    let own_msg = syssur_collab::UserPresence {
        user_id: own_id,
        display_name: "Self".to_string(),
        active_file: Some("vehicle.sysml".to_string()),
        selected_instance: None,
        color_rgb: [0, 0, 0],
        active_view: None,
        cursor_world: None,
    };
    app.handle_incoming_presence(own_msg, 10.0);
    assert!(app.collab.presences.is_empty());

    // Remote peer is tracked with fallback color when [0, 0, 0].
    let alice = syssur_collab::UserPresence {
        user_id: "alice-remote".to_string(),
        display_name: "Alice".to_string(),
        active_file: Some("vehicle.sysml".to_string()),
        selected_instance: Some("RoverSystem::Rover/powertrain".to_string()),
        color_rgb: [0, 0, 0],
        active_view: Some("overview".to_string()),
        cursor_world: Some([40, 80]),
    };
    app.handle_incoming_presence(alice, 10.0);
    assert_eq!(app.collab.presences.len(), 1);
    assert_ne!(app.collab.presences["alice-remote"].color_rgb, [0, 0, 0]);

    // Active peer remains before 15s, expires after 15s.
    app.prune_stale_presences(20.0);
    assert_eq!(app.collab.presences.len(), 1);
    app.prune_stale_presences(26.0);
    assert!(app.collab.presences.is_empty());

    // Disconnect clears all active presences immediately.
    let bob = syssur_collab::UserPresence {
        user_id: "bob-remote".to_string(),
        display_name: "Bob".to_string(),
        active_file: None,
        selected_instance: None,
        color_rgb: [94, 185, 255],
        active_view: None,
        cursor_world: None,
    };
    app.handle_incoming_presence(bob, 30.0);
    assert_eq!(app.collab.presences.len(), 1);
    app.disconnect_ws();
    assert!(app.collab.presences.is_empty());
}

#[test]
fn explorer_same_file_move_copy_and_subpackage_transfer_with_undo_redo() {
    let mut app = SyssurApp::default();
    let initial = "\
package PkgA {
    package SubPkg {
        part def Sensor {
            attribute hz : ScalarValues::Real = 10.0;
        }
    }
    part def Controller;
}

package PkgB {
}
";
    app.open_imported_files(vec![("model.sysml".to_string(), initial.to_string())], true);

    // 1. Move element Sensor from PkgA::SubPkg -> PkgB (simulates Explorer drag/drop)
    assert!(app.transfer_element_to_package(
        &ElementId::new("PkgA::SubPkg::Sensor"),
        &ElementId::new("PkgB"),
        syssur_cmd::TransferMode::Move,
    ));
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("PkgB::Sensor")));
    assert!(!app
        .graph
        .part_defs
        .contains_key(&ElementId::new("PkgA::SubPkg::Sensor")));
    let after_elem_move = app.collab.files["model.sysml"].text();
    let pkg_b_pos = after_elem_move.find("package PkgB").unwrap();
    assert!(!after_elem_move[..pkg_b_pos].contains("part def Sensor"));
    assert!(after_elem_move[pkg_b_pos..].contains("    part def Sensor {"));

    // Undo / Redo restores exact initial text and re-applies cleanly
    app.undo();
    assert_eq!(app.collab.files["model.sysml"].text(), initial);
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("PkgA::SubPkg::Sensor")));
    app.redo();
    assert_eq!(app.collab.files["model.sysml"].text(), after_elem_move);

    // 2. Cut + Paste sub-package PkgA::SubPkg into PkgB
    app.cut_explorer_element(ElementId::new("PkgA::SubPkg"));
    assert!(app.explorer.clipboard.is_some());
    assert!(app.paste_explorer_into_package(ElementId::new("PkgB")));
    assert!(
        app.explorer.clipboard.is_none(),
        "Cut+Paste should clear explorer clipboard after move"
    );
    assert!(app
        .graph
        .packages
        .contains_key(&ElementId::new("PkgB::SubPkg")));
    assert!(!app
        .graph
        .packages
        .contains_key(&ElementId::new("PkgA::SubPkg")));
    let after_subpkg_move = app.collab.files["model.sysml"].text();
    let b_pos2 = after_subpkg_move.find("package PkgB").unwrap();
    assert!(!after_subpkg_move[..b_pos2].contains("package SubPkg"));
    assert!(after_subpkg_move[b_pos2..].contains("    package SubPkg {"));

    // 3. Reject moving a package into itself or a descendant sub-package
    assert!(!app.transfer_element_to_package(
        &ElementId::new("PkgB"),
        &ElementId::new("PkgB::SubPkg"),
        syssur_cmd::TransferMode::Move,
    ));
    assert!(!app.transfer_element_to_package(
        &ElementId::new("PkgB"),
        &ElementId::new("PkgB"),
        syssur_cmd::TransferMode::Move,
    ));

    // 4. Copy + Paste keeps clipboard and duplicates element in target package
    app.copy_explorer_element(ElementId::new("PkgA::Controller"));
    assert!(app.paste_explorer_into_package(ElementId::new("PkgB")));
    assert!(
        app.explorer.clipboard.is_some(),
        "Copy+Paste should keep explorer clipboard for repeated pastes"
    );
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("PkgA::Controller")));
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("PkgB::Controller")));
}

#[test]
fn explorer_cross_file_move_updates_both_files_with_atomic_undo_redo() {
    let mut app = SyssurApp::default();
    let orig_power = app.collab.files["power.sysml"].text();
    let orig_chassis = app.collab.files["chassis.sysml"].text();
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("Power::ElectricMotor")));

    assert!(app.transfer_element_to_package(
        &ElementId::new("Power::ElectricMotor"),
        &ElementId::new("ChassisPkg"),
        syssur_cmd::TransferMode::Move,
    ));

    let moved_power = app.collab.files["power.sysml"].text();
    let moved_chassis = app.collab.files["chassis.sysml"].text();
    assert!(!moved_power.contains("part def ElectricMotor"));
    assert!(moved_chassis.contains("    part def ElectricMotor {"));
    assert!(!app
        .graph
        .part_defs
        .contains_key(&ElementId::new("Power::ElectricMotor")));
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("ChassisPkg::ElectricMotor")));

    // A single Undo atomically restores BOTH source and target files
    app.undo();
    assert_eq!(app.collab.files["power.sysml"].text(), orig_power);
    assert_eq!(app.collab.files["chassis.sysml"].text(), orig_chassis);
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("Power::ElectricMotor")));
    assert!(!app
        .graph
        .part_defs
        .contains_key(&ElementId::new("ChassisPkg::ElectricMotor")));

    // And Redo re-applies BOTH
    app.redo();
    assert_eq!(app.collab.files["power.sysml"].text(), moved_power);
    assert_eq!(app.collab.files["chassis.sysml"].text(), moved_chassis);
}

#[test]
fn explorer_extract_package_to_new_file_with_imports_and_atomic_undo_redo() {
    let mut app = SyssurApp::default();
    let initial = "\
private import ScalarValues::*;

package System {
    package Propulsion {
        part def Thruster {
            attribute thrustN : Real = 500.0;
        }
    }
    part thruster : Propulsion::Thruster;
}
";
    let temp_dir =
        std::env::temp_dir().join(format!("syssur_split_pkg_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("model.sysml"), initial).unwrap();

    app.open_imported_files_with_target(
        vec![("model.sysml".to_string(), initial.to_string())],
        true,
        Some(crate::io::SaveTarget::Folder(temp_dir.clone())),
    );
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("System::Propulsion::Thruster")));

    app.open_split_package_dialog(ElementId::new("System::Propulsion"));
    let dlg = app
        .modals
        .split_package_dialog
        .as_ref()
        .expect("split dialog opened");
    assert_eq!(dlg.new_filename, "propulsion.sysml");
    assert!(dlg.is_subpackage);
    app.modals.split_package_dialog = None;

    app.extract_package_to_new_file(
        &ElementId::new("System::Propulsion"),
        "propulsion.sysml",
        syssur_cmd::SplitPackageOptions {
            add_import_in_parent: true,
            preserve_parent_imports: true,
        },
        true,
        true,
        None,
    )
    .expect("extract package to new file");

    assert!(app.collab.files.contains_key("propulsion.sysml"));
    let new_src = app.collab.files["propulsion.sysml"].text();
    let old_src = app.collab.files["model.sysml"].text();
    assert!(new_src.starts_with("package Propulsion {\n"));
    assert!(new_src.contains("private import ScalarValues::*;"));
    assert!(new_src
        .contains("    part def Thruster {\n        attribute thrustN : Real = 500.0;\n    }"));
    assert!(!old_src.contains("package Propulsion"));
    assert!(old_src.contains("    private import Propulsion::*;"));
    assert_eq!(app.active_file, "propulsion.sysml");

    // Reparsed workspace keeps all references valid across both files
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("Propulsion::Thruster")));
    assert!(!app
        .graph
        .part_defs
        .contains_key(&ElementId::new("System::Propulsion::Thruster")));
    let errors: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == syssur_model::DiagnosticSeverity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected errors after split: {errors:?}"
    );

    // Folder target saved both files on disk automatically
    assert!(temp_dir.join("propulsion.sysml").exists());
    assert_eq!(
        std::fs::read_to_string(temp_dir.join("propulsion.sysml")).unwrap(),
        new_src
    );

    // Single Undo removes the created file and restores model.sysml atomically
    app.undo();
    assert!(!app.collab.files.contains_key("propulsion.sysml"));
    assert_eq!(app.collab.files["model.sysml"].text(), initial);
    assert_eq!(app.active_file, "model.sysml");
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("System::Propulsion::Thruster")));

    // Single Redo recreates propulsion.sysml cleanly
    app.redo();
    assert!(app.collab.files.contains_key("propulsion.sysml"));
    assert_eq!(app.collab.files["propulsion.sysml"].text(), new_src);
    assert_eq!(app.collab.files["model.sysml"].text(), old_src);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn alm_modal_renders_and_applies_text_edits_with_single_step_undo() {
    let mut app = SyssurApp::default();
    let initial_src = "package Sys {\n    requirement def ReqA;\n}\n";
    app.open_imported_files(vec![("model.sysml".into(), initial_src.into())], true);

    app.modals.alm.open = true;
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let texts = app.collab.snapshot_texts();
        let _ = crate::ui::alm::show_alm_modal(
            ui.ctx(),
            &mut app.modals.alm,
            &crate::ui::alm::AlmModalContext {
                files: &texts,
                graph: &app.graph,
                ws_url: &app.net.ws_url,
                workspace_dir: None,
                locale: app.settings.locale,
                theme: app.settings.theme,
            },
        );
    });
    out.textures_delta.clear();

    let imported_src = concat!(
        "package AlmImported {\n",
        "    requirement req9001 {\n",
        "        doc /* Remote requirement from Codebeamer */\n",
        "        @AlmItem {\n",
        "            provider = \"codebeamer\";\n",
        "            tracker = \"101\";\n",
        "            id = \"9001\";\n",
        "            version = \"1\";\n",
        "            url = \"https://cb.example/item/9001\";\n",
        "            status = \"New\";\n",
        "            syncHash = \"abc\";\n",
        "        }\n",
        "    }\n",
        "}\n",
    );
    let updated_model =
        "package Sys {\n    requirement def ReqA {\n        doc /* synced */\n    }\n}\n";
    app.apply_alm_ui_action(crate::ui::alm::AlmUiAction::ApplyTextEdits {
        edits: vec![
            syssur_cmd::TextEdit {
                file: "model.sysml".into(),
                start: 0,
                end: initial_src.len(),
                replacement: updated_model.into(),
            },
            syssur_cmd::TextEdit {
                file: "alm_imported.sysml".into(),
                start: 0,
                end: 0,
                replacement: imported_src.into(),
            },
        ],
        summary: "ALM sync applied 2 file(s)".into(),
    });

    assert_eq!(app.collab.files["model.sysml"].text(), updated_model);
    assert_eq!(app.collab.files["alm_imported.sysml"].text(), imported_src);
    let alm_metas: Vec<_> = app
        .graph
        .metadata_annotations
        .iter()
        .filter_map(syssur_alm::AlmItemMeta::from_annotation)
        .collect();
    assert_eq!(alm_metas.len(), 1);
    assert_eq!(alm_metas[0].provider, "codebeamer");
    assert_eq!(alm_metas[0].id, "9001");

    // Single Undo reverts both the in-place update and newly created file atomically
    app.undo();
    assert_eq!(app.collab.files["model.sysml"].text(), initial_src);
    assert!(!app.collab.files.contains_key("alm_imported.sysml"));
}

#[test]
fn persisted_app_settings_round_trip_clamps_and_deduplicates_recent_workspaces() {
    use crate::app::settings_store::{
        load_app_settings_from_path, record_recent_entry, save_app_settings_to_path,
        PersistedAppSettings, RecentWorkspaceEntry, RecentWorkspaceKind, MAX_RECENT_WORKSPACES,
    };
    use crate::i18n::{Locale, LocalePreference};
    use crate::ui::theme::ThemeMode;

    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("app-settings-tests")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    let settings_path = dir.join("settings.json");

    let mut recents = Vec::new();
    for i in 0..12 {
        record_recent_entry(
            &mut recents,
            RecentWorkspaceEntry {
                label: format!("Proj {i}"),
                path: format!("/tmp/proj-{i}"),
                kind: RecentWorkspaceKind::Folder,
            },
        );
    }
    // Re-recording an existing entry promotes it to MRU index 0 without duplicating
    record_recent_entry(
        &mut recents,
        RecentWorkspaceEntry {
            label: "Proj 5".into(),
            path: "/tmp/proj-5".into(),
            kind: RecentWorkspaceKind::Folder,
        },
    );
    assert_eq!(recents.len(), MAX_RECENT_WORKSPACES);
    assert_eq!(recents[0].path, "/tmp/proj-5");

    let input = PersistedAppSettings {
        schema_version: 1,
        ui_scale: 9.9,
        base_font_size: 3.0,
        auto_hidpi: false,
        theme: ThemeMode::Light,
        locale_pref: LocalePreference::Explicit(Locale::Fr),
        editor: crate::app::EditorSettings {
            syntax_highlighting: false,
            linter_enabled: false,
            show_line_numbers: false,
            sticky_scroll: false,
            auto_indent: false,
            autocomplete_enabled: false,
            autocomplete_auto_trigger: false,
            autocomplete_include_stdlib: false,
        },
        recent_workspaces: recents,
    };
    save_app_settings_to_path(&settings_path, &input).unwrap();
    let loaded = load_app_settings_from_path(&settings_path).unwrap();

    assert!((loaded.ui_scale - 2.5).abs() < 1e-6);
    assert!((loaded.base_font_size - 11.0).abs() < 1e-6);
    assert!(!loaded.auto_hidpi);
    assert_eq!(loaded.theme, ThemeMode::Light);
    assert_eq!(loaded.locale_pref, LocalePreference::Explicit(Locale::Fr));
    assert!(!loaded.editor.syntax_highlighting);
    assert!(!loaded.editor.sticky_scroll);
    assert!(!loaded.editor.linter_enabled);
    assert!(!loaded.editor.autocomplete_enabled);
    assert_eq!(loaded.recent_workspaces.len(), MAX_RECENT_WORKSPACES);
    assert_eq!(loaded.recent_workspaces[0].path, "/tmp/proj-5");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_app_settings_are_reported_instead_of_silently_reset() {
    use crate::app::settings_store::{load_app_settings_from_path, SettingsPersistenceError};

    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("app-settings-tests")
        .join("malformed");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test dir");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{broken").expect("write malformed settings");

    let error = load_app_settings_from_path(&path).expect_err("malformed settings must fail");
    assert!(matches!(error, SettingsPersistenceError::Parse { .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn alm_modal_renders_oauth2_and_discovered_fields_cleanly() {
    let mut app = SyssurApp::default();
    app.modals.alm.open = true;
    app.modals.alm.config.connections[0].auth = syssur_alm::AlmAuthConfig::OAuth2 {
        auth_url: "https://cb.example/oauth/authorize".into(),
        token_url: "https://cb.example/oauth/token".into(),
        client_id: "syssur".into(),
        client_secret_env: None,
        scopes: vec!["openid".into(), "cb:read".into()],
        use_pkce: true,
        redirect_port: None,
    };
    app.modals.alm.fetched_fields = vec![syssur_alm::AlmFieldInfo {
        id: "10001".into(),
        name: "SysML Require".into(),
        legacy_rest_name: Some("customField[0]".into()),
        field_type: "WikiTextField".into(),
        custom: true,
        mandatory: false,
        description: None,
    }];

    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let texts = app.collab.snapshot_texts();
        let _ = crate::ui::alm::show_alm_modal(
            ui.ctx(),
            &mut app.modals.alm,
            &crate::ui::alm::AlmModalContext {
                files: &texts,
                graph: &app.graph,
                ws_url: &app.net.ws_url,
                workspace_dir: None,
                locale: app.settings.locale,
                theme: app.settings.theme,
            },
        );
    });
    out.textures_delta.clear();
}

#[test]
fn migrate_ui_supports_new_workspace_extend_and_single_step_undo() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::BlankProject);
    assert!(app.collab.files.contains_key("model.sysml"));

    // 0. Headless render of migrate modal should not panic
    app.modals.migrate.open = true;
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let texts = app.collab.snapshot_texts();
        let _ = crate::ui::migrate::show_migrate_modal(
            ui.ctx(),
            &mut app.modals.migrate,
            &texts,
            app.settings.locale,
            app.settings.theme,
        );
    });
    out.textures_delta.clear();

    // 1. Extend current workspace atomically + undo restores previous state cleanly
    let mut extend_files = std::collections::BTreeMap::new();
    extend_files.insert(
        "imported_pkg.sysml".to_string(),
        "package ImportedPkg {\n    part def Sensor;\n}\n".to_string(),
    );
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyExtendWorkspace {
        files: extend_files,
        summary: "Extend with Sensor".to_string(),
    });
    assert!(app.collab.files.contains_key("imported_pkg.sysml"));
    assert!(app.graph.part_defs.values().any(|d| d.name == "Sensor"));

    app.undo();
    assert!(!app.collab.files.contains_key("imported_pkg.sysml"));

    // 2. Replace with new workspace
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![(
            "drone.sysml".to_string(),
            "package Drone {\n    part def Rotor;\n}\n".to_string(),
        )],
        project_name: "drone".to_string(),
        summary: "Imported Drone".to_string(),
    });
    assert_eq!(app.project_name, "drone");
    assert!(app.collab.files.contains_key("drone.sysml"));
    assert!(!app.collab.files.contains_key("model.sysml"));
}

#[test]
fn automotive_aeb_safety_preset_loads_cleanly_and_renders_hara_tab() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::AutomotiveAebSafety);

    let err_or_warn: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                syssur_model::DiagnosticSeverity::Error | syssur_model::DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "AutomotiveAebSafety preset must load with 0 errors/warnings, got: {err_or_warn:?}"
    );

    let rows = syssur_analysis::safety::extract_hara_rows(&app.graph);
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| !r.has_asil_mismatch()));
    assert!(app
        .center_dock
        .iter_all_tabs()
        .any(|(_, t)| matches!(t, crate::ui::dock::CenterTab::Hara)));

    let rep = syssur_analysis::eval::verify_workspace_with_solver(
        &app.collab.snapshot_texts(),
        &app.external_libraries,
        true,
    );
    assert!(
        rep.asil_decompositions.len() >= 2,
        "Expected >= 2 ASIL decomposition proofs on AutomotiveAebSafety, got {:?}",
        rep.asil_decompositions
    );
    assert!(
        rep.asil_decompositions.iter().all(|d| d.overall_valid),
        "All AutomotiveAebSafety ASIL decompositions must verify cleanly: {:?}",
        rep.asil_decompositions
    );
    app.panels.verification.solver_report = Some(rep);

    let fmea = syssur_analysis::safety_analysis::generate_fmea(&app.graph);
    assert!(
        fmea.rows.len() >= 4,
        "Expected >= 4 FMECA rows on AutomotiveAebSafety, got {:?}",
        fmea.rows
    );
    assert!(fmea.max_rpn.is_some());
    assert!(fmea.total_residual_fit.is_some());

    let fta = syssur_analysis::safety_analysis::generate_fta(
        &app.graph,
        syssur_analysis::safety_analysis::DEFAULT_MISSION_HOURS,
    );
    assert!(!fta.trees.is_empty());
    let he01 = fta
        .trees
        .iter()
        .find(|t| t.top_event_name.contains("HE-01"))
        .expect("HE-01 fault tree");
    assert_eq!(
        he01.spf_count, 2,
        "controller + actuator SPFs: {:?}",
        he01.minimal_cut_sets
    );
    assert_eq!(
        he01.dpf_count, 1,
        "radar + camera DPF: {:?}",
        he01.minimal_cut_sets
    );
    assert_eq!(
        he01.pmhf_meets_target,
        Some(true),
        "HE-01 PMHF must meet < 10 FIT ASIL D target, got {:?}",
        he01.computed_pmhf_fit
    );
    assert!(syssur_analysis::safety_analysis::format_fta_svg(he01).contains("<svg"));
    assert!(syssur_analysis::safety_analysis::format_fta_open_psa_xml(he01).contains("<opsa-mef>"));

    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        for sub in [
            crate::ui::hara::SafetySubView::Hara,
            crate::ui::hara::SafetySubView::Fmea,
            crate::ui::hara::SafetySubView::Fta,
        ] {
            app.panels.hara.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::hara::show_hara_view(
                        ui,
                        &app.graph,
                        &mut app.panels.hara,
                        app.panels.verification.solver_report.as_ref(),
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }

        let mut out_v = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                crate::ui::verification::show_verification_panel(ui, &mut app);
            });
        });
        out_v.textures_delta.clear();
    }
}

#[test]
fn connected_vehicle_tara_preset_loads_cleanly_and_renders_tara_tab() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::ConnectedVehicleTara);

    let err_or_warn: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                syssur_model::DiagnosticSeverity::Error | syssur_model::DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "ConnectedVehicleTara preset must load with 0 errors/warnings, got: {err_or_warn:?}"
    );

    assert!(app
        .center_dock
        .iter_all_tabs()
        .any(|(_, t)| matches!(t, crate::ui::dock::CenterTab::Tara)));

    let tara = syssur_analysis::cyber::generate_tara(&app.graph);
    assert!(tara.assets.len() >= 3);
    assert!(tara.threats.len() >= 4);
    assert_eq!(
        tara.unmitigated_high_count, 0,
        "all high threats mitigated: {:?}",
        tara.threats
    );
    assert!(tara.safety_linked_count >= 1);

    let paths = syssur_analysis::cyber::generate_attack_paths(&app.graph);
    assert!(
        paths
            .multi_hop_paths
            .iter()
            .any(|p| p.hops == vec!["tcu", "gateway", "brakeEcu"]),
        "expected multi-hop path tcu -> gateway -> brakeEcu: {:?}",
        paths.multi_hop_paths
    );

    let comp = syssur_analysis::cyber::generate_compliance_report(&app.graph);
    assert!(
        comp.findings.is_empty(),
        "expected 0 compliance findings: {:?}",
        comp.findings
    );

    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        for sub in [
            crate::ui::tara::TaraSubView::TaraMatrix,
            crate::ui::tara::TaraSubView::AttackPaths,
            crate::ui::tara::TaraSubView::Compliance,
        ] {
            app.panels.tara.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::tara::show_tara_view(
                        ui,
                        &app.graph,
                        &mut app.panels.tara,
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }
}

#[test]
fn vehicle_product_line_preset_loads_cleanly_and_renders_variability_tab() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::VehicleProductLine);
    let err_or_warn: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .map(|d| format!("{:?}: {}", d.severity, d.message))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "VehicleProductLine preset must load with 0 errors/warnings, got: {err_or_warn:?}"
    );

    assert!(app
        .center_dock
        .iter_all_tabs()
        .any(|(_, t)| matches!(t, crate::ui::dock::CenterTab::Variability)));

    let model = syssur_analysis::variability::extract_variability_model(&app.graph);
    assert!(
        model.points.len() >= 4,
        "expected >=4 variation points in VehicleProductLine preset, got: {:?}",
        model.points
    );
    assert!(model.configurations.len() >= 3);

    // Selecting electricDrive blocks fuelTank in real-time CSP evaluation
    app.panels
        .variability
        .active_selections
        .insert("powertrain".to_string(), "electricDrive".to_string());
    let eval = syssur_analysis::variability::evaluate_configuration(
        &model,
        &app.panels.variability.active_selections,
    );
    assert!(eval
        .blocked_choices
        .iter()
        .any(|b| b.point_name == "energyStorage" && b.variant_name == "fuelTank"));

    // Auto-complete and test Materialization + Undo
    let completed = syssur_analysis::variability::autocomplete_configuration(
        &model,
        &app.panels.variability.active_selections,
    )
    .expect("autocomplete must find valid EV completion");
    let snippet = syssur_analysis::variability::materialize_configuration_sysml(
        &model,
        "materializedEv",
        "VehicleProductLine",
        &completed,
    );
    let before = app.collab.files["product_line.sysml"].text();
    let last_brace = before.rfind('}').unwrap();
    let after = format!("{}\n{}\n}}", &before[..last_brace], snippet);
    app.history.record(syssur_cmd::HistoryEntry::single(
        "Materialize EV config".to_string(),
        "product_line.sysml".to_string(),
        before.clone(),
        after.clone(),
    ));
    app.apply_and_broadcast_text("product_line.sysml", &after);
    assert!(app
        .graph
        .top_level_parts
        .keys()
        .any(|id| id.short_name() == "materializedEv"));
    app.undo();
    assert_eq!(app.collab.files["product_line.sysml"].text(), before);

    // Render Matrix and Constraints subviews in both Dark & Light themes
    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        for sub in [
            crate::ui::variability::VariabilitySubView::Matrix,
            crate::ui::variability::VariabilitySubView::Constraints,
        ] {
            app.panels.variability.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::variability::show_variability_view(
                        ui,
                        &app.graph,
                        &mut app.panels.variability,
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }
}

#[test]
fn suspect_links_workflow_renders_and_supports_atomic_undo() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::RoverSystem);

    let before_baseline = app.collab.snapshot_texts();
    let edits = syssur_analysis::suspect::plan_baseline_edits(
        &before_baseline,
        &app.graph,
        "tester",
        "2026-12-13T12:00:00Z",
    );
    assert!(
        !edits.is_empty(),
        "RoverSystem must have traceability links to baseline"
    );
    let pairs: Vec<(&str, &str)> = edits
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    app.apply_and_broadcast_texts(&pairs);
    let err_count = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, syssur_model::DiagnosticSeverity::Error))
        .count();
    assert_eq!(
        err_count, 0,
        "baselined RoverSystem has errors: {:?}",
        app.graph.diagnostics
    );

    let rep_clean = syssur_analysis::suspect::analyze_suspect_links(&app.graph);
    assert_eq!(rep_clean.total_suspect_count(), 0);

    // Modify an upstream requirement doc in workspace file -> triggers DirectSuspect
    let req_file = app
        .graph
        .requirements
        .values()
        .next()
        .map(|r| r.span.file.clone())
        .expect("RoverSystem must have a requirement");
    let cur_src = app.collab.files[&req_file].text();
    let mutated_src = cur_src.replace(
        "/* Rover powertrain must deliver at least 10 kW continuous power. */",
        "/* Rover powertrain must deliver at least 12 kW continuous power. */",
    );
    assert_ne!(
        cur_src, mutated_src,
        "expected Rover requirement doc to match"
    );
    app.apply_and_broadcast_text(&req_file, &mutated_src);

    let rep_drift = syssur_analysis::suspect::analyze_suspect_links(&app.graph);
    assert!(
        rep_drift.direct_suspect_count >= 1,
        "expected DirectSuspect after requirement doc change: {rep_drift:?}"
    );
    assert!(!app.graph.suspect_elements.is_empty());

    // Headless UI render for Matrix and SuspectLinks in Dark & Light themes
    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        for sub in [
            crate::ui::traceability::TraceabilitySubView::Matrix,
            crate::ui::traceability::TraceabilitySubView::SuspectLinks,
        ] {
            app.panels.traceability.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::traceability::show_traceability_view(
                        ui,
                        &app.graph,
                        &mut app.panels.traceability,
                        "tester",
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }

    // Acknowledge suspect links with HistoryEntry & test Undo
    let texts_pre_ack = app.collab.snapshot_texts();
    let suspect_ids: Vec<String> = rep_drift
        .links
        .iter()
        .filter(|l| l.status.is_suspect())
        .map(|l| l.id.clone())
        .collect();
    let ack_updates = syssur_analysis::suspect::plan_acknowledge_edits(
        &texts_pre_ack,
        &app.graph,
        &suspect_ids,
        "tester",
        "2026-12-13T12:05:00Z",
        "Verified updated power draw",
    );
    assert!(!ack_updates.is_empty());
    let deltas: Vec<syssur_cmd::FileTextDelta> = ack_updates
        .iter()
        .map(|(file, after)| syssur_cmd::FileTextDelta {
            file: file.clone(),
            existed_before: true,
            exists_after: true,
            before: texts_pre_ack[file].clone(),
            after: after.clone(),
        })
        .collect();
    app.history
        .record(syssur_cmd::HistoryEntry::from_deltas("Ack suspect".to_string(), deltas).unwrap());
    let ack_pairs: Vec<(&str, &str)> = ack_updates
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    app.apply_and_broadcast_texts(&ack_pairs);
    assert_eq!(
        syssur_analysis::suspect::analyze_suspect_links(&app.graph).total_suspect_count(),
        0
    );

    app.undo();
    assert!(syssur_analysis::suspect::analyze_suspect_links(&app.graph).total_suspect_count() >= 1);
}

#[test]
fn req_engineering_quality_numbering_glossary_and_formalization_undo() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::RoverSystem);

    // Quick-CLI `req extraCheck` auto-assigns a unique short ID without colliding with REQ-01/REQ-02
    app.run_quick_cli("req extraCheck");
    let extra = app
        .graph
        .requirements
        .values()
        .find(|r| r.name == "extraCheck")
        .expect("extraCheck requirement created");
    assert!(
        extra
            .short_id
            .as_deref()
            .is_some_and(|s| s.starts_with("REQ-")),
        "expected auto-assigned REQ-* short_id, got: {:?}",
        extra.short_id
    );

    // Assign missing IDs on RoverSystem usages (powerBudgetReq, mobilityReq) with HistoryEntry + Undo
    let before_num = app.collab.snapshot_texts();
    let num_updates =
        syssur_analysis::req_engineering::plan_assign_missing_ids(&before_num, &app.graph);
    assert!(!num_updates.is_empty());
    let deltas: Vec<syssur_cmd::FileTextDelta> = num_updates
        .iter()
        .map(|(file, after)| syssur_cmd::FileTextDelta {
            file: file.clone(),
            existed_before: true,
            exists_after: true,
            before: before_num[file].clone(),
            after: after.clone(),
        })
        .collect();
    app.history.record(
        syssur_cmd::HistoryEntry::from_deltas("Assign missing IDs".to_string(), deltas).unwrap(),
    );
    let pairs: Vec<(&str, &str)> = num_updates
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    app.apply_and_broadcast_texts(&pairs);
    let rep_after = syssur_analysis::req_engineering::analyze_requirements(&app.graph);
    assert_eq!(rep_after.missing_id_count, 0);
    assert_eq!(rep_after.duplicate_id_count, 0);

    // Render RequirementsQuality subview in both Dark & Light themes
    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        app.panels.traceability.sub_view =
            crate::ui::traceability::TraceabilitySubView::RequirementsQuality;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = crate::ui::traceability::show_traceability_view(
                    ui,
                    &app.graph,
                    &mut app.panels.traceability,
                    "tester",
                    crate::i18n::Locale::En,
                );
            });
        });
        out.textures_delta.clear();
    }

    // Undo restores missing IDs cleanly
    app.undo();
    let rep_undone = syssur_analysis::req_engineering::analyze_requirements(&app.graph);
    assert!(rep_undone.missing_id_count >= 1);
}

#[test]
fn autosar_vehicle_ecu_preset_loads_cleanly_and_exports_valid_arxml() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::AutosarVehicleEcu);

    let err_or_warn: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "AutosarVehicleEcu preset must load with 0 errors/warnings, got: {err_or_warn:?}"
    );

    // Export Classic + Adaptive + Split-by-ECU and verify strict XSD validation
    let classic = syssur_autosar::export_arxml(
        &app.graph,
        &syssur_autosar::ArxmlExportOptions {
            platform: syssur_autosar::ArxmlPlatform::Classic,
            version: syssur_autosar::ArxmlVersion::R23_11,
            split_by_ecu: false,
            root_package_name: "autosar_vehicle_ecu".to_string(),
        },
    )
    .expect("Classic ARXML export must succeed");
    assert_eq!(classic.report.ecu_count, 1);
    assert_eq!(classic.report.swc_count, 3);
    assert_eq!(classic.report.interface_count, 3);
    assert_eq!(classic.report.connector_count, 2);
    assert!(!classic.files[0].content.contains("SteelChassisFrame"));
    assert_eq!(
        syssur_autosar::validate_arxml_strict(&classic.files).expect("Classic XSD valid"),
        0
    );

    let adaptive = syssur_autosar::export_arxml(
        &app.graph,
        &syssur_autosar::ArxmlExportOptions {
            platform: syssur_autosar::ArxmlPlatform::Adaptive,
            version: syssur_autosar::ArxmlVersion::R24_11,
            split_by_ecu: false,
            root_package_name: "autosar_vehicle_ecu".to_string(),
        },
    )
    .expect("Adaptive ARXML export must succeed");
    assert!(adaptive.files[0]
        .content
        .contains("SOMEIP-SERVICE-INTERFACE-DEPLOYMENT"));
    assert_eq!(
        syssur_autosar::validate_arxml_strict(&adaptive.files).expect("Adaptive XSD valid"),
        0
    );

    // Render Export modal with AUTOSAR ARXML section in Dark & Light themes
    let ctx = egui::Context::default();
    let texts = app.collab.snapshot_texts();
    let active_scene = app.active_diagram_scene();
    app.modals.io.open = true;
    app.modals.io.kind = crate::io::IoModalKind::Export;
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = crate::io::show_io_modal(
                ui.ctx(),
                &mut app.modals.io,
                &crate::io::IoModalContext {
                    project_name: &app.project_name,
                    active_file: &app.active_file,
                    files: &texts,
                    external_libraries: &app.external_libraries,
                    active_scene: active_scene.as_ref(),
                    graph: &app.graph,
                    locale: crate::i18n::Locale::En,
                },
            );
        });
        out.textures_delta.clear();
    }
}

#[test]
fn ev_thermal_cruise_sil_preset_animates_and_renders_simulation_and_trade_studies() {
    let mut app = SyssurApp::default();
    app.load_preset(ProjectPreset::EvThermalCruiseSil);

    let err_or_warn: Vec<_> = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "EvThermalCruiseSil preset must load with 0 errors/warnings, got: {err_or_warn:?}"
    );

    // Ensure Simulation & TradeStudies tabs are opened on load
    assert!(app
        .center_dock
        .iter_all_tabs()
        .any(|(_, t)| matches!(t, crate::ui::dock::CenterTab::Simulation)));
    assert!(app
        .center_dock
        .iter_all_tabs()
        .any(|(_, t)| matches!(t, crate::ui::dock::CenterTab::TradeStudies)));

    // Step native SysML v2 behavior & produce live canvas animation state
    app.panels.simulation.ensure_engine(&app.graph);
    let eng = app
        .panels
        .simulation
        .engine
        .as_mut()
        .expect("behavior engine initialized");
    eng.inject_signal("EngageCruiseSignal");
    eng.step_forward(&app.graph, 0.5);
    assert!(eng
        .active_nodes
        .iter()
        .any(|i| i.short_name() == "Cruising"));
    let anim = app
        .panels
        .simulation
        .canvas_animation()
        .expect("canvas animation active");
    assert!(anim.active);

    // Run Rhai SIL co-simulation + Monte-Carlo
    let sil = syssur_sim::rhai_sil::run_rhai_sil_script(
        &app.graph,
        syssur_sim::rhai_sil::DEFAULT_EV_SIL_RHAI_SCRIPT,
    );
    assert!(sil.success, "Rhai SIL failed: {:?}", sil.error);
    app.panels.simulation.sil_result = Some(sil);

    // Render both Simulation and TradeStudies views (all subviews) in Dark & Light themes
    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        for sub in [
            crate::ui::simulation::SimulationSubView::ExecutionMockup,
            crate::ui::simulation::SimulationSubView::FmiRhaiSil,
        ] {
            app.panels.simulation.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::simulation::show_simulation_view(
                        ui,
                        &app.graph,
                        &mut app.panels.simulation,
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }
        for sub in [
            crate::ui::trade_studies::TradeStudiesSubView::TradeAndWhatIf,
            crate::ui::trade_studies::TradeStudiesSubView::MonteCarlo,
            crate::ui::trade_studies::TradeStudiesSubView::SolversAndSensors,
        ] {
            app.panels.trade_studies.sub_view = sub;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::trade_studies::show_trade_studies_view(
                        ui,
                        &app.graph,
                        &mut app.panels.trade_studies,
                        crate::i18n::Locale::En,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }
}

#[test]
fn docgen_wizard_modal_renders_and_previews_outline_across_themes_and_locales() {
    let mut app = SyssurApp::default();
    app.load_preset(crate::app::ProjectPreset::RoverSystem);
    app.modals
        .docgen
        .open_for_project(&app.project_name, crate::i18n::Locale::Fr);
    app.modals.docgen.refresh_outline(&app.graph);
    assert!(!app.modals.docgen.outline.sections.is_empty());
    assert!(app.modals.docgen.outline.total_figures >= 1);

    let ctx = egui::Context::default();
    for (theme, locale, doc_loc) in [
        (
            crate::ui::theme::ThemeMode::Dark,
            crate::i18n::Locale::Fr,
            syssur_docgen::DocLocale::Ko,
        ),
        (
            crate::ui::theme::ThemeMode::Light,
            crate::i18n::Locale::En,
            syssur_docgen::DocLocale::Ja,
        ),
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        app.modals.docgen.spec.locale = doc_loc;
        app.modals.docgen.outline_dirty = true;
        let dctx = crate::ui::docgen::DocGenModalContext {
            graph: &app.graph,
            project_name: &app.project_name,
            cjk_font_bytes: None,
            locale,
            theme,
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = crate::ui::docgen::show_docgen_modal(ui.ctx(), &mut app.modals.docgen, &dctx);
        });
        out.textures_delta.clear();
    }
}

#[test]
fn governance_policy_read_only_guard_and_modal_render_across_themes() {
    let mut app = SyssurApp::default();
    app.load_preset(crate::app::ProjectPreset::RoverSystem);
    app.net.conn_status = crate::app::sync::ConnStatus::Online;

    // 1. PolicyInfo + ReadOnlySnapshot lock the file against local commands
    let mut pkgs = std::collections::BTreeMap::new();
    pkgs.insert("OemCore".to_string(), "black-box".to_string());
    app.apply_server_sync_message(
        syssur_collab::SyncMessage::PolicyInfo {
            role: "editor".to_string(),
            default_visibility: "white-box".to_string(),
            packages: pkgs,
        },
        1.0,
    );
    assert!(app.modals.governance.can_commit_git());
    assert!(!app.modals.governance.is_viewer());

    let changed = app.apply_server_sync_message(
        syssur_collab::SyncMessage::ReadOnlySnapshot {
            file: "oem_bb.sysml".to_string(),
            content: "package OemCore { part def Bms; }\n".to_string(),
        },
        1.0,
    );
    assert!(changed);
    assert!(app.is_file_read_only("oem_bb.sysml"));
    app.execute_command(syssur_cmd::SyssurCommand::CreatePartDef {
        file: "oem_bb.sysml".to_string(),
        package: "OemCore".to_string(),
        name: "ForbiddenPart".to_string(),
        specializes: None,
    });
    assert!(app.status_line.contains("Read-only"));

    // 2. Server Error message surfaces cleanly in status line
    app.apply_server_sync_message(
        syssur_collab::SyncMessage::Error {
            code: "forbidden".to_string(),
            message: "Permission denied".to_string(),
        },
        2.0,
    );
    assert!(app.status_line.contains("forbidden"));

    // 3. Governance modal renders cleanly in Dark and Light themes (Admin mode)
    app.modals.governance.open = true;
    app.modals.governance.has_admin_doc = true;
    let ctx = egui::Context::default();
    for theme in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, theme);
        let palette = crate::ui::theme::ThemePalette::for_mode(theme);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::ui::governance::show_governance_modal(
                ui.ctx(),
                &mut app.modals.governance,
                &app.net.ws_url,
                app.net.conn_status,
                &app.graph,
                crate::i18n::Locale::Fr,
                &palette,
            );
        });
        out.textures_delta.clear();
    }
}

#[test]
fn explorer_displays_root_elements_when_no_package_is_declared() {
    let mut app = SyssurApp::default();
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![(
            "ControlNodeTest.sysml".to_string(),
            r#"action def ControlNodeTest {
    action A1;
    then J;
    join J;
}
"#
            .to_string(),
        )],
        project_name: "ControlNodeTest".to_string(),
        summary: "Test ControlNodeTest".to_string(),
    });
    assert!(app.graph.packages.is_empty());
    assert!(app
        .graph
        .actions
        .contains_key(&ElementId::new("ControlNodeTest")));

    let ctx = egui::Context::default();
    app.explorer.open = true;
    app.explorer.tab = crate::ui::explorer::ExplorerTab::Model;
    app.explorer.filter.clear();
    let mut found_root_label = false;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.show_left_explorer(ui);
    });
    for cs in &out.shapes {
        if let egui::Shape::Text(t) = &cs.shape {
            if t.galley.text().contains("ControlNodeTest") {
                found_root_label = true;
                break;
            }
        }
    }
    out.textures_delta.clear();
    assert!(
        found_root_label,
        "expected unpackaged action def ControlNodeTest to render in Explorer"
    );
}

#[test]
fn live_typing_new_block_shows_temporary_preview_instead_of_blank_canvas() {
    let mut app = SyssurApp::default();
    let initial = "package LivePkg {\n    part def Existing;\n}\n";
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![("live.sysml".to_string(), initial.to_string())],
        project_name: "LiveTest".to_string(),
        summary: "init".to_string(),
    });
    app.open_or_focus_root(&ElementId::new("LivePkg"), ViewKind::General);
    let tab_id = app.active_view_tab.expect("active tab");
    assert!(!app.view_tabs[&tab_id].layout.nodes.is_empty());

    let incomplete = "package LivePkg {\n    part def Existing;\n    part def NewBlock {\n";
    app.apply_and_broadcast_text("live.sysml", incomplete);

    let tab = &app.view_tabs[&tab_id];
    assert_eq!(
        tab.preview_banner,
        Some(crate::app::TabPreviewBanner::DraftPreview)
    );
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("LivePkg::Existing")));
    assert!(app
        .graph
        .part_defs
        .contains_key(&ElementId::new("LivePkg::NewBlock")));
    assert!(
        !tab.layout.nodes.is_empty(),
        "diagram must stay non-empty during incomplete block edit"
    );
}

#[test]
fn unparseable_mid_edit_freezes_last_valid_diagram_without_closing_sysml_view() {
    let mut app = SyssurApp::default();
    let initial = r#"package ViewPkg {
    part def A;
    part def B;
    view def Overview : GeneralView {
        expose ViewPkg::**;
    }
}
"#;
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![("view.sysml".to_string(), initial.to_string())],
        project_name: "ViewTest".to_string(),
        summary: "init".to_string(),
    });
    app.open_or_focus_view(&ElementId::new("ViewPkg::Overview"));
    let tab_id = app.active_view_tab.expect("view tab");
    let before_count = app.view_tabs[&tab_id].layout.nodes.len();
    assert!(before_count > 0);

    // Completely corrupt the file so neither raw nor shadow parse yields ViewPkg::Overview.
    app.apply_and_broadcast_text("view.sysml", "}}}{{{ @@@ invalid");

    assert!(
        app.view_tabs.contains_key(&tab_id),
        "SysmlView tab must not be closed during syntax errors"
    );
    let tab = &app.view_tabs[&tab_id];
    assert_eq!(tab.layout.nodes.len(), before_count);
    assert_eq!(
        tab.preview_banner,
        Some(crate::app::TabPreviewBanner::FrozenLastValid)
    );
}

#[test]
fn renaming_focused_block_in_editor_tracks_scope_title_selection_and_overrides() {
    let mut app = SyssurApp::default();
    let initial = "package RenPkg {\n    part def OldBlock {\n        part child;\n    }\n    part def Sibling;\n}\n";
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![("ren.sysml".to_string(), initial.to_string())],
        project_name: "RenTest".to_string(),
        summary: "init".to_string(),
    });
    app.open_or_focus_root(&ElementId::new("RenPkg::OldBlock"), ViewKind::General);
    let tab_id = app.active_view_tab.expect("tab");
    app.inspector.selected_target = SelectedTarget::Element(ElementId::new("RenPkg::OldBlock"));
    if let Some(tab) = app.view_tabs.get_mut(&tab_id) {
        tab.node_positions.insert(
            "RenPkg::OldBlock".to_string(),
            syssur_layout::Point2 { x: 120.0, y: 80.0 },
        );
    }

    // Intermediate state: name temporarily erased while typing.
    let blank_name =
        "package RenPkg {\n    part def  {\n        part child;\n    }\n    part def Sibling;\n}\n";
    app.apply_and_broadcast_text("ren.sysml", blank_name);
    assert!(
        !app.view_tabs[&tab_id].layout.nodes.is_empty(),
        "focused block must remain visible while name is temporarily erased"
    );

    // Final renamed state: tab scope, title, selection, and position override follow NewBlock.
    let renamed = "package RenPkg {\n    part def NewBlock {\n        part child;\n    }\n    part def Sibling;\n}\n";
    app.apply_and_broadcast_text("ren.sysml", renamed);

    let tab = &app.view_tabs[&tab_id];
    assert_eq!(
        tab.scope,
        crate::views::ViewScope::AdHocRoot(ElementId::new("RenPkg::NewBlock"))
    );
    assert_eq!(tab.title, "NewBlock");
    assert_eq!(
        app.inspector.selected_target,
        SelectedTarget::Element(ElementId::new("RenPkg::NewBlock"))
    );
    assert!(tab.node_positions.contains_key("RenPkg::NewBlock"));
    assert!(!tab.layout.nodes.is_empty());
    assert_eq!(tab.preview_banner, None);
}

#[test]
fn renaming_via_command_and_deleting_focused_block_falls_back_to_parent() {
    let mut app = SyssurApp::default();
    let initial = "package CmdPkg {\n    part def Target;\n    part def Keeper;\n}\n";
    app.apply_migrate_ui_action(crate::ui::migrate::MigrateUiAction::ApplyNewWorkspace {
        files: vec![("cmd.sysml".to_string(), initial.to_string())],
        project_name: "CmdTest".to_string(),
        summary: "init".to_string(),
    });
    app.open_or_focus_root(&ElementId::new("CmdPkg::Target"), ViewKind::General);
    let tab_id = app.active_view_tab.expect("tab");

    app.execute_command(syssur_cmd::SyssurCommand::RenameElement {
        file: "cmd.sysml".to_string(),
        old_name: "Target".to_string(),
        new_name: "RenamedTarget".to_string(),
    });
    assert_eq!(
        app.view_tabs[&tab_id].scope,
        crate::views::ViewScope::AdHocRoot(ElementId::new("CmdPkg::RenamedTarget"))
    );
    assert_eq!(app.view_tabs[&tab_id].title, "RenamedTarget");

    // Genuine deletion under valid syntax falls back to parent package `CmdPkg`.
    let deleted = "package CmdPkg {\n    part def Keeper;\n}\n";
    app.apply_and_broadcast_text("cmd.sysml", deleted);
    assert_eq!(
        app.view_tabs[&tab_id].scope,
        crate::views::ViewScope::AdHocRoot(ElementId::new("CmdPkg"))
    );
    assert_eq!(app.view_tabs[&tab_id].title, "CmdPkg");
    assert!(app.status_line.contains("RenamedTarget"));
    assert!(!app.view_tabs[&tab_id].layout.nodes.is_empty());
}

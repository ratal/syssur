use super::{CanvasAction, CanvasViewInput, DiagramCanvas, NodeMeta};
use crate::catalog::{show_optional_palette, SysmlCatalogItem, SYSML_V2_CATALOG};
use crate::i18n::Locale;
use egui::{Pos2, Rect, Vec2};
use std::collections::BTreeMap;
use syssur_layout::{
    LayoutDirection, LayoutOutput, NodeShape, Point2, PortSide, PositionedNode, PositionedPort,
    Rect2, RoutedEdge,
};
use syssur_model::{
    ElementId, FeatureOrigin, InstancePath, PortDirection, RelationshipKind, ViewKind,
};

fn test_layout() -> (LayoutOutput, BTreeMap<String, NodeMeta>) {
    let id_a = ElementId::new("Pkg::BlockA");
    let id_b = ElementId::new("Pkg::BlockB");
    let path_a = InstancePath::root(id_a.clone());
    let path_b = InstancePath::root(id_b.clone());

    let mut nodes = BTreeMap::new();
    nodes.insert(
        path_a.canonical_key(),
        PositionedNode {
            path: path_a.clone(),
            parent: None,
            label: "BlockA".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 100.0,
                y: 100.0,
                w: 180.0,
                h: 80.0,
            },
            ports: vec![],
        },
    );
    nodes.insert(
        path_b.canonical_key(),
        PositionedNode {
            path: path_b.clone(),
            parent: None,
            label: "BlockB".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 420.0,
                y: 100.0,
                w: 180.0,
                h: 80.0,
            },
            ports: vec![],
        },
    );

    let mut meta = BTreeMap::new();
    for (p, td) in [(&path_a, id_a), (&path_b, id_b)] {
        meta.insert(
            p.canonical_key(),
            NodeMeta {
                is_def: true,
                type_name: None,
                type_def: Some(td),
                specializes: None,
                multiplicity: None,
                source_file: "test.sysml".into(),
                origin: FeatureOrigin::Owned,
                attributes: vec![],
                short_id: None,
                doc: None,
                stereotype: "«part def»".into(),
                badges: Vec::new(),
                icon_uri: None,
            },
        );
    }

    let layout = LayoutOutput {
        nodes,
        edges: vec![],
        bounds: Rect2 {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        },
    };
    (layout, meta)
}

fn run_canvas_step(
    ctx: &egui::Context,
    canvas: &mut DiagramCanvas,
    layout: &LayoutOutput,
    meta: &BTreeMap<String, NodeMeta>,
    active_tool: &mut Option<&'static SysmlCatalogItem>,
    events: Vec<egui::Event>,
) -> (Option<CanvasAction>, Rect) {
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
        events,
        ..Default::default()
    };
    let mut action = None;
    let mut avail_rect = Rect::NOTHING;
    let mut palette_search = String::new();
    let pkg_names = vec!["Pkg".to_string()];
    let mut out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            avail_rect = ui.available_rect_before_wrap();
            action = canvas.show(
                ui,
                &CanvasViewInput {
                    layout,
                    meta_by_key: meta,
                    package_names: &pkg_names,
                    view_kind: ViewKind::General,
                    direction: LayoutDirection::TopToBottom,
                    active_file: "test.sysml",
                    remote_presences: &[],
                    view_title: "",
                    locale: Locale::En,
                    sim_animation: None,
                    preview_banner: None,
                },
                false,
                &mut palette_search,
                active_tool,
            );
        });
    });
    out.textures_delta.clear();
    (action, avail_rect)
}

#[test]
fn click_with_small_jitter_selects_node_without_moving() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    // Warm-up frame so the canvas rect and spatial state exist.
    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let center = rect.min + Vec2::new(190.0, 140.0);

    let mut actions = Vec::new();
    for evs in [
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerMoved(center + Vec2::new(2.0, 1.0))],
        vec![egui::Event::PointerButton {
            pos: center + Vec2::new(2.0, 1.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let (act, _) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
        if let Some(a) = act {
            actions.push(a);
        }
    }

    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, CanvasAction::MoveNodes { .. })),
        "2px click jitter must not emit MoveNodes, got: {actions:?}"
    );
    assert_eq!(
        canvas.selected.as_ref().map(InstancePath::canonical_key),
        Some("Pkg::BlockA".to_string())
    );
}

#[test]
fn drag_past_threshold_moves_node() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let start = rect.min + Vec2::new(190.0, 140.0);
    let end = start + Vec2::new(50.0, 30.0);

    let mut total_dx = 0.0_f32;
    let mut total_dy = 0.0_f32;
    for evs in [
        vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerMoved(end)],
        vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let (act, _) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
        if let Some(CanvasAction::MoveNodes { deltas }) = act {
            for (_, dx, dy) in deltas {
                total_dx += dx;
                total_dy += dy;
            }
        }
    }

    assert!(
        total_dx > 40.0 && total_dy > 20.0,
        "expected positive MoveNodes delta across drag threshold, got ({total_dx}, {total_dy})"
    );
}

#[test]
fn right_click_jitter_does_not_drag_or_pan_and_records_world_pos() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::new(25.0, 30.0),
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let target = rect.min + Vec2::new(200.0, 160.0);
    let expected_world = canvas.screen_to_world(target + Vec2::new(3.0, 2.0), rect.min);

    let mut moved = false;
    for evs in [
        vec![
            egui::Event::PointerMoved(target),
            egui::Event::PointerButton {
                pos: target,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![
            egui::Event::PointerMoved(target + Vec2::new(3.0, 2.0)),
            egui::Event::PointerButton {
                pos: target + Vec2::new(3.0, 2.0),
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    ] {
        let (act, _) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
        if matches!(act, Some(CanvasAction::MoveNodes { .. })) {
            moved = true;
        }
    }

    assert!(!moved, "right-click jitter must never move nodes");
    assert_eq!(canvas.pan, Vec2::new(25.0, 30.0));
    let recorded = canvas
        .context_world_pos
        .expect("right-click should record context_world_pos");
    assert!(
        (recorded.x - expected_world.x).abs() < 1.0 && (recorded.y - expected_world.y).abs() < 1.0,
        "expected world {expected_world:?}, got {recorded:?}"
    );
}

#[test]
fn active_palette_tool_click_places_at_cursor_world_pos() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::new(40.0, 20.0),
        zoom: 1.25,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let part_def = SYSML_V2_CATALOG
        .iter()
        .find(|i| i.id == "part_def")
        .expect("part_def item");
    let mut tool = Some(part_def);

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let click_pt = rect.min + Vec2::new(500.0, 400.0);
    let expected_world = canvas.screen_to_world(click_pt, rect.min);

    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(click_pt),
            egui::Event::PointerButton {
                pos: click_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: click_pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    match act {
        Some(CanvasAction::PlaceCatalogItem {
            item,
            world_pos: Some(Point2 { x, y }),
            ..
        }) => {
            assert_eq!(item.id, "part_def");
            assert!(
                (x - expected_world.x).abs() < 0.5 && (y - expected_world.y).abs() < 0.5,
                "expected world {expected_world:?}, got ({x}, {y})"
            );
        }
        other => panic!("expected PlaceCatalogItem at cursor, got {other:?}"),
    }
    assert!(
        tool.is_none(),
        "active tool should disarm after click place"
    );
}

#[test]
fn scroll_zoom_keeps_world_point_under_cursor_anchored() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::new(60.0, 60.0),
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let cursor = rect.min + Vec2::new(420.0, 310.0);
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerMoved(cursor)],
    );
    let world_before = canvas.screen_to_world(cursor, rect.min);

    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, 120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let world_after = canvas.screen_to_world(cursor, rect.min);

    assert!(
        canvas.zoom > 1.0,
        "expected scroll wheel up to increase zoom, got {}",
        canvas.zoom
    );
    assert!(
        (world_before.x - world_after.x).abs() < 0.5
            && (world_before.y - world_after.y).abs() < 0.5,
        "expected cursor-anchored world point {world_before:?}, got {world_after:?}"
    );
}

#[test]
fn palette_item_click_arms_active_tool() {
    let ctx = egui::Context::default();
    let mut search = "Part Definition".to_string();
    let mut active_tool = None;
    let mut click_center = Pos2::ZERO;

    fn find_palette_text(shape: &egui::epaint::Shape) -> Option<Pos2> {
        match shape {
            egui::epaint::Shape::Text(t)
                if t.galley.text() == "Part Definition" && t.pos.y > 60.0 =>
            {
                Some(t.pos + Vec2::new(30.0, 6.0))
            }
            egui::epaint::Shape::Vec(v) => v.iter().find_map(find_palette_text),
            _ => None,
        }
    }

    let run_palette = |ctx: &egui::Context,
                       search: &mut String,
                       active_tool: &mut Option<&'static SysmlCatalogItem>,
                       events: Vec<egui::Event>|
     -> Pos2 {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut center = Pos2::ZERO;
        let mut out = ctx.run_ui(raw, |ui| {
            egui::Panel::left("pal_test").show(ui, |ui| {
                show_optional_palette(ui, search, active_tool);
            });
        });
        out.textures_delta.clear();
        for prim in &out.shapes {
            if let Some(p) = find_palette_text(&prim.shape) {
                center = p;
            }
        }
        center
    };

    // Frame 1: find Part Definition label center
    let c = run_palette(&ctx, &mut search, &mut active_tool, vec![]);
    if c != Pos2::ZERO {
        click_center = c;
    }
    assert_ne!(click_center, Pos2::ZERO, "Part Definition item must render");

    let _ = run_palette(
        &ctx,
        &mut search,
        &mut active_tool,
        vec![
            egui::Event::PointerMoved(click_center),
            egui::Event::PointerButton {
                pos: click_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_palette(
        &ctx,
        &mut search,
        &mut active_tool,
        vec![egui::Event::PointerButton {
            pos: click_center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    assert_eq!(
        active_tool.map(|i| i.id),
        Some("part_def"),
        "clicking palette item must arm active tool even when draggable"
    );
}

#[test]
fn dragging_corner_handle_resizes_selected_block() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.selected = Some(InstancePath::root(ElementId::new("Pkg::BlockA")));
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    // BlockA rect is (100, 100, 180, 80) -> bottom-right corner at (280, 180)
    let corner_start = rect.min + Vec2::new(280.0, 180.0);
    let drag_end = corner_start + Vec2::new(60.0, 40.0);

    let mut resize_action = None;
    for evs in [
        vec![
            egui::Event::PointerMoved(corner_start),
            egui::Event::PointerButton {
                pos: corner_start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerMoved(drag_end)],
    ] {
        let (act, _) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
        if matches!(act, Some(CanvasAction::ResizeNode { .. })) {
            resize_action = act;
        }
    }

    match resize_action {
        Some(CanvasAction::ResizeNode {
            node_key,
            width,
            height,
            anchor_x,
            anchor_y,
            anchor_right,
            anchor_bottom,
        }) => {
            assert_eq!(node_key, "Pkg::BlockA");
            assert!(
                (width - 240.0).abs() < 1.0,
                "expected width ~240, got {width}"
            );
            assert!(
                (height - 120.0).abs() < 1.0,
                "expected height ~120, got {height}"
            );
            assert!((anchor_x - 100.0).abs() < 0.5 && (anchor_y - 100.0).abs() < 0.5);
            assert!(!anchor_right && !anchor_bottom);
        }
        other => panic!("expected ResizeNode action, got {other:?}"),
    }
}

#[test]
fn clicking_port_selects_port_instead_of_parent_node() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    let node_a = layout
        .nodes
        .get_mut("Pkg::BlockA")
        .expect("BlockA test node");
    node_a.ports.push(PositionedPort {
        name: "pwrOut".into(),
        direction: PortDirection::Out,
        is_conjugated: false,
        type_label: Some("PowerPort".into()),
        side: PortSide::Right,
        offset: 0.5,
        anchor: Point2 { x: 280.0, y: 140.0 },
        normal: Point2 { x: 1.0, y: 0.0 },
    });
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let port_pt = rect.min + Vec2::new(280.0, 140.0);

    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(port_pt),
            egui::Event::PointerButton {
                pos: port_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: port_pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    match act {
        Some(CanvasAction::SelectPort {
            node_path,
            port_name,
            ..
        }) => {
            assert_eq!(node_path.canonical_key(), "Pkg::BlockA");
            assert_eq!(port_name, "pwrOut");
        }
        other => panic!("expected SelectPort action, got {other:?}"),
    }
    assert_eq!(
        canvas.selected_port,
        Some(("Pkg::BlockA".to_string(), "pwrOut".to_string()))
    );
    assert!(canvas.selected.is_none());
}

#[test]
fn clicking_connector_inside_compound_container_selects_edge() {
    let ctx = egui::Context::default();
    let parent_id = ElementId::new("Pkg::System");
    let child_a = ElementId::new("Pkg::System::a");
    let child_b = ElementId::new("Pkg::System::b");
    let path_parent = InstancePath::root(parent_id.clone());
    let path_a = path_parent.push(child_a.clone());
    let path_b = path_parent.push(child_b.clone());

    let mut nodes = BTreeMap::new();
    nodes.insert(
        path_parent.canonical_key(),
        PositionedNode {
            path: path_parent.clone(),
            parent: None,
            label: "System".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 40.0,
                y: 40.0,
                w: 500.0,
                h: 240.0,
            },
            ports: vec![],
        },
    );
    nodes.insert(
        path_a.canonical_key(),
        PositionedNode {
            path: path_a.clone(),
            parent: Some(path_parent.clone()),
            label: "a".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 70.0,
                y: 110.0,
                w: 140.0,
                h: 80.0,
            },
            ports: vec![],
        },
    );
    nodes.insert(
        path_b.canonical_key(),
        PositionedNode {
            path: path_b.clone(),
            parent: Some(path_parent.clone()),
            label: "b".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 360.0,
                y: 110.0,
                w: 140.0,
                h: 80.0,
            },
            ports: vec![],
        },
    );

    let mut meta = BTreeMap::new();
    for (p, td, is_def) in [
        (&path_parent, parent_id, true),
        (&path_a, child_a, false),
        (&path_b, child_b, false),
    ] {
        meta.insert(
            p.canonical_key(),
            NodeMeta {
                is_def,
                type_name: None,
                type_def: Some(td),
                specializes: None,
                multiplicity: None,
                source_file: "test.sysml".into(),
                origin: FeatureOrigin::Owned,
                attributes: vec![],
                short_id: None,
                doc: None,
                stereotype: if is_def { "«part def»" } else { "«part»" }.into(),
                badges: Vec::new(),
                icon_uri: None,
            },
        );
    }

    let layout = LayoutOutput {
        nodes,
        edges: vec![RoutedEdge {
            id: "Pkg::System::link#0".into(),
            canonical_key: "Pkg::System/a->Pkg::System/b".into(),
            kind: RelationshipKind::Connection,
            label: Some("link : PowerInterface".into()),
            guard: None,
            end_labels: None,
            waypoints: vec![Point2 { x: 210.0, y: 150.0 }, Point2 { x: 360.0, y: 150.0 }],
        }],
        bounds: Rect2 {
            x: 0.0,
            y: 0.0,
            w: 600.0,
            h: 340.0,
        },
    };

    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let edge_pt = rect.min + Vec2::new(285.0, 150.0);

    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(edge_pt),
            egui::Event::PointerButton {
                pos: edge_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: edge_pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    assert!(
        matches!(act, Some(CanvasAction::SelectEdge { index: 0 })),
        "expected SelectEdge {{ index: 0 }} inside compound container, got {act:?}"
    );
    assert_eq!(canvas.selected_edge, Some(0));
}

#[test]
fn palette_hides_attribute_usage() {
    let ctx = egui::Context::default();
    let mut search = "attribute".to_string();
    let mut active_tool = None;

    fn has_text(shape: &egui::epaint::Shape, needle: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(t) => t.galley.text() == needle,
            egui::epaint::Shape::Vec(v) => v.iter().any(|s| has_text(s, needle)),
            _ => false,
        }
    }

    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::Panel::left("pal_curated_test").show(ui, |ui| {
            show_optional_palette(ui, &mut search, &mut active_tool);
        });
    });
    out.textures_delta.clear();

    let rendered_attr = out
        .shapes
        .iter()
        .any(|p| has_text(&p.shape, "Attribute Usage"));
    assert!(
        !rendered_attr,
        "Attribute Usage must be hidden from Diagram Palette"
    );
}

#[test]
fn relationship_tool_clicks_connect_two_ports() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    layout
        .nodes
        .get_mut("Pkg::BlockA")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrOut".into(),
            direction: PortDirection::Out,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Right,
            offset: 0.5,
            anchor: Point2 { x: 280.0, y: 140.0 },
            normal: Point2 { x: 1.0, y: 0.0 },
        });
    layout
        .nodes
        .get_mut("Pkg::BlockB")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrIn".into(),
            direction: PortDirection::In,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Left,
            offset: 0.5,
            anchor: Point2 { x: 360.0, y: 140.0 },
            normal: Point2 { x: -1.0, y: 0.0 },
        });

    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);

    let conn_tool = SYSML_V2_CATALOG
        .iter()
        .find(|i| i.id == "rel_connection")
        .expect("rel_connection tool");
    let mut tool = Some(conn_tool);

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let p_a = rect.min + Vec2::new(280.0, 140.0);
    let p_b = rect.min + Vec2::new(360.0, 140.0);

    // Click source port on BlockA
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(p_a),
            egui::Event::PointerButton {
                pos: p_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: p_a,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        canvas.wire_armed_port.is_some(),
        "first click on port with relationship tool should arm port wiring"
    );

    // Click target port on BlockB
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(p_b),
            egui::Event::PointerButton {
                pos: p_b,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: p_b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    match act {
        Some(CanvasAction::ConnectPorts {
            source,
            target,
            rel_keyword,
        }) => {
            assert_eq!(source.port_name, "pwrOut");
            assert_eq!(target.port_name, "pwrIn");
            assert_eq!(rel_keyword.as_deref(), Some("connection"));
        }
        other => panic!("expected ConnectPorts from relationship clicks, got {other:?}"),
    }
    assert!(
        tool.is_none(),
        "relationship tool disarms after port connect"
    );
}

#[test]
fn shift_drag_between_ports_emits_connect_ports() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    layout
        .nodes
        .get_mut("Pkg::BlockA")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrOut".into(),
            direction: PortDirection::Out,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Right,
            offset: 0.5,
            anchor: Point2 { x: 280.0, y: 140.0 },
            normal: Point2 { x: 1.0, y: 0.0 },
        });
    layout
        .nodes
        .get_mut("Pkg::BlockB")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrIn".into(),
            direction: PortDirection::In,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Left,
            offset: 0.5,
            anchor: Point2 { x: 360.0, y: 140.0 },
            normal: Point2 { x: -1.0, y: 0.0 },
        });

    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let p_a = rect.min + Vec2::new(280.0, 140.0);
    let p_b = rect.min + Vec2::new(360.0, 140.0);

    let mut run_shift =
        |events: Vec<egui::Event>, canvas: &mut DiagramCanvas| -> Option<CanvasAction> {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                events,
                ..Default::default()
            };
            let mut action = None;
            let mut palette_search = String::new();
            let pkg_names = vec!["Pkg".to_string()];
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    action = canvas.show(
                        ui,
                        &CanvasViewInput {
                            layout: &layout,
                            meta_by_key: &meta,
                            package_names: &pkg_names,
                            view_kind: ViewKind::General,
                            direction: LayoutDirection::TopToBottom,
                            active_file: "test.sysml",
                            remote_presences: &[],
                            view_title: "",
                            locale: Locale::En,
                            sim_animation: None,
                            preview_banner: None,
                        },
                        false,
                        &mut palette_search,
                        &mut tool,
                    );
                });
            });
            out.textures_delta.clear();
            action
        };

    let _ = run_shift(
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            egui::Event::PointerMoved(p_a),
            egui::Event::PointerButton {
                pos: p_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::SHIFT,
            },
            egui::Event::PointerMoved(p_a + Vec2::new(10.0, 0.0)),
        ],
        &mut canvas,
    );
    let _ = run_shift(vec![egui::Event::PointerMoved(p_b)], &mut canvas);
    let act = run_shift(
        vec![egui::Event::PointerButton {
            pos: p_b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::SHIFT,
        }],
        &mut canvas,
    );

    match act {
        Some(CanvasAction::ConnectPorts { source, target, .. }) => {
            assert_eq!(source.port_name, "pwrOut");
            assert_eq!(target.port_name, "pwrIn");
        }
        other => panic!("expected ConnectPorts from Shift+Drag, got {other:?}"),
    }
}

#[test]
fn relationship_tool_drag_between_ports_emits_connect_ports() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    layout
        .nodes
        .get_mut("Pkg::BlockA")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrOut".into(),
            direction: PortDirection::Out,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Right,
            offset: 0.5,
            anchor: Point2 { x: 280.0, y: 140.0 },
            normal: Point2 { x: 1.0, y: 0.0 },
        });
    layout
        .nodes
        .get_mut("Pkg::BlockB")
        .unwrap()
        .ports
        .push(PositionedPort {
            name: "pwrIn".into(),
            direction: PortDirection::In,
            is_conjugated: false,
            type_label: Some("PowerPort".into()),
            side: PortSide::Left,
            offset: 0.5,
            anchor: Point2 { x: 360.0, y: 140.0 },
            normal: Point2 { x: -1.0, y: 0.0 },
        });

    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let flow_tool = SYSML_V2_CATALOG
        .iter()
        .find(|i| i.id == "rel_flow")
        .expect("rel_flow tool");
    let mut tool = Some(flow_tool);

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let p_a = rect.min + Vec2::new(280.0, 140.0);
    let p_b = rect.min + Vec2::new(360.0, 140.0);

    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(p_a),
            egui::Event::PointerButton {
                pos: p_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerMoved(p_a + Vec2::new(12.0, 0.0)),
        ],
    );
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerMoved(p_b)],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerButton {
            pos: p_b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    match act {
        Some(CanvasAction::ConnectPorts {
            source,
            target,
            rel_keyword,
        }) => {
            assert_eq!(source.port_name, "pwrOut");
            assert_eq!(target.port_name, "pwrIn");
            assert_eq!(rel_keyword.as_deref(), Some("flow"));
        }
        other => panic!("expected ConnectPorts from relationship tool drag, got {other:?}"),
    }
    assert!(
        tool.is_none(),
        "relationship tool disarms after drag connect"
    );
}

#[test]
fn ctrl_and_shift_click_multi_select_and_drag_moves_all_selected_nodes() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let center_a = rect.min + Vec2::new(190.0, 140.0);
    let center_b = rect.min + Vec2::new(510.0, 140.0);

    // 1. Plain click BlockA
    for evs in [
        vec![
            egui::Event::PointerMoved(center_a),
            egui::Event::PointerButton {
                pos: center_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerButton {
            pos: center_a,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
    }
    assert_eq!(canvas.multi_selection_count(), 1);
    assert!(canvas.selected_nodes.contains("Pkg::BlockA"));

    // 2. Ctrl+Click BlockB adds it to multi-selection
    for evs in [
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::CTRL),
            egui::Event::PointerMoved(center_b),
            egui::Event::PointerButton {
                pos: center_b,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::CTRL,
            },
        ],
        vec![egui::Event::PointerButton {
            pos: center_b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::CTRL,
        }],
    ] {
        let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
    }
    assert_eq!(canvas.multi_selection_count(), 2);
    assert!(canvas.selected_nodes.contains("Pkg::BlockA"));
    assert!(canvas.selected_nodes.contains("Pkg::BlockB"));

    // 3. Drag BlockA by (40, 25): both BlockA and BlockB must receive identical MoveNodes deltas
    let drag_end = center_a + Vec2::new(40.0, 25.0);
    let mut total_a = Vec2::ZERO;
    let mut total_b = Vec2::ZERO;
    for evs in [
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            egui::Event::PointerMoved(center_a),
            egui::Event::PointerButton {
                pos: center_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerMoved(center_a + Vec2::new(15.0, 10.0))],
        vec![egui::Event::PointerMoved(drag_end)],
        vec![egui::Event::PointerButton {
            pos: drag_end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        if let (Some(CanvasAction::MoveNodes { deltas }), _) =
            run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs)
        {
            assert_eq!(
                deltas.len(),
                2,
                "expected 2 unique moved nodes, got {deltas:?}"
            );
            for (k, dx, dy) in deltas {
                if k == "Pkg::BlockA" {
                    total_a += Vec2::new(dx, dy);
                } else if k == "Pkg::BlockB" {
                    total_b += Vec2::new(dx, dy);
                } else {
                    panic!("unexpected node key {k}");
                }
            }
        }
    }
    assert!(
        (total_a.x - 40.0).abs() < 1.0 && (total_a.y - 25.0).abs() < 1.0,
        "expected BlockA moved ~(40, 25), got {total_a:?}"
    );
    assert!(
        (total_b - total_a).length() < 0.01,
        "expected BlockB moved identically to BlockA: {total_b:?} vs {total_a:?}"
    );

    // 4. Shift+Click BlockA toggles it off while keeping BlockB selected
    for evs in [
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            egui::Event::PointerMoved(center_a),
            egui::Event::PointerButton {
                pos: center_a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::SHIFT,
            },
        ],
        vec![egui::Event::PointerButton {
            pos: center_a,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::SHIFT,
        }],
    ] {
        let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
    }
    assert_eq!(canvas.multi_selection_count(), 1);
    assert!(!canvas.selected_nodes.contains("Pkg::BlockA"));
    assert!(canvas.selected_nodes.contains("Pkg::BlockB"));
}

#[test]
fn shift_drag_background_box_selects_multiple_nodes_without_panning() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;

    let (_, rect) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let box_start = rect.min + Vec2::new(60.0, 60.0);
    let box_end = rect.min + Vec2::new(640.0, 220.0);

    for evs in [
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            egui::Event::PointerMoved(box_start),
            egui::Event::PointerButton {
                pos: box_start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::SHIFT,
            },
        ],
        vec![egui::Event::PointerMoved(box_start + Vec2::new(40.0, 20.0))],
        vec![egui::Event::PointerMoved(box_end)],
        vec![egui::Event::PointerButton {
            pos: box_end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::SHIFT,
        }],
    ] {
        let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, evs);
    }

    assert_eq!(canvas.multi_selection_count(), 2);
    assert!(canvas.selected_nodes.contains("Pkg::BlockA"));
    assert!(canvas.selected_nodes.contains("Pkg::BlockB"));
    assert_eq!(
        canvas.pan,
        Vec2::ZERO,
        "marquee box-select must not pan canvas"
    );
}

#[test]
fn collect_dragged_keys_deduplicates_parent_and_nested_children() {
    let mut nodes = BTreeMap::new();
    for k in ["Sys", "Sys/SubA", "Other"] {
        let parts: Vec<_> = k.split('/').map(ElementId::new).collect();
        let path = InstancePath(parts);
        nodes.insert(
            k.to_string(),
            PositionedNode {
                path,
                parent: None,
                label: k.into(),
                shape: NodeShape::PartBlock,
                rect: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 60.0,
                },
                ports: vec![],
            },
        );
    }
    let layout = LayoutOutput {
        nodes,
        edges: vec![],
        bounds: Rect2 {
            x: 0.0,
            y: 0.0,
            w: 500.0,
            h: 500.0,
        },
    };
    let mut canvas = DiagramCanvas::default();
    canvas.selected_nodes.insert("Sys".into());
    canvas.selected_nodes.insert("Sys/SubA".into());
    canvas.selected_nodes.insert("Other".into());

    let dragged = canvas.collect_dragged_keys("Sys", &layout);
    assert_eq!(
        dragged,
        vec![
            "Other".to_string(),
            "Sys".to_string(),
            "Sys/SubA".to_string()
        ]
    );
}

#[test]
fn focus_mode_detects_incident_edges_for_selected_node_and_port() {
    let (mut layout, _) = test_layout();
    let id_c = ElementId::new("Pkg::BlockC");
    let path_c = InstancePath::root(id_c);
    layout.nodes.insert(
        path_c.canonical_key(),
        PositionedNode {
            path: path_c,
            parent: None,
            label: "BlockC".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 100.0,
                y: 300.0,
                w: 180.0,
                h: 80.0,
            },
            ports: vec![PositionedPort {
                name: "pOut".into(),
                direction: PortDirection::Out,
                is_conjugated: false,
                anchor: Point2 { x: 280.0, y: 340.0 },
                offset: 0.5,
                normal: Point2 { x: 1.0, y: 0.0 },
                side: PortSide::Right,
                type_label: None,
            }],
        },
    );
    layout.edges = vec![
        RoutedEdge {
            id: "e_ab".into(),
            canonical_key: "e_ab".into(),
            kind: RelationshipKind::Connection,
            label: Some("ab".into()),
            guard: None,
            end_labels: None,
            waypoints: vec![Point2 { x: 280.0, y: 140.0 }, Point2 { x: 420.0, y: 140.0 }],
        },
        RoutedEdge {
            id: "e_cd".into(),
            canonical_key: "e_cd".into(),
            kind: RelationshipKind::Connection,
            label: Some("cd".into()),
            guard: None,
            end_labels: None,
            waypoints: vec![Point2 { x: 280.0, y: 340.0 }, Point2 { x: 600.0, y: 340.0 }],
        },
    ];

    let mut canvas = DiagramCanvas::default();
    assert!(!canvas.has_focus_selection());
    canvas.selected = Some(InstancePath::root(ElementId::new("Pkg::BlockA")));
    assert!(canvas.has_focus_selection());
    assert!(canvas.is_edge_incident_to_selection(0, &layout.edges[0], &layout));
    assert!(!canvas.is_edge_incident_to_selection(1, &layout.edges[1], &layout));

    canvas.selected = None;
    canvas.selected_port = Some(("Pkg::BlockC".into(), "pOut".into()));
    assert!(!canvas.is_edge_incident_to_selection(0, &layout.edges[0], &layout));
    assert!(canvas.is_edge_incident_to_selection(1, &layout.edges[1], &layout));
}

#[test]
fn visible_edges_count_deduplicates_multi_segment_rtree_entries() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    layout.edges.push(RoutedEdge {
        id: "multi_seg".into(),
        canonical_key: "multi_seg".into(),
        kind: RelationshipKind::Connection,
        label: None,
        guard: None,
        end_labels: None,
        waypoints: vec![
            Point2 { x: 280.0, y: 120.0 },
            Point2 { x: 350.0, y: 120.0 },
            Point2 { x: 350.0, y: 160.0 },
            Point2 { x: 420.0, y: 160.0 },
        ],
    });
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;
    let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    assert_eq!(canvas.last_visible_edges, 1);
}

#[test]
fn canvas_renders_cleanly_in_light_and_dark_themes() {
    let ctx = egui::Context::default();
    let (layout, meta) = test_layout();
    let mut canvas = DiagramCanvas::default();
    canvas.rebuild_spatial_index(&layout);
    let mut tool = None;
    for mode in [
        crate::ui::theme::ThemeMode::Dark,
        crate::ui::theme::ThemeMode::Light,
    ] {
        crate::ui::theme::apply_theme(&ctx, mode);
        let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
        assert_eq!(canvas.last_visible_nodes, 2);
    }
}

#[test]
fn nested_package_folders_are_detected_as_containers_with_true_depths() {
    let src = r#"package QualifiedNameImportTest {
    package P1 {
        part def A;
    }
    package P2 {
        package P2a {
            public import P1::*;
        }
        part x : P2a::A;
    }
}"#;
    let mut files = BTreeMap::new();
    files.insert("qname.sysml".into(), src.into());
    let graph = syssur_lang::SysmlEngine::parse_workspace(&files).graph;

    let (input, meta) = crate::views::build_layout_input_for_view(
        &graph,
        &crate::views::ViewScope::AdHocRoot(ElementId::new("QualifiedNameImportTest")),
        syssur_model::ViewKind::General,
        syssur_layout::LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&input);
    let mut canvas = DiagramCanvas::default();
    canvas.rebuild_spatial_index(&layout);

    let root = layout
        .nodes
        .get("QualifiedNameImportTest")
        .expect("root package");
    let p2 = layout
        .nodes
        .get("QualifiedNameImportTest::P2")
        .expect("P2 package");
    let p2a = layout
        .nodes
        .get("QualifiedNameImportTest::P2::P2a")
        .expect("P2a package");
    let p1 = layout
        .nodes
        .get("QualifiedNameImportTest::P1")
        .expect("P1 package");

    assert!(
        canvas.is_container_node(root),
        "QualifiedNameImportTest must be detected as a container so its name renders in its tab"
    );
    assert!(
        canvas.is_container_node(p2),
        "P2 must be detected as a container so its name renders in its tab instead of behind P2a"
    );
    assert!(
        canvas.is_container_node(p1),
        "P1 owns part def A so P1 must enclose A as a container"
    );
    assert!(!canvas.is_container_node(p2a));
    assert_eq!(canvas.node_depth(root), 0);
    assert_eq!(canvas.node_depth(p2), 1);
    assert_eq!(canvas.node_depth(p2a), 2);
    assert_eq!(canvas.node_depth(p1), 1);

    // Owned elements are nested inside their owning PackageFolder
    let part_a = layout
        .nodes
        .get("QualifiedNameImportTest::P1::A")
        .expect("part def A");
    assert_eq!(
        part_a.parent.as_ref().map(|p| p.canonical_key()),
        Some("QualifiedNameImportTest::P1".to_string())
    );
    assert_eq!(canvas.node_depth(part_a), 2);

    let part_x = layout
        .nodes
        .get("QualifiedNameImportTest::P2::x")
        .expect("part x");
    assert_eq!(
        part_x.parent.as_ref().map(|p| p.canonical_key()),
        Some("QualifiedNameImportTest::P2".to_string())
    );
    assert_eq!(canvas.node_depth(part_x), 2);

    // Dragging the root package should drag all nested child packages and their owned parts rigidly
    let dragged = canvas.collect_dragged_keys("QualifiedNameImportTest", &layout);
    assert!(dragged.contains(&"QualifiedNameImportTest::P1".to_string()));
    assert!(dragged.contains(&"QualifiedNameImportTest::P1::A".to_string()));
    assert!(dragged.contains(&"QualifiedNameImportTest::P2".to_string()));
    assert!(dragged.contains(&"QualifiedNameImportTest::P2::P2a".to_string()));
    assert!(dragged.contains(&"QualifiedNameImportTest::P2::x".to_string()));

    // Verify rendering succeeds cleanly without panics (including AliasImport nested packages)
    let ctx = egui::Context::default();
    let mut tool = None;
    let _ = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);

    let alias_src = r#"package AliasImport {
    package Definitions {
        part def Vehicle;
        alias Car for Vehicle;
    }
    package Usages {
        private import Definitions::Car;
        part vehicle : Car;
    }
}"#;
    let mut alias_files = BTreeMap::new();
    alias_files.insert("alias.sysml".into(), alias_src.into());
    let alias_graph = syssur_lang::SysmlEngine::parse_workspace(&alias_files).graph;
    let (alias_input, alias_meta) = crate::views::build_layout_input_for_view(
        &alias_graph,
        &crate::views::ViewScope::AdHocRoot(ElementId::new("AliasImport")),
        syssur_model::ViewKind::General,
        syssur_layout::LayoutDirection::TopToBottom,
    );
    let alias_layout = syssur_layout::compute_deterministic_layout(&alias_input);
    canvas.rebuild_spatial_index(&alias_layout);
    let defs = alias_layout
        .nodes
        .get("AliasImport::Definitions")
        .expect("Definitions package");
    let usages = alias_layout
        .nodes
        .get("AliasImport::Usages")
        .expect("Usages package");
    assert!(canvas.is_container_node(defs));
    assert!(canvas.is_container_node(usages));
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &alias_layout,
        &alias_meta,
        &mut tool,
        vec![],
    );
}

#[test]
fn render_lod_shows_micro_compartments_at_typical_fit_zoom() {
    use super::RenderLod;
    assert_eq!(RenderLod::from_zoom(0.74), RenderLod::Micro);
    assert_eq!(RenderLod::from_zoom(0.50), RenderLod::Micro);
    assert_eq!(RenderLod::from_zoom(0.45), RenderLod::Micro);
    assert_eq!(RenderLod::from_zoom(0.35), RenderLod::Mid);
    assert_eq!(RenderLod::from_zoom(0.20), RenderLod::Macro);
}

#[test]
fn selected_non_port_edge_exposes_draggable_start_and_end_anchor_handles() {
    let ctx = egui::Context::default();
    let (mut layout, meta) = test_layout();
    layout.edges = vec![RoutedEdge {
        id: "e_ab".into(),
        canonical_key: "Pkg::A->Pkg::B".into(),
        kind: RelationshipKind::Connection,
        label: None,
        guard: None,
        end_labels: None,
        waypoints: vec![Point2 { x: 200.0, y: 120.0 }, Point2 { x: 400.0, y: 120.0 }],
    }];
    layout.nodes.insert(
        "Pkg::A".into(),
        PositionedNode {
            path: InstancePath::root(ElementId::new("Pkg::A")),
            parent: None,
            label: "A".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 60.0,
                y: 90.0,
                w: 140.0,
                h: 60.0,
            },
            ports: vec![],
        },
    );
    layout.nodes.insert(
        "Pkg::B".into(),
        PositionedNode {
            path: InstancePath::root(ElementId::new("Pkg::B")),
            parent: None,
            label: "B".into(),
            shape: NodeShape::PartBlock,
            rect: Rect2 {
                x: 400.0,
                y: 90.0,
                w: 140.0,
                h: 60.0,
            },
            ports: vec![],
        },
    );
    let mut canvas = DiagramCanvas {
        pan: Vec2::ZERO,
        zoom: 1.0,
        selected_edge: Some(0),
        ..Default::default()
    };
    canvas.rebuild_spatial_index(&layout);
    let origin = Pos2::ZERO;

    let src_hit = canvas
        .hit_test_selected_edge_anchor(&layout, Pos2::new(200.0, 120.0), origin)
        .expect("expected source anchor hit");
    assert_eq!(src_hit.0, "Pkg::A->Pkg::B");
    assert!(src_hit.1);

    let dst_hit = canvas
        .hit_test_selected_edge_anchor(&layout, Pos2::new(400.0, 120.0), origin)
        .expect("expected target anchor hit");
    assert_eq!(dst_hit.0, "Pkg::A->Pkg::B");
    assert!(!dst_hit.1);

    let mut tool = None;
    let (_, avail) = run_canvas_step(&ctx, &mut canvas, &layout, &meta, &mut tool, vec![]);
    let start_screen = canvas.world_to_screen(Pos2::new(200.0, 120.0), avail.min);
    let drag_screen = canvas.world_to_screen(Pos2::new(200.0, 145.0), avail.min);
    let _ = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![
            egui::Event::PointerMoved(start_screen),
            egui::Event::PointerButton {
                pos: start_screen,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (act, _) = run_canvas_step(
        &ctx,
        &mut canvas,
        &layout,
        &meta,
        &mut tool,
        vec![egui::Event::PointerMoved(drag_screen)],
    );
    assert!(
        matches!(
            act,
            Some(CanvasAction::SetEdgeAnchor {
                ref canonical_key,
                is_source: true,
                placement: Some(_),
            }) if canonical_key == "Pkg::A->Pkg::B"
        ),
        "expected SetEdgeAnchor action during drag, got {act:?}"
    );
}

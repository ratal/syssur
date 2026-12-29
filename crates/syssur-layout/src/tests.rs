use super::*;
use crate::routing::segment_intersects_rect;
use syssur_model::{ElementId, InstancePath, PortDirection, RelationshipKind, Span};

fn sample_input() -> LayoutInput {
    let p1 = InstancePath::root(ElementId::new("Power::battery"));
    let p2 = InstancePath::root(ElementId::new("Power::motor"));
    let p3 = InstancePath::root(ElementId::new("Power::controller"));
    LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: p1.clone(),
                parent: None,
                label: "battery".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "powerOut".into(),
                    direction: PortDirection::Out,
                    is_conjugated: false,
                    type_label: Some("PowerPort".into()),
                    span: Span::new("power.sysml", 10, 20),
                }],
                span: Span::new("power.sysml", 5, 30),
            },
            LayoutNodeSpec {
                path: p2.clone(),
                parent: None,
                label: "motor".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "powerIn".into(),
                    direction: PortDirection::Out,
                    is_conjugated: true,
                    type_label: Some("~PowerPort".into()),
                    span: Span::new("power.sysml", 45, 55),
                }],
                span: Span::new("power.sysml", 40, 60),
            },
            LayoutNodeSpec {
                path: p3.clone(),
                parent: None,
                label: "controller".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("power.sysml", 70, 90),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "powerBus".into(),
            source_node: p1,
            source_port: Some("powerOut".into()),
            target_node: p2,
            target_port: Some("powerIn".into()),
            kind: RelationshipKind::Interface,
            label: Some("PowerInterface".into()),
            guard: None,
            end_labels: None,
            span: Span::new("power.sysml", 100, 120),
        }],
    }
}

#[test]
fn layout_is_bit_for_bit_identical_regardless_of_input_order() {
    let forward = sample_input();
    let mut reversed = forward.clone();
    reversed.nodes.reverse();
    reversed.edges.reverse();

    let out_a = compute_deterministic_layout(&forward);
    let out_b = compute_deterministic_layout(&reversed);
    assert_eq!(out_a, out_b);

    for edge in &out_a.edges {
        assert!(edge.waypoints.len() >= 2);
        for w in edge.waypoints.windows(2) {
            let dx = (w[0].x - w[1].x).abs();
            let dy = (w[0].y - w[1].y).abs();
            assert!(
                dx < 0.1 || dy < 0.1,
                "non-orthogonal segment: {:?} -> {:?}",
                w[0],
                w[1]
            );
        }
    }
}

#[test]
fn top_to_bottom_action_flow_with_loop_back_edge_is_orthogonal() {
    let root = InstancePath::root(ElementId::new("Behavior::Story"));
    let start = root.push(ElementId::new("start"));
    let merge = root.push(ElementId::new("mergeChime"));
    let act = root.push(ElementId::new("BeginChime"));
    let decide = root.push(ElementId::new("decideChime"));
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: root.clone(),
                parent: None,
                label: "Story".into(),
                shape: NodeShape::ActionBox,
                width: 240.0,
                height: 180.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("b.sysml", 1, 10),
            },
            LayoutNodeSpec {
                path: start.clone(),
                parent: Some(root.clone()),
                label: "start".into(),
                shape: NodeShape::StartCircle,
                width: 28.0,
                height: 28.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("b.sysml", 12, 20),
            },
            LayoutNodeSpec {
                path: merge.clone(),
                parent: Some(root.clone()),
                label: "mergeChime".into(),
                shape: NodeShape::MergeDiamond,
                width: 36.0,
                height: 36.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("b.sysml", 22, 30),
            },
            LayoutNodeSpec {
                path: act.clone(),
                parent: Some(root.clone()),
                label: "BeginChime".into(),
                shape: NodeShape::ActionBox,
                width: 160.0,
                height: 48.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("b.sysml", 32, 40),
            },
            LayoutNodeSpec {
                path: decide.clone(),
                parent: Some(root),
                label: "decideChime".into(),
                shape: NodeShape::DecideDiamond,
                width: 36.0,
                height: 36.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("b.sysml", 42, 50),
            },
        ],
        edges: vec![
            LayoutEdgeSpec {
                id: "e1".into(),
                source_node: start,
                source_port: None,
                target_node: merge.clone(),
                target_port: None,
                kind: RelationshipKind::Succession,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("b.sysml", 60, 70),
            },
            LayoutEdgeSpec {
                id: "e2".into(),
                source_node: merge.clone(),
                source_port: None,
                target_node: act.clone(),
                target_port: None,
                kind: RelationshipKind::Succession,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("b.sysml", 72, 80),
            },
            LayoutEdgeSpec {
                id: "e3".into(),
                source_node: act,
                source_port: None,
                target_node: decide.clone(),
                target_port: None,
                kind: RelationshipKind::Succession,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("b.sysml", 82, 90),
            },
            LayoutEdgeSpec {
                id: "e4_loop".into(),
                source_node: decide,
                source_port: None,
                target_node: merge,
                target_port: None,
                kind: RelationshipKind::Succession,
                label: None,
                guard: Some("timeElapsed == false".into()),
                end_labels: None,
                span: Span::new("b.sysml", 92, 110),
            },
        ],
    };

    let out = compute_deterministic_layout(&input);
    assert_eq!(out.edges.len(), 4);
    assert_eq!(out.edges[3].guard.as_deref(), Some("timeElapsed == false"));
    for edge in &out.edges {
        for w in edge.waypoints.windows(2) {
            let dx = (w[0].x - w[1].x).abs();
            let dy = (w[0].y - w[1].y).abs();
            assert!(dx < 0.1 || dy < 0.1);
        }
    }
}

#[test]
fn node_positions_move_node_and_reroute_orthogonally_then_reset() {
    let input = sample_input();
    let baseline = compute_deterministic_layout(&input);
    let key = "Power::battery".to_string();
    let base_rect = baseline.nodes.get(&key).unwrap().rect;

    let mut positions = BTreeMap::new();
    positions.insert(
        key.clone(),
        Point2 {
            x: base_rect.x + 80.0,
            y: base_rect.y + 40.0,
        },
    );
    let moved = compute_layout_with_overrides(&input, &positions);
    let moved_rect = moved.nodes.get(&key).unwrap().rect;

    assert!((moved_rect.x - (base_rect.x + 80.0)).abs() < 0.01);
    assert!((moved_rect.y - (base_rect.y + 40.0)).abs() < 0.01);
    for edge in &moved.edges {
        assert!(edge.waypoints.len() >= 2);
        for w in edge.waypoints.windows(2) {
            let dx = (w[0].x - w[1].x).abs();
            let dy = (w[0].y - w[1].y).abs();
            assert!(dx < 0.1 || dy < 0.1);
        }
    }

    let reset = compute_layout_with_overrides(&input, &BTreeMap::new());
    assert_eq!(baseline, reset);
}

#[test]
fn routed_edge_never_crosses_source_target_or_intermediate_blocks() {
    let p_src = InstancePath::root(ElementId::new("Pkg::src"));
    let p_mid = InstancePath::root(ElementId::new("Pkg::blocker"));
    let p_dst = InstancePath::root(ElementId::new("Pkg::dst"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: p_src.clone(),
                parent: None,
                label: "src".into(),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "pOut".into(),
                    direction: PortDirection::Out,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 1, 5),
                }],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: p_mid.clone(),
                parent: None,
                label: "blocker".into(),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 12, 20),
            },
            LayoutNodeSpec {
                path: p_dst.clone(),
                parent: None,
                label: "dst".into(),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "pIn".into(),
                    direction: PortDirection::In,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 22, 28),
                }],
                span: Span::new("m.sysml", 21, 30),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "link".into(),
            source_node: p_src.clone(),
            source_port: Some("pOut".into()),
            target_node: p_dst.clone(),
            target_port: Some("pIn".into()),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 40, 50),
        }],
    };

    let mut base = compute_deterministic_layout(&input);
    let src_r = base.nodes[&p_src.canonical_key()].rect;
    let dst_r = base.nodes[&p_dst.canonical_key()].rect;
    let mut node_positions = BTreeMap::new();
    node_positions.insert(
        p_mid.canonical_key(),
        Point2 {
            x: (src_r.x + dst_r.x) * 0.5,
            y: (src_r.y + dst_r.y) * 0.5,
        },
    );
    let mut port_overrides = BTreeMap::new();
    port_overrides.insert(
        (p_src.canonical_key(), "pOut".into()),
        PortPlacement {
            side: PortSide::Left,
            offset: 0.5,
        },
    );
    port_overrides.insert(
        (p_dst.canonical_key(), "pIn".into()),
        PortPlacement {
            side: PortSide::Right,
            offset: 0.5,
        },
    );

    base = compute_layout_with_port_overrides(&input, &node_positions, &port_overrides);
    let wps = &base.edges[0].waypoints;
    assert!(wps.len() >= 4);
    for seg in wps[1..wps.len() - 1].windows(2) {
        for node in base.nodes.values() {
            assert!(
                !segment_intersects_rect(seg[0], seg[1], node.rect, -0.5),
                "edge segment {:?} -> {:?} crossed block '{}' {:?}",
                seg[0],
                seg[1],
                node.label,
                node.rect
            );
        }
    }
}

#[test]
fn port_placement_faces_connected_neighbor_and_honors_user_override() {
    let p_a = InstancePath::root(ElementId::new("Pkg::a"));
    let p_b = InstancePath::root(ElementId::new("Pkg::b"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: p_a.clone(),
                parent: None,
                label: "a".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "ioPort".into(),
                    direction: PortDirection::InOut,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 5, 10),
                }],
                span: Span::new("m.sysml", 1, 12),
            },
            LayoutNodeSpec {
                path: p_b.clone(),
                parent: None,
                label: "b".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "ioIn".into(),
                    direction: PortDirection::InOut,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 20, 25),
                }],
                span: Span::new("m.sysml", 15, 28),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "ab".into(),
            source_node: p_a.clone(),
            source_port: Some("ioPort".into()),
            target_node: p_b.clone(),
            target_port: Some("ioIn".into()),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 30, 40),
        }],
    };

    let out = compute_deterministic_layout(&input);
    let port_a = &out.nodes[&p_a.canonical_key()].ports[0];
    let port_b = &out.nodes[&p_b.canonical_key()].ports[0];
    assert_eq!(port_a.side, PortSide::Right);
    assert_eq!(port_b.side, PortSide::Left);

    let mut ovr = BTreeMap::new();
    ovr.insert(
        (p_a.canonical_key(), "ioPort".into()),
        PortPlacement {
            side: PortSide::Top,
            offset: 0.3,
        },
    );
    let out_ovr = compute_layout_with_port_overrides(&input, &BTreeMap::new(), &ovr);
    let port_a_ovr = &out_ovr.nodes[&p_a.canonical_key()].ports[0];
    assert_eq!(port_a_ovr.side, PortSide::Top);
    assert!((port_a_ovr.offset - 0.3).abs() < 0.01);
    let node_a_rect = out_ovr.nodes[&p_a.canonical_key()].rect;
    assert!((port_a_ovr.anchor.x - (node_a_rect.x + node_a_rect.w * 0.3)).abs() < 0.5);
    assert!((port_a_ovr.anchor.y - node_a_rect.y).abs() < 0.5);
}

#[test]
fn three_level_compound_containers_enclose_descendants_bottom_up() {
    let root = InstancePath::root(ElementId::new("RoverSystem::InspectionRover"));
    let sub = root.push(ElementId::new("RoverSystem::InspectionRover::energy"));
    let leaf_a = sub.push(ElementId::new(
        "RoverSystem::InspectionRover::energy::battery",
    ));
    let leaf_b = sub.push(ElementId::new(
        "RoverSystem::InspectionRover::energy::distribution",
    ));

    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: root.clone(),
                parent: None,
                label: "InspectionRover".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("s.sysml", 1, 20),
            },
            LayoutNodeSpec {
                path: sub.clone(),
                parent: Some(root.clone()),
                label: "energy".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("s.sysml", 25, 40),
            },
            LayoutNodeSpec {
                path: leaf_a.clone(),
                parent: Some(sub.clone()),
                label: "battery".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 90.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "supply".into(),
                    direction: PortDirection::Out,
                    is_conjugated: false,
                    type_label: Some("PowerPort".into()),
                    span: Span::new("s.sysml", 45, 50),
                }],
                span: Span::new("s.sysml", 42, 60),
            },
            LayoutNodeSpec {
                path: leaf_b.clone(),
                parent: Some(sub.clone()),
                label: "distribution".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 90.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "input".into(),
                    direction: PortDirection::In,
                    is_conjugated: false,
                    type_label: Some("PowerPort".into()),
                    span: Span::new("s.sysml", 65, 70),
                }],
                span: Span::new("s.sysml", 62, 80),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "batterySupply#0".into(),
            source_node: leaf_a.clone(),
            source_port: Some("supply".into()),
            target_node: leaf_b.clone(),
            target_port: Some("input".into()),
            kind: RelationshipKind::Connection,
            label: Some("batterySupply".into()),
            guard: None,
            end_labels: None,
            span: Span::new("s.sysml", 82, 95),
        }],
    };

    let out = compute_deterministic_layout(&input);
    let r_root = out.nodes[&root.canonical_key()].rect;
    let r_sub = out.nodes[&sub.canonical_key()].rect;
    let r_a = out.nodes[&leaf_a.canonical_key()].rect;
    let r_b = out.nodes[&leaf_b.canonical_key()].rect;

    assert!(
        r_sub.x <= r_a.x - 20.0 && r_sub.y <= r_a.y - 40.0,
        "sub container must enclose leaf_a with header clearance: sub={r_sub:?}, a={r_a:?}"
    );
    assert!(
        r_sub.x + r_sub.w >= r_b.x + r_b.w + 20.0 && r_sub.y + r_sub.h >= r_b.y + r_b.h + 18.0,
        "sub container must enclose leaf_b: sub={r_sub:?}, b={r_b:?}"
    );
    assert!(
        r_root.x <= r_sub.x - 20.0
            && r_root.y <= r_sub.y - 40.0
            && r_root.x + r_root.w >= r_sub.x + r_sub.w + 20.0
            && r_root.y + r_root.h >= r_sub.y + r_sub.h + 18.0,
        "root container must enclose sub container: root={r_root:?}, sub={r_sub:?}"
    );
    assert_eq!(out.edges.len(), 1);
    assert!(out.edges[0].waypoints.len() >= 2);
}

#[test]
fn compound_plus_disconnected_components_never_overlap() {
    let comp = InstancePath::root(ElementId::new("Pkg::CoolingAssembly"));
    let child_a = comp.push(ElementId::new("Pkg::CoolingAssembly::fan"));
    let child_b = comp.push(ElementId::new("Pkg::CoolingAssembly::temp"));
    let sensor = InstancePath::root(ElementId::new("Pkg::Sensor"));
    let p_sensor = InstancePath::root(ElementId::new("Pkg::PressureSensor"));
    let t_sensor = InstancePath::root(ElementId::new("Pkg::TemperatureSensor"));

    let mut nodes = vec![
        LayoutNodeSpec {
            path: comp.clone(),
            parent: None,
            label: "CoolingAssembly".into(),
            shape: NodeShape::PartBlock,
            width: 180.0,
            height: 86.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 10, 20),
        },
        LayoutNodeSpec {
            path: child_a,
            parent: Some(comp.clone()),
            label: "fan".into(),
            shape: NodeShape::PartBlock,
            width: 150.0,
            height: 60.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 21, 30),
        },
        LayoutNodeSpec {
            path: child_b,
            parent: Some(comp.clone()),
            label: "temp".into(),
            shape: NodeShape::PartBlock,
            width: 150.0,
            height: 60.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 31, 40),
        },
        LayoutNodeSpec {
            path: sensor.clone(),
            parent: None,
            label: "Sensor".into(),
            shape: NodeShape::PartBlock,
            width: 160.0,
            height: 70.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 41, 50),
        },
        LayoutNodeSpec {
            path: p_sensor.clone(),
            parent: None,
            label: "PressureSensor".into(),
            shape: NodeShape::PartBlock,
            width: 190.0,
            height: 70.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 51, 60),
        },
        LayoutNodeSpec {
            path: t_sensor.clone(),
            parent: None,
            label: "TemperatureSensor".into(),
            shape: NodeShape::PartBlock,
            width: 210.0,
            height: 70.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 61, 70),
        },
    ];
    for i in 0..8 {
        nodes.push(LayoutNodeSpec {
            path: InstancePath::root(ElementId::new(format!("Pkg::Standalone{i}"))),
            parent: None,
            label: format!("Standalone{i}"),
            shape: NodeShape::PartBlock,
            width: 170.0,
            height: 75.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("c.sysml", 100 + i * 10, 108 + i * 10),
        });
    }

    let edges = vec![
        LayoutEdgeSpec {
            id: "s1".into(),
            source_node: p_sensor,
            source_port: None,
            target_node: sensor.clone(),
            target_port: None,
            kind: RelationshipKind::Specialization,
            label: Some(":>".into()),
            guard: None,
            end_labels: None,
            span: Span::new("c.sysml", 51, 60),
        },
        LayoutEdgeSpec {
            id: "s2".into(),
            source_node: t_sensor,
            source_port: None,
            target_node: sensor,
            target_port: None,
            kind: RelationshipKind::Specialization,
            label: Some(":>".into()),
            guard: None,
            end_labels: None,
            span: Span::new("c.sysml", 61, 70),
        },
    ];

    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 0.0,
        nodes: nodes.clone(),
        edges: edges.clone(),
    };
    let out = compute_deterministic_layout(&input);

    let top_keys: Vec<_> = nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .map(|n| n.path.canonical_key())
        .collect();
    for i in 0..top_keys.len() {
        for j in (i + 1)..top_keys.len() {
            let a = out.nodes[&top_keys[i]].rect;
            let b = out.nodes[&top_keys[j]].rect;
            assert!(
                a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                "nodes {} ({a:?}) and {} ({b:?}) must not overlap",
                top_keys[i],
                top_keys[j]
            );
        }
    }

    let mut edges = edges;
    nodes.reverse();
    edges.reverse();
    let rev_out = compute_deterministic_layout(&LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 0.0,
        nodes,
        edges,
    });
    assert_eq!(out, rev_out);
}

#[test]
fn compound_container_header_height_keeps_children_below_attributes_and_separates_siblings() {
    let root = InstancePath::root(ElementId::new("Pkg::vehicle_a"));
    let mid = root.push(ElementId::new("Pkg::vehicle_a::axleAssembly"));
    let leaf = mid.push(ElementId::new("Pkg::vehicle_a::axleAssembly::wheel"));
    let sib = root.push(ElementId::new("Pkg::vehicle_a::fuelTank"));

    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: root.clone(),
                parent: None,
                label: "vehicle_a".into(),
                shape: NodeShape::PartBlock,
                width: 240.0,
                height: 200.0,
                header_height: 210.0,
                ports: vec![],
                span: Span::new("v.sysml", 1, 10),
            },
            LayoutNodeSpec {
                path: mid.clone(),
                parent: Some(root.clone()),
                label: "axleAssembly".into(),
                shape: NodeShape::PartBlock,
                width: 180.0,
                height: 110.0,
                header_height: 110.0,
                ports: vec![],
                span: Span::new("v.sysml", 12, 20),
            },
            LayoutNodeSpec {
                path: leaf.clone(),
                parent: Some(mid.clone()),
                label: "wheel".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 70.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("v.sysml", 22, 30),
            },
            LayoutNodeSpec {
                path: sib.clone(),
                parent: Some(root.clone()),
                label: "fuelTank".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 90.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("v.sysml", 32, 40),
            },
        ],
        edges: vec![],
    };

    let out = compute_deterministic_layout(&input);
    let r_root = out.nodes[&root.canonical_key()].rect;
    let r_mid = out.nodes[&mid.canonical_key()].rect;
    let r_leaf = out.nodes[&leaf.canonical_key()].rect;
    let r_sib = out.nodes[&sib.canonical_key()].rect;

    assert!(
        r_mid.y >= r_root.y + 210.0 - 0.5,
        "mid child must sit below root header/attributes: root={r_root:?}, mid={r_mid:?}"
    );
    assert!(
        r_sib.y >= r_root.y + 210.0 - 0.5,
        "sib child must sit below root header/attributes: root={r_root:?}, sib={r_sib:?}"
    );
    assert!(
        r_leaf.y >= r_mid.y + 110.0 - 0.5,
        "leaf must sit below mid header/attributes: mid={r_mid:?}, leaf={r_leaf:?}"
    );
    assert!(
        r_mid.x + r_mid.w <= r_sib.x + 0.5
            || r_sib.x + r_sib.w <= r_mid.x + 0.5
            || r_mid.y + r_mid.h <= r_sib.y + 0.5
            || r_sib.y + r_sib.h <= r_mid.y + 0.5,
        "siblings mid ({r_mid:?}) and sib ({r_sib:?}) must not overlap"
    );

    let mut offsets = BTreeMap::new();
    offsets.insert(mid.canonical_key(), Point2 { x: 0.0, y: -150.0 });
    let moved = compute_layout_with_overrides(&input, &offsets);
    let mr_root = moved.nodes[&root.canonical_key()].rect;
    let mr_mid = moved.nodes[&mid.canonical_key()].rect;
    assert!(
        mr_root.y <= mr_mid.y - 210.0 + 0.5,
        "dragged child must expand parent with header_height clearance: root={mr_root:?}, mid={mr_mid:?}"
    );
}

#[test]
fn sequence_lifelines_and_messages_lay_out_chronologically_and_horizontally() {
    let frame = InstancePath::root(ElementId::new("SequenceExample::Exchange"));
    let client = frame.push(ElementId::new("SequenceExample::Exchange::client"));
    let server = frame.push(ElementId::new("SequenceExample::Exchange::server"));

    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.0,
        nodes: vec![
            LayoutNodeSpec {
                path: frame.clone(),
                parent: None,
                label: "Exchange".into(),
                shape: NodeShape::GenericElement,
                width: 240.0,
                height: 180.0,
                header_height: 48.0,
                ports: vec![],
                span: Span::new("seq.sysml", 1, 100),
            },
            LayoutNodeSpec {
                path: client.clone(),
                parent: Some(frame.clone()),
                label: "client".into(),
                shape: NodeShape::Lifeline,
                width: 130.0,
                height: 160.0,
                header_height: 0.0,
                ports: vec![
                    LayoutPortSpec {
                        name: "sent".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("seq.sysml", 20, 30),
                    },
                    LayoutPortSpec {
                        name: "received".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("seq.sysml", 32, 42),
                    },
                ],
                span: Span::new("seq.sysml", 15, 45),
            },
            LayoutNodeSpec {
                path: server.clone(),
                parent: Some(frame.clone()),
                label: "server".into(),
                shape: NodeShape::Lifeline,
                width: 130.0,
                height: 160.0,
                header_height: 0.0,
                ports: vec![
                    LayoutPortSpec {
                        name: "received".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("seq.sysml", 52, 62),
                    },
                    LayoutPortSpec {
                        name: "sent".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("seq.sysml", 64, 74),
                    },
                ],
                span: Span::new("seq.sysml", 48, 76),
            },
        ],
        edges: vec![
            LayoutEdgeSpec {
                id: "reply".into(),
                source_node: server.clone(),
                source_port: Some("sent".into()),
                target_node: client.clone(),
                target_port: Some("received".into()),
                kind: RelationshipKind::Message,
                label: Some("reply : Reply".into()),
                guard: None,
                end_labels: None,
                span: Span::new("seq.sysml", 85, 92),
            },
            LayoutEdgeSpec {
                id: "request".into(),
                source_node: client.clone(),
                source_port: Some("sent".into()),
                target_node: server.clone(),
                target_port: Some("received".into()),
                kind: RelationshipKind::Message,
                label: Some("request : Request".into()),
                guard: None,
                end_labels: None,
                span: Span::new("seq.sysml", 78, 84),
            },
            LayoutEdgeSpec {
                id: "ord_0".into(),
                source_node: server.clone(),
                source_port: Some("received".into()),
                target_node: server.clone(),
                target_port: Some("sent".into()),
                kind: RelationshipKind::Succession,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("seq.sysml", 93, 99),
            },
        ],
    };

    let out = compute_deterministic_layout(&input);
    let r_frame = out.nodes[&frame.canonical_key()].rect;
    let r_client = out.nodes[&client.canonical_key()].rect;
    let r_server = out.nodes[&server.canonical_key()].rect;

    assert!(
        r_client.x + r_client.w < r_server.x,
        "client and server lifelines must be side-by-side: client={r_client:?}, server={r_server:?}"
    );
    assert!(
        r_frame.x <= r_client.x
            && r_frame.y <= r_client.y - 44.0
            && r_frame.x + r_frame.w >= r_server.x + r_server.w
            && r_frame.y + r_frame.h >= r_server.y + r_server.h,
        "interaction frame must enclose lifelines: frame={r_frame:?}"
    );
    assert_eq!(out.edges.len(), 2, "only Message edges should be emitted");
    let e_req = out.edges.iter().find(|e| e.id == "request").unwrap();
    let e_rep = out.edges.iter().find(|e| e.id == "reply").unwrap();
    assert!((e_req.waypoints[0].y - e_req.waypoints[1].y).abs() < 0.1);
    assert!((e_rep.waypoints[0].y - e_rep.waypoints[1].y).abs() < 0.1);
    assert!(
        e_req.waypoints[0].y < e_rep.waypoints[0].y,
        "request must appear above reply chronologically: req={e_req:?}, rep={e_rep:?}"
    );
}

#[test]
fn compound_container_packs_isolated_children_for_screen_aspect_ratio() {
    let root = InstancePath::root(ElementId::new("Pkg::vehicle_a"));
    let mut nodes = vec![LayoutNodeSpec {
        path: root.clone(),
        parent: None,
        label: "vehicle_a".into(),
        shape: NodeShape::PartBlock,
        width: 240.0,
        height: 120.0,
        header_height: 140.0,
        ports: vec![],
        span: Span::new("v.sysml", 1, 10),
    }];
    let mut child_paths = Vec::new();
    for i in 0..4 {
        let p = root.push(ElementId::new(format!("Pkg::vehicle_a::conn{i}")));
        nodes.push(LayoutNodeSpec {
            path: p.clone(),
            parent: Some(root.clone()),
            label: format!("conn{i}"),
            shape: NodeShape::PartBlock,
            width: 140.0,
            height: 60.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("v.sysml", 20 + i * 10, 28 + i * 10),
        });
        child_paths.push(p);
    }
    for i in 0..20 {
        let p = root.push(ElementId::new(format!("Pkg::vehicle_a::iso{i}")));
        nodes.push(LayoutNodeSpec {
            path: p.clone(),
            parent: Some(root.clone()),
            label: format!("iso{i}"),
            shape: NodeShape::PartBlock,
            width: 150.0,
            height: 60.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("v.sysml", 100 + i * 10, 108 + i * 10),
        });
        child_paths.push(p);
    }
    let edges: Vec<LayoutEdgeSpec> = (0..3)
        .map(|i| LayoutEdgeSpec {
            id: format!("e{i}"),
            source_node: child_paths[i].clone(),
            source_port: None,
            target_node: child_paths[i + 1].clone(),
            target_port: None,
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("v.sysml", 500 + i * 10, 505 + i * 10),
        })
        .collect();

    let wide_input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 16.0 / 9.0,
        nodes: nodes.clone(),
        edges: edges.clone(),
    };
    let wide_out = compute_deterministic_layout(&wide_input);
    let wide_root = wide_out.nodes[&root.canonical_key()].rect;
    let wide_ar = wide_root.w / wide_root.h;
    assert!(
        wide_ar <= 3.0,
        "widescreen packed compound container should stay compact, got w={} h={} (AR={wide_ar})",
        wide_root.w,
        wide_root.h
    );

    for i in 0..child_paths.len() {
        for j in (i + 1)..child_paths.len() {
            let a = wide_out.nodes[&child_paths[i].canonical_key()].rect;
            let b = wide_out.nodes[&child_paths[j].canonical_key()].rect;
            assert!(
                a.x + a.w <= b.x + 0.5
                    || b.x + b.w <= a.x + 0.5
                    || a.y + a.h <= b.y + 0.5
                    || b.y + b.h <= a.y + 0.5,
                "children {i} ({a:?}) and {j} ({b:?}) must not overlap"
            );
        }
    }

    let portrait_out = compute_deterministic_layout(&LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 0.8,
        nodes: nodes.clone(),
        edges: edges.clone(),
    });
    let port_root = portrait_out.nodes[&root.canonical_key()].rect;
    let port_ar = port_root.w / port_root.h;
    assert!(
        port_ar < wide_ar,
        "portrait target_aspect_ratio (0.8 -> AR={port_ar}) must pack narrower/taller than widescreen (AR={wide_ar})"
    );

    let mut rev_nodes = nodes;
    let mut rev_edges = edges;
    rev_nodes.reverse();
    rev_edges.reverse();
    let rev_out = compute_deterministic_layout(&LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 16.0 / 9.0,
        nodes: rev_nodes,
        edges: rev_edges,
    });
    assert_eq!(wide_out, rev_out);
}

#[test]
fn layout_overrides_dsl_round_trips_and_handles_special_chars() {
    let empty = LayoutOverrides::default();
    assert_eq!(empty.to_dsl(LayoutDirection::LeftToRight), None);

    let mut overrides = LayoutOverrides {
        direction: Some(LayoutDirection::TopToBottom),
        aspect_ratio: Some(1.62),
        ..LayoutOverrides::default()
    };
    overrides
        .node_positions
        .insert("Pkg::Rover;Main/battery".into(), Point2 { x: 40.2, y: 0.0 });
    overrides
        .node_sizes
        .insert("Pkg::Rover;Main/battery".into(), (220.4, 110.1));
    overrides.port_overrides.insert(
        ("Pkg::Rover;Main/battery".into(), "powerOut".into()),
        PortPlacement {
            side: PortSide::Right,
            offset: 0.35,
        },
    );
    overrides.edge_waypoints.insert(
        "Pkg::Rover;Main/battery.powerOut->Pkg::Motor.powerIn".into(),
        vec![Point2 { x: 210.0, y: 80.0 }, Point2 { x: 210.0, y: 140.0 }],
    );

    let dsl = overrides
        .to_dsl(LayoutDirection::LeftToRight)
        .expect("non-empty DSL");
    assert!(dsl.starts_with("v2;dir=TB;ar=1.62;"), "got {dsl}");
    assert!(!dsl.contains('\n') && !dsl.contains('"'));

    let parsed = LayoutOverrides::parse_dsl(&dsl).expect("parse DSL");
    assert_eq!(parsed.direction, Some(LayoutDirection::TopToBottom));
    assert!((parsed.aspect_ratio.unwrap() - 1.62).abs() < 0.01);
    assert_eq!(
        parsed.node_positions["Pkg::Rover;Main/battery"],
        Point2 { x: 40.0, y: 0.0 }
    );
    assert_eq!(parsed.node_sizes["Pkg::Rover;Main/battery"], (220.0, 110.0));
    assert_eq!(
        parsed.port_overrides[&("Pkg::Rover;Main/battery".into(), "powerOut".into())],
        PortPlacement {
            side: PortSide::Right,
            offset: 0.35
        }
    );
    assert_eq!(
        parsed.edge_waypoints["Pkg::Rover;Main/battery.powerOut->Pkg::Motor.powerIn"],
        vec![Point2 { x: 210.0, y: 80.0 }, Point2 { x: 210.0, y: 140.0 }]
    );
}

#[test]
fn full_overrides_preserve_sizes_ports_manual_wire_bends_and_canonical_keys() {
    let a = InstancePath::root(ElementId::new("Pkg::A"));
    let b = InstancePath::root(ElementId::new("Pkg::B"));
    let e0 = LayoutEdgeSpec {
        id: "conn#0".into(),
        source_node: a.clone(),
        source_port: Some("outP".into()),
        target_node: b.clone(),
        target_port: Some("inP".into()),
        kind: RelationshipKind::Connection,
        label: Some("power".into()),
        guard: None,
        end_labels: None,
        span: Span::new("m.sysml", 30, 40),
    };
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::PartBlock,
                width: 120.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "outP".into(),
                    direction: PortDirection::Out,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 5, 10),
                }],
                span: Span::new("m.sysml", 1, 12),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::PartBlock,
                width: 120.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "inP".into(),
                    direction: PortDirection::In,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 15, 20),
                }],
                span: Span::new("m.sysml", 13, 25),
            },
        ],
        edges: vec![e0.clone()],
    };

    let keys = compute_canonical_edge_keys(&input.edges);
    assert_eq!(keys, vec!["Pkg::A.outP->Pkg::B.inP"]);

    let mut overrides = LayoutOverrides::default();
    overrides.node_sizes.insert("Pkg::A".into(), (210.0, 95.0));
    overrides
        .node_positions
        .insert("Pkg::B".into(), Point2 { x: 340.0, y: 80.0 });
    overrides.port_overrides.insert(
        ("Pkg::A".into(), "outP".into()),
        PortPlacement {
            side: PortSide::Bottom,
            offset: 0.4,
        },
    );
    overrides.edge_waypoints.insert(
        "Pkg::A.outP->Pkg::B.inP".into(),
        vec![Point2 { x: 120.0, y: 220.0 }, Point2 { x: 260.0, y: 220.0 }],
    );

    let out = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(out.nodes["Pkg::A"].rect.w, 210.0);
    assert_eq!(out.nodes["Pkg::A"].rect.h, 95.0);
    assert_eq!(out.nodes["Pkg::A"].ports[0].side, PortSide::Bottom);
    let edge = &out.edges[0];
    assert_eq!(edge.canonical_key, "Pkg::A.outP->Pkg::B.inP");
    assert!(edge.waypoints.len() >= 4);
    for seg in edge.waypoints.windows(2) {
        assert!(
            (seg[0].x - seg[1].x).abs() < 0.01 || (seg[0].y - seg[1].y).abs() < 0.01,
            "manual segment must stay orthogonal: {:?} -> {:?}",
            seg[0],
            seg[1]
        );
    }
    assert!(
        edge.waypoints
            .windows(2)
            .any(|seg| { (seg[0].y - 220.0).abs() < 0.5 && (seg[1].y - 220.0).abs() < 0.5 }),
        "expected horizontal routed segment at y=220, got {:?}",
        edge.waypoints
    );

    // Parallel edge added later stays cleanly disambiguated
    let mut e1 = e0;
    e1.label = Some("aux".into());
    let keys2 = compute_canonical_edge_keys(&[input.edges[0].clone(), e1]);
    assert_eq!(keys2.len(), 2);
    assert_ne!(keys2[0], keys2[1]);
}

#[test]
fn v2_absolute_anchoring_pins_exact_coords_rejects_v1_and_avoids_overlap_for_new_nodes() {
    assert!(LayoutOverrides::parse_dsl("v1;dir=TB;n:Pkg::A@10,20").is_err());

    let a = InstancePath::root(ElementId::new("Pkg::A"));
    let b = InstancePath::root(ElementId::new("Pkg::B"));
    let c = InstancePath::root(ElementId::new("Pkg::C"));
    let mk_node = |path: InstancePath, label: &str, start: usize| LayoutNodeSpec {
        path,
        parent: None,
        label: label.into(),
        shape: NodeShape::PartBlock,
        width: 140.0,
        height: 70.0,
        header_height: 0.0,
        ports: Vec::new(),
        span: Span::new("m.sysml", start, start + 5),
    };
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            mk_node(a.clone(), "A", 1),
            mk_node(b.clone(), "B", 10),
            mk_node(c.clone(), "C", 20),
        ],
        edges: Vec::new(),
    };

    // Pin A at (0, 0) and B at (24, 24) (right where dagre's default shelf starts),
    // leaving C unpinned as a newly added element.
    let mut ov = LayoutOverrides::default();
    ov.node_positions
        .insert("Pkg::A".into(), Point2 { x: 0.0, y: 0.0 });
    ov.node_positions
        .insert("Pkg::B".into(), Point2 { x: 24.0, y: 24.0 });
    let dsl = ov
        .to_dsl(LayoutDirection::TopToBottom)
        .expect("origin pin (0,0) must produce v2 DSL");
    assert!(dsl.starts_with("v2;"), "expected v2 header: {dsl}");
    assert!(dsl.contains("n:Pkg::A@0,0"), "got {dsl}");

    let parsed = LayoutOverrides::parse_dsl(&dsl).expect("parse v2");
    let out = compute_layout_with_full_overrides(&input, &parsed);
    let ra = out.nodes["Pkg::A"].rect;
    let rb = out.nodes["Pkg::B"].rect;
    let rc = out.nodes["Pkg::C"].rect;
    assert_eq!((ra.x, ra.y), (0.0, 0.0));
    assert_eq!((rb.x, rb.y), (24.0, 24.0));

    let overlaps = |u: Rect2, v: Rect2| {
        u.x < v.x + v.w && u.x + u.w > v.x && u.y < v.y + v.h && u.y + u.h > v.y
    };
    assert!(
        !overlaps(rc, ra) && !overlaps(rc, rb),
        "unpinned node C {rc:?} must not overlap pinned A {ra:?} or B {rb:?}"
    );
}

#[test]
fn sequence_frame_gate_port_and_message_are_positioned() {
    let frame = InstancePath::root(ElementId::new("AHF::MQTTforwarding"));
    let target = frame.push(ElementId::new("AHF::MQTTforwarding::mqttsf"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: frame.clone(),
                parent: None,
                label: "MQTTforwarding".into(),
                shape: NodeShape::GenericElement,
                width: 240.0,
                height: 160.0,
                header_height: 48.0,
                ports: vec![LayoutPortSpec {
                    name: "mq".into(),
                    direction: PortDirection::InOut,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("seq.sysml", 1, 10),
                }],
                span: Span::new("seq.sysml", 0, 50),
            },
            LayoutNodeSpec {
                path: target.clone(),
                parent: Some(frame.clone()),
                label: "mqttsf".into(),
                shape: NodeShape::Lifeline,
                width: 140.0,
                height: 160.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "receive_returnallitems".into(),
                    direction: PortDirection::InOut,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("seq.sysml", 15, 35),
                }],
                span: Span::new("seq.sysml", 12, 40),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "gate_msg".into(),
            source_node: frame.clone(),
            source_port: Some("mq".into()),
            target_node: target.clone(),
            target_port: Some("receive_returnallitems".into()),
            kind: RelationshipKind::Message,
            label: Some("sendallitems1 : Return_AllItems".into()),
            guard: None,
            end_labels: None,
            span: Span::new("seq.sysml", 42, 48),
        }],
    };

    let out = compute_deterministic_layout(&input);
    let fnode = &out.nodes[&frame.canonical_key()];
    assert_eq!(fnode.ports.len(), 1);
    let gate = &fnode.ports[0];
    assert_eq!(gate.name, "mq");
    assert_eq!(gate.side, PortSide::Left);
    assert!((gate.anchor.x - fnode.rect.x).abs() < 1e-3);

    assert_eq!(out.edges.len(), 1);
    let edge = &out.edges[0];
    assert_eq!(edge.id, "gate_msg");
    assert_eq!(edge.waypoints.len(), 2);
    assert!((edge.waypoints[0].x - fnode.rect.x).abs() < 1e-3);
    assert!(edge.waypoints[1].x > edge.waypoints[0].x);
}

#[test]
fn distributes_multiple_non_port_edge_anchors_along_border_without_overlap() {
    let hub = InstancePath::root(ElementId::new("Hub"));
    let t1 = InstancePath::root(ElementId::new("T1"));
    let t2 = InstancePath::root(ElementId::new("T2"));
    let t3 = InstancePath::root(ElementId::new("T3"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: hub.clone(),
                parent: None,
                label: "Hub".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 120.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: t1.clone(),
                parent: None,
                label: "T1".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 50.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 11, 20),
            },
            LayoutNodeSpec {
                path: t2.clone(),
                parent: None,
                label: "T2".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 50.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 21, 30),
            },
            LayoutNodeSpec {
                path: t3.clone(),
                parent: None,
                label: "T3".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 50.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 31, 40),
            },
        ],
        edges: vec![
            LayoutEdgeSpec {
                id: "e1".into(),
                source_node: hub.clone(),
                source_port: None,
                target_node: t1,
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 41, 45),
            },
            LayoutEdgeSpec {
                id: "e2".into(),
                source_node: hub.clone(),
                source_port: None,
                target_node: t2,
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 46, 50),
            },
            LayoutEdgeSpec {
                id: "e3".into(),
                source_node: hub,
                source_port: None,
                target_node: t3,
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 51, 55),
            },
        ],
    };

    let out = compute_deterministic_layout(&input);
    assert_eq!(out.edges.len(), 3);
    let starts: Vec<Point2> = out.edges.iter().map(|e| e.waypoints[0]).collect();
    for i in 0..starts.len() {
        for j in (i + 1)..starts.len() {
            let dist = (starts[i].x - starts[j].x).hypot(starts[i].y - starts[j].y);
            assert!(
                dist > 5.0,
                "expected distributed anchors on Hub border, got {:?}",
                starts
            );
        }
    }
}

#[test]
fn separates_overlapping_orthogonal_lanes_and_detects_horizontal_crossings() {
    let mut edges = vec![
        RoutedEdge {
            id: "a".into(),
            canonical_key: "a".into(),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            waypoints: vec![
                Point2 { x: 0.0, y: 0.0 },
                Point2 { x: 0.0, y: 50.0 },
                Point2 { x: 100.0, y: 50.0 },
                Point2 { x: 100.0, y: 0.0 },
            ],
        },
        RoutedEdge {
            id: "b".into(),
            canonical_key: "b".into(),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            waypoints: vec![
                Point2 { x: 20.0, y: 0.0 },
                Point2 { x: 20.0, y: 50.0 },
                Point2 { x: 120.0, y: 50.0 },
                Point2 { x: 120.0, y: 0.0 },
            ],
        },
    ];
    crate::routing::separate_overlapping_orthogonal_lanes(&mut edges, &[false, false], &[]);
    let y_sep = (edges[0].waypoints[1].y - edges[1].waypoints[1].y).abs();
    assert!(
        y_sep >= 6.5,
        "expected lane separation >= 6.5px, got {y_sep}"
    );

    let cross_edges = vec![
        RoutedEdge {
            id: "h".into(),
            canonical_key: "h".into(),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            waypoints: vec![Point2 { x: 0.0, y: 50.0 }, Point2 { x: 100.0, y: 50.0 }],
        },
        RoutedEdge {
            id: "v".into(),
            canonical_key: "v".into(),
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            waypoints: vec![Point2 { x: 40.0, y: 10.0 }, Point2 { x: 40.0, y: 90.0 }],
        },
    ];
    let xs = horizontal_segment_crossings(
        0,
        cross_edges[0].waypoints[0],
        cross_edges[0].waypoints[1],
        &cross_edges,
        4.5,
    );
    assert_eq!(xs, vec![40.0]);
}

#[test]
fn chooses_minimum_bend_l_turn_anchor_sides_for_diagonally_offset_boxes() {
    let a = InstancePath::root(ElementId::new("A"));
    let b = InstancePath::root(ElementId::new("B"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 11, 20),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "e".into(),
            source_node: a.clone(),
            source_port: None,
            target_node: b.clone(),
            target_port: None,
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 21, 30),
        }],
    };
    let mut overrides = LayoutOverrides::default();
    overrides
        .node_positions
        .insert(a.canonical_key(), Point2 { x: 0.0, y: 0.0 });
    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 220.0, y: 180.0 });
    let out = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(out.edges.len(), 1);
    assert_eq!(
        out.edges[0].waypoints.len(),
        3,
        "expected 1-bend L-turn (3 waypoints) for diagonally offset boxes, got {:?}",
        out.edges[0].waypoints
    );
}

#[test]
fn chooses_zero_bend_straight_anchor_when_boxes_overlap_vertically_or_horizontally() {
    let a = InstancePath::root(ElementId::new("A"));
    let b = InstancePath::root(ElementId::new("B"));
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::PartBlock,
                width: 120.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::PartBlock,
                width: 120.0,
                height: 80.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 11, 20),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "e".into(),
            source_node: a.clone(),
            source_port: None,
            target_node: b.clone(),
            target_port: None,
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 21, 30),
        }],
    };
    let mut overrides = LayoutOverrides::default();
    overrides
        .node_positions
        .insert(a.canonical_key(), Point2 { x: 0.0, y: 0.0 });
    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 240.0, y: 20.0 });
    let out = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(
        out.edges[0].waypoints.len(),
        2,
        "expected 0-bend straight edge for vertically overlapping boxes, got {:?}",
        out.edges[0].waypoints
    );

    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 20.0, y: 200.0 });
    let out_v = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(
        out_v.edges[0].waypoints.len(),
        2,
        "expected 0-bend straight edge for horizontally overlapping boxes, got {:?}",
        out_v.edges[0].waypoints
    );
}

#[test]
fn avoids_obstacle_by_picking_lower_bend_anchor_side() {
    let a = InstancePath::root(ElementId::new("A"));
    let b = InstancePath::root(ElementId::new("B"));
    let wall = InstancePath::root(ElementId::new("Wall"));
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: wall.clone(),
                parent: None,
                label: "Wall".into(),
                shape: NodeShape::PartBlock,
                width: 80.0,
                height: 120.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 11, 20),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::PartBlock,
                width: 100.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 21, 30),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "e".into(),
            source_node: a.clone(),
            source_port: None,
            target_node: b.clone(),
            target_port: None,
            kind: RelationshipKind::Connection,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 31, 40),
        }],
    };
    let mut overrides = LayoutOverrides::default();
    overrides
        .node_positions
        .insert(a.canonical_key(), Point2 { x: 0.0, y: 0.0 });
    overrides
        .node_positions
        .insert(wall.canonical_key(), Point2 { x: 180.0, y: -10.0 });
    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 320.0, y: 120.0 });
    let out = compute_layout_with_full_overrides(&input, &overrides);
    let wall_rect = out.nodes[&wall.canonical_key()].rect;
    let wp = &out.edges[0].waypoints;
    assert_eq!(
        wp.len(),
        3,
        "expected obstacle-free 1-bend L-turn via Bottom/Left around Wall, got {wp:?}"
    );
    for seg in wp.windows(2) {
        assert!(
            !crate::routing::segment_intersects_rect(seg[0], seg[1], wall_rect, 0.5),
            "segment {:?} -> {:?} must not hit Wall {:?}",
            seg[0],
            seg[1],
            wall_rect
        );
    }
}

#[test]
fn action_box_ports_place_on_top_and_bottom_in_top_to_bottom_flow_with_zero_bends() {
    let a = InstancePath::root(ElementId::new("Send"));
    let b = InstancePath::root(ElementId::new("Produce"));
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "sendOnOffCmd".into(),
                shape: NodeShape::ActionBox,
                width: 170.0,
                height: 64.0,
                header_height: 0.0,
                ports: vec![
                    LayoutPortSpec {
                        name: "onOffCmd".into(),
                        direction: PortDirection::Out,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 1, 5),
                    },
                    LayoutPortSpec {
                        name: "unusedIn".into(),
                        direction: PortDirection::In,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 6, 10),
                    },
                ],
                span: Span::new("m.sysml", 0, 12),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "produceDirectedLight".into(),
                shape: NodeShape::ActionBox,
                width: 190.0,
                height: 64.0,
                header_height: 0.0,
                ports: vec![
                    LayoutPortSpec {
                        name: "onOffCmd".into(),
                        direction: PortDirection::In,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 15, 20),
                    },
                    LayoutPortSpec {
                        name: "unusedOut".into(),
                        direction: PortDirection::Out,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 21, 25),
                    },
                ],
                span: Span::new("m.sysml", 14, 28),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "flow1".into(),
            source_node: a.clone(),
            source_port: Some("onOffCmd".into()),
            target_node: b.clone(),
            target_port: Some("onOffCmd".into()),
            kind: RelationshipKind::Flow,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 30, 35),
        }],
    };
    let mut overrides = LayoutOverrides::default();
    overrides
        .node_positions
        .insert(a.canonical_key(), Point2 { x: 20.0, y: 0.0 });
    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 10.0, y: 140.0 });

    let out = compute_layout_with_full_overrides(&input, &overrides);
    let a_ports = &out.nodes[&a.canonical_key()].ports;
    let b_ports = &out.nodes[&b.canonical_key()].ports;
    assert_eq!(
        a_ports.iter().find(|p| p.name == "onOffCmd").unwrap().side,
        PortSide::Bottom
    );
    assert_eq!(
        a_ports.iter().find(|p| p.name == "unusedIn").unwrap().side,
        PortSide::Top
    );
    assert_eq!(
        b_ports.iter().find(|p| p.name == "onOffCmd").unwrap().side,
        PortSide::Top
    );
    assert_eq!(
        b_ports.iter().find(|p| p.name == "unusedOut").unwrap().side,
        PortSide::Bottom
    );
    assert_eq!(
        out.edges[0].waypoints.len(),
        2,
        "expected straight 0-bend vertical flow wire, got {:?}",
        out.edges[0].waypoints
    );

    // Same unconnected action pins in LeftToRight should default to Left/Right.
    let mut lr_input = input;
    lr_input.direction = LayoutDirection::LeftToRight;
    lr_input.edges.clear();
    let lr_out = compute_deterministic_layout(&lr_input);
    let lr_a = &lr_out.nodes[&a.canonical_key()].ports;
    assert_eq!(
        lr_a.iter().find(|p| p.name == "unusedIn").unwrap().side,
        PortSide::Left
    );
    assert_eq!(
        lr_a.iter().find(|p| p.name == "onOffCmd").unwrap().side,
        PortSide::Right
    );
}

#[test]
fn port_side_selection_reuses_min_bend_l_turn_for_diagonally_offset_boxes() {
    let a = InstancePath::root(ElementId::new("A"));
    let b = InstancePath::root(ElementId::new("B"));
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::ActionBox,
                width: 120.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "pOut".into(),
                    direction: PortDirection::Out,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 1, 5),
                }],
                span: Span::new("m.sysml", 0, 10),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::ActionBox,
                width: 120.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![LayoutPortSpec {
                    name: "pIn".into(),
                    direction: PortDirection::In,
                    is_conjugated: false,
                    type_label: None,
                    span: Span::new("m.sysml", 12, 16),
                }],
                span: Span::new("m.sysml", 11, 20),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "f".into(),
            source_node: a.clone(),
            source_port: Some("pOut".into()),
            target_node: b.clone(),
            target_port: Some("pIn".into()),
            kind: RelationshipKind::Flow,
            label: None,
            guard: None,
            end_labels: None,
            span: Span::new("m.sysml", 21, 25),
        }],
    };
    let mut overrides = LayoutOverrides::default();
    overrides
        .node_positions
        .insert(a.canonical_key(), Point2 { x: 0.0, y: 0.0 });
    overrides
        .node_positions
        .insert(b.canonical_key(), Point2 { x: 240.0, y: 180.0 });

    let out = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(
        out.edges[0].waypoints.len(),
        3,
        "expected 1-bend L-turn between diagonally offset port-connected boxes, got {:?}",
        out.edges[0].waypoints
    );

    // Explicit port_overrides must still win over automatic min-bend selection.
    overrides.port_overrides.insert(
        (a.canonical_key(), "pOut".into()),
        PortPlacement {
            side: PortSide::Left,
            offset: 0.5,
        },
    );
    let out_ovr = compute_layout_with_full_overrides(&input, &overrides);
    assert_eq!(
        out_ovr.nodes[&a.canonical_key()].ports[0].side,
        PortSide::Left
    );
}

#[test]
fn cross_package_edge_does_not_stretch_inner_container_width() {
    let pkg_a = InstancePath::root(ElementId::new("PkgA"));
    let a1 = pkg_a.push(ElementId::new("PkgA::A1"));
    let a2 = pkg_a.push(ElementId::new("PkgA::A2"));
    let pkg_b = InstancePath::root(ElementId::new("PkgB"));
    let b1 = pkg_b.push(ElementId::new("PkgB::B1"));
    let b2 = pkg_b.push(ElementId::new("PkgB::B2"));
    let b3 = pkg_b.push(ElementId::new("PkgB::B3"));
    let b4 = pkg_b.push(ElementId::new("PkgB::B4"));

    let mk =
        |path: InstancePath, parent: Option<InstancePath>, label: &str, s: usize| LayoutNodeSpec {
            path,
            parent,
            label: label.into(),
            shape: NodeShape::PartBlock,
            width: 120.0,
            height: 60.0,
            header_height: 0.0,
            ports: vec![],
            span: Span::new("m.sysml", s, s + 1),
        };
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: pkg_a.clone(),
                parent: None,
                label: "PkgA".into(),
                shape: NodeShape::PackageFolder,
                width: 140.0,
                height: 80.0,
                header_height: 34.0,
                ports: vec![],
                span: Span::new("m.sysml", 0, 1),
            },
            mk(a1.clone(), Some(pkg_a.clone()), "A1", 2),
            mk(a2.clone(), Some(pkg_a.clone()), "A2", 4),
            LayoutNodeSpec {
                path: pkg_b.clone(),
                parent: None,
                label: "PkgB".into(),
                shape: NodeShape::PackageFolder,
                width: 140.0,
                height: 80.0,
                header_height: 34.0,
                ports: vec![],
                span: Span::new("m.sysml", 10, 11),
            },
            mk(b1.clone(), Some(pkg_b.clone()), "B1", 12),
            mk(b2.clone(), Some(pkg_b.clone()), "B2", 14),
            mk(b3.clone(), Some(pkg_b.clone()), "B3", 16),
            mk(b4.clone(), Some(pkg_b.clone()), "B4", 18),
        ],
        edges: vec![
            LayoutEdgeSpec {
                id: "ea".into(),
                source_node: a1,
                source_port: None,
                target_node: a2.clone(),
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 20, 21),
            },
            LayoutEdgeSpec {
                id: "eb1".into(),
                source_node: b1,
                source_port: None,
                target_node: b2,
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 22, 23),
            },
            LayoutEdgeSpec {
                id: "eb2".into(),
                source_node: b3,
                source_port: None,
                target_node: b4.clone(),
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 24, 25),
            },
            LayoutEdgeSpec {
                id: "cross".into(),
                source_node: a2,
                source_port: None,
                target_node: b4,
                target_port: None,
                kind: RelationshipKind::Import,
                label: None,
                guard: None,
                end_labels: None,
                span: Span::new("m.sysml", 26, 27),
            },
        ],
    };

    let out = compute_deterministic_layout(&input);
    let ra = out.nodes[&pkg_a.canonical_key()].rect;
    let rb = out.nodes[&pkg_b.canonical_key()].rect;
    assert!(
        ra.w < 300.0,
        "PkgA should stay tightly bounded around stacked A1/A2 despite cross-package edge, got {ra:?}"
    );
    let overlap_x = ra.x < rb.x + rb.w && rb.x < ra.x + ra.w;
    let overlap_y = ra.y < rb.y + rb.h && rb.y < ra.y + ra.h;
    assert!(
        !(overlap_x && overlap_y),
        "PkgA {ra:?} and PkgB {rb:?} must not overlap"
    );
}

#[test]
fn edge_anchor_overrides_round_trip_dsl_and_pin_endpoints() {
    let a = InstancePath::root(ElementId::new("Pkg::A"));
    let b = InstancePath::root(ElementId::new("Pkg::B"));
    let e0 = LayoutEdgeSpec {
        id: "e0".into(),
        source_node: a.clone(),
        source_port: None,
        target_node: b.clone(),
        target_port: None,
        kind: RelationshipKind::Connection,
        label: None,
        guard: None,
        end_labels: None,
        span: Span::new("m.sysml", 30, 40),
    };
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.5,
        nodes: vec![
            LayoutNodeSpec {
                path: a.clone(),
                parent: None,
                label: "A".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 1, 10),
            },
            LayoutNodeSpec {
                path: b.clone(),
                parent: None,
                label: "B".into(),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("m.sysml", 12, 20),
            },
        ],
        edges: vec![e0],
    };

    let mut ov = LayoutOverrides::default();
    ov.edge_anchors.insert(
        "Pkg::A->Pkg::B".into(),
        EdgeAnchorOverride {
            source: Some(PortPlacement {
                side: PortSide::Left,
                offset: 0.25,
            }),
            target: Some(PortPlacement {
                side: PortSide::Right,
                offset: 0.75,
            }),
        },
    );

    let dsl = ov
        .to_dsl(LayoutDirection::TopToBottom)
        .expect("DSL must include edge_anchors");
    let parsed = LayoutOverrides::parse_dsl(&dsl).expect("parse DSL");
    assert_eq!(parsed.edge_anchors, ov.edge_anchors);

    let out = compute_layout_with_full_overrides(&input, &parsed);
    let ra = out.nodes["Pkg::A"].rect;
    let rb = out.nodes["Pkg::B"].rect;
    let edge = &out.edges[0];
    let p0 = edge.waypoints[0];
    let p_last = *edge.waypoints.last().expect("last waypoint");
    assert!(
        (p0.x - ra.x).abs() < 0.5 && (p0.y - (ra.y + ra.h * 0.25)).abs() < 0.5,
        "expected start pinned to Left@0.25 of {ra:?}, got {p0:?}"
    );
    assert!(
        (p_last.x - (rb.x + rb.w)).abs() < 0.5 && (p_last.y - (rb.y + rb.h * 0.75)).abs() < 0.5,
        "expected end pinned to Right@0.75 of {rb:?}, got {p_last:?}"
    );
}

#[test]
fn route_obstacle_selection_caps_work_and_prefers_the_endpoint_corridor() {
    let mut obstacles = Vec::new();
    for i in 0..48 {
        obstacles.push(Rect2 {
            x: 20.0 + i as f32 * 12.0,
            y: 10.0,
            w: 5.0,
            h: 5.0,
        });
    }
    for i in 0..32 {
        obstacles.push(Rect2 {
            x: 20.0 + i as f32 * 12.0,
            y: 1_000.0,
            w: 5.0,
            h: 5.0,
        });
    }

    let selected = crate::routing::select_route_obstacles(
        Point2 { x: 0.0, y: 0.0 },
        Point2 { x: 620.0, y: 0.0 },
        &obstacles,
    );
    let repeated = crate::routing::select_route_obstacles(
        Point2 { x: 0.0, y: 0.0 },
        Point2 { x: 620.0, y: 0.0 },
        &obstacles,
    );

    assert_eq!(selected.len(), 48);
    assert_eq!(selected, repeated);
    assert!(selected.iter().all(|rect| rect.y < 100.0));
}

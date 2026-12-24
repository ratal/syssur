use std::collections::BTreeMap;
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, parse_svg_tree, DiagramScene,
    SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{ElementId, RelationshipKind, ViewKind};

fn parse_scene(file: &str, src: &str, root: &str, kind: ViewKind) -> DiagramScene {
    let mut files = BTreeMap::new();
    files.insert(file.to_string(), src.to_string());
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let scope = ViewScope::AdHocRoot(ElementId::new(root));
    build_scene_for_scope(&graph, &scope, kind, default_direction_for_view(kind), root)
}

#[test]
fn table_11_connection_def_renders_node_and_end_roles_and_multiplicities() {
    let scene = parse_scene(
        "table11_def.sysml",
        r#"
package Table11Def {
    part def Part1;
    part def Part2;
    connection def ConnectionDef1 {
        end [0..1] part end1 : Part1;
        end [1..*] part end2 : Part2;
    }
}
"#,
        "Table11Def",
        ViewKind::General,
    );

    assert!(
        scene
            .layout
            .nodes
            .values()
            .any(|n| n.label == "ConnectionDef1"),
        "connection def should remain a graphical node"
    );
    let (connection_key, _) = scene
        .layout
        .nodes
        .iter()
        .find(|(_, n)| n.label == "ConnectionDef1")
        .expect("ConnectionDef1 node");
    let connection_meta = scene
        .meta
        .get(connection_key)
        .expect("ConnectionDef1 metadata");
    assert_eq!(connection_meta.stereotype, "«connection def»");
    assert!(
        connection_meta
            .attributes
            .iter()
            .any(|attr| attr.contains("end1") && attr.contains("Part1")),
        "connection node missing end1: {:?}",
        connection_meta.attributes
    );
    let edge = scene
        .layout
        .edges
        .iter()
        .find(|e| {
            e.kind == RelationshipKind::Connection && e.label.as_deref() == Some("ConnectionDef1")
        })
        .expect("expected ConnectionDef1 edge");
    let ends = edge.end_labels.as_ref().expect("expected edge end_labels");
    assert_eq!(ends.source_role.as_deref(), Some("end1"));
    assert_eq!(ends.source_multiplicity.as_deref(), Some("0..1"));
    assert_eq!(ends.target_role.as_deref(), Some("end2"));
    assert_eq!(ends.target_multiplicity.as_deref(), Some("1..*"));

    let svg = export_svg(&scene, &SvgOptions::default());
    parse_svg_tree(&svg, None).expect("valid SVG");
    for expected in ["ConnectionDef1", "end1", "0..1", "end2", "1..*"] {
        assert!(svg.contains(expected), "SVG missing '{expected}':\n{svg}");
    }
}

#[test]
fn table_11_connect_usage_and_interface_multiplicities_render_in_svg() {
    let scene = parse_scene(
        "table11_connect.sysml",
        r#"
package ProductSel {
    item def ShoppingCart;
    item def Product;
    connection def ProductSelection {
        item info;
        end [0..1] item cart : ShoppingCart[1];
        end [0..*] item selectedProduct : Product[1];
    }
    part def OnlineCustomer {
        part myCart : ShoppingCart;
        part products : Product;
        connection ps2 : ProductSelection connect [1] myCart to [1] products;
    }
}
"#,
        "ProductSel::OnlineCustomer",
        ViewKind::Interconnection,
    );

    let edge = scene
        .layout
        .edges
        .iter()
        .find(|e| e.label.as_deref().is_some_and(|l| l.starts_with("ps2")))
        .expect("expected ps2 connection edge");
    let ends = edge.end_labels.as_ref().expect("expected ps2 end_labels");
    assert_eq!(ends.source_multiplicity.as_deref(), Some("1"));
    assert_eq!(ends.target_multiplicity.as_deref(), Some("1"));

    let svg = export_svg(&scene, &SvgOptions::default());
    parse_svg_tree(&svg, None).expect("valid SVG");
    assert!(svg.contains(">1<"), "SVG missing multiplicity '1':\n{svg}");
}

#[test]
fn table_11_interface_connect_with_roles_and_multiplicities() {
    let scene = parse_scene(
        "table11_iface.sysml",
        r#"
package WheelHub {
    port def LugNutPort;
    port def ShankPort;
    interface def WheelFastenerInterface {
        end lugNutPort : LugNutPort;
        end shankPort : ShankPort;
    }
    part def Wheel {
        port p1 : LugNutPort;
    }
    part def Hub {
        port p2 : ShankPort;
    }
    part def Assembly {
        part w : Wheel;
        part h : Hub;
        interface wheelFastenerInterface1 : WheelFastenerInterface
            connect [5] lugNutPort ::> w.p1 to [5] shankPort ::> h.p2;
    }
}
"#,
        "WheelHub::Assembly",
        ViewKind::Interconnection,
    );

    let edge = scene
        .layout
        .edges
        .iter()
        .find(|e| {
            e.kind == RelationshipKind::Interface
                && e.label
                    .as_deref()
                    .is_some_and(|l| l.starts_with("wheelFastenerInterface1"))
        })
        .expect("expected interface edge");
    let ends = edge
        .end_labels
        .as_ref()
        .expect("expected interface end_labels");
    assert_eq!(ends.source_role.as_deref(), Some("lugNutPort"));
    assert_eq!(ends.source_multiplicity.as_deref(), Some("5"));
    assert_eq!(ends.target_role.as_deref(), Some("shankPort"));
    assert_eq!(ends.target_multiplicity.as_deref(), Some("5"));

    let svg = export_svg(&scene, &SvgOptions::default());
    parse_svg_tree(&svg, None).expect("valid SVG");
    for expected in ["lugNutPort", "shankPort", ">5<"] {
        assert!(svg.contains(expected), "SVG missing '{expected}':\n{svg}");
    }
}

#[test]
fn table_11_body_end_connection_without_center_label_still_renders_end_labels() {
    let scene = parse_scene(
        "table11_body.sysml",
        r#"
package BodyEnds {
    part a;
    part b;
    connection {
        end [0..1] end1 ::> a;
        end [1..*] end2 ::> b;
    }
}
"#,
        "BodyEnds",
        ViewKind::General,
    );

    let edge = scene
        .layout
        .edges
        .iter()
        .find(|e| e.kind == RelationshipKind::Connection && e.label.is_none())
        .expect("expected anonymous connection edge");
    let ends = edge.end_labels.as_ref().expect("expected body end_labels");
    assert_eq!(ends.source_role.as_deref(), Some("end1"));
    assert_eq!(ends.source_multiplicity.as_deref(), Some("0..1"));
    assert_eq!(ends.target_role.as_deref(), Some("end2"));
    assert_eq!(ends.target_multiplicity.as_deref(), Some("1..*"));

    let svg = export_svg(&scene, &SvgOptions::default());
    parse_svg_tree(&svg, None).expect("valid SVG");
    for expected in ["end1", "0..1", "end2", "1..*"] {
        assert!(svg.contains(expected), "SVG missing '{expected}':\n{svg}");
    }
}

#[test]
fn elaborated_connection_def_with_owned_item_keeps_its_box() {
    let scene = parse_scene(
        "table11_elab.sysml",
        r#"
package ElabConn {
    item def ShoppingCart;
    item def Product;
    item def SelectionInfo;
    connection def ProductSelection {
        item info : SelectionInfo;
        end [0..1] item cart : ShoppingCart[1];
        end [0..*] item selectedProduct : Product[1];
    }
}
"#,
        "ElabConn",
        ViewKind::General,
    );

    assert!(
        scene
            .layout
            .nodes
            .values()
            .any(|n| n.label == "ProductSelection"),
        "connection def with owned member item should keep its box"
    );
}

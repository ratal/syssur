use std::collections::BTreeMap;
use syssur_export::diagram::metaclass_spec::OMG_8_3_METACLASS_SPECS;
use syssur_export::diagram::metaclass_spec::{edge_style_for, EdgeArrowSpec, LineStyle};
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, standard_view_allows_metaclass,
    standard_view_allows_relationship, SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{CanonicalElement, CanonicalModel, ElementId, RelationshipKind, ViewKind};

fn parse_model() -> syssur_model::DefinitionGraph {
    let mut files = BTreeMap::new();
    files.insert(
        "notation.sysml".to_string(),
        r#"
package Notation {
    private import StandardViewDefinitions::*;
    port def Link;
    part def Subsystem {
        doc /* Unicode: Ω — 日本語 */
        attribute mass : Real = 3.0;
        in port input : Link;
        out port output : Link;
        part child[2] : Subsystem;
    }
    part system : Subsystem;
    part peer : Subsystem;
    connection data [2] connect system.output[1] to peer.input[0..1];
    part def EndpointA;
    part def EndpointB;
    connection def ProductLink {
        end [0..1] part source : EndpointA;
        end [1..*] part target : EndpointB;
    }
    state def Operating {
        entry action start;
        state idle;
        state running;
        transition go first idle then running;
    }
    action def Work {
        action produce;
        action consume;
        succession first produce then consume;
    }
    occurrence def Exchange {
        part a { event occurrence sent; }
        part b { event occurrence received; }
        message transfer from a.sent to b.received;
    }
    view general : GeneralView { expose Notation::**; }
    view interconnection : InterconnectionView { expose Notation::system; }
    view actionFlow : ActionFlowView { expose Notation::Work; }
    view stateTransition : StateTransitionView { expose Notation::Operating; }
    view sequence : SequenceView { expose Notation::Exchange; }
    view geometry : GeometryView { expose Notation::**; }
    view grid : GridView { expose Notation::**; }
    view browser : BrowserView { expose Notation::**; }
}
"#
        .to_string(),
    );
    SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph
}

fn scene(
    graph: &syssur_model::DefinitionGraph,
    view: &str,
    kind: ViewKind,
) -> syssur_export::DiagramScene {
    build_scene_for_scope(
        graph,
        &ViewScope::SysmlView(ElementId::new(format!("Notation::{view}"))),
        kind,
        default_direction_for_view(kind),
        view,
    )
}

#[test]
fn native_scene_and_svg_preserve_exact_graphical_structure() {
    let graph = parse_model();
    let diagram = scene(&graph, "general", ViewKind::General);
    assert!(!diagram.notation.nodes.is_empty());
    assert!(diagram.notation.nodes.values().any(|node| {
        node.metaclass.as_deref() == Some("PartDefinition")
            && node.production.as_deref() == Some("part-def")
            && node.labels.iter().any(|label| label.text == "«part def»")
            && node
                .compartments
                .iter()
                .any(|compartment| compartment.production == "documentation-compartment")
    }));

    let edge = diagram
        .notation
        .edges
        .values()
        .find(|edge| edge.kind == RelationshipKind::Connection);
    assert!(edge.is_some(), "connection must be a drawn scene edge");
    let edge = edge.unwrap();
    assert!(edge
        .labels
        .iter()
        .any(|label| label.text == "0..1" || label.text == "1..*"));

    let svg = export_svg(&diagram, &SvgOptions::default());
    assert!(svg.contains("class=\"graphical-node\""));
    assert!(svg.contains("data-metaclass=\"PartDefinition\""));
    assert!(svg.contains("data-production=\"part-def\""));
    assert!(svg.contains("class=\"graphical-edge\""));
    assert!(svg.contains("data-kind=\"Connection\""));
    assert!(svg.contains("data-compartment=\"documentation-compartment\""));
    assert!(svg.contains("日本語") || svg.contains("&#x65E5;&#x672C;&#x8A9E;"));
}

#[test]
fn standard_views_enforce_allowed_and_forbidden_nodes_and_edges() {
    let graph = parse_model();
    for (name, kind) in [
        ("general", ViewKind::General),
        ("interconnection", ViewKind::Interconnection),
        ("actionFlow", ViewKind::ActionFlow),
        ("stateTransition", ViewKind::StateTransition),
        ("sequence", ViewKind::Sequence),
        ("geometry", ViewKind::Geometry),
        ("grid", ViewKind::Grid),
        ("browser", ViewKind::Browser),
    ] {
        let diagram = scene(&graph, name, kind);
        assert!(!diagram.input.nodes.is_empty(), "{name} is an empty scene");
        for node in diagram.notation.nodes.values() {
            if let Some(metaclass) = &node.metaclass {
                assert!(
                    standard_view_allows_metaclass(kind, metaclass),
                    "{name} contains forbidden {metaclass}"
                );
            }
        }
        for edge in diagram.notation.edges.values() {
            assert!(
                standard_view_allows_relationship(kind, edge.kind),
                "{name} contains forbidden {:?}",
                edge.kind
            );
        }
        let svg = export_svg(&diagram, &SvgOptions::default());
        assert!(svg.contains("<svg"), "{name} omitted SVG output");
        syssur_export::parse_svg_tree(&svg, None)
            .unwrap_or_else(|error| panic!("{name} emitted invalid SVG: {error}"));
    }
    assert!(!standard_view_allows_metaclass(
        ViewKind::ActionFlow,
        "RequirementUsage"
    ));
    assert!(!standard_view_allows_relationship(
        ViewKind::Sequence,
        RelationshipKind::Allocate
    ));
}

#[test]
fn semantic_relationship_fallback_does_not_cross_duplicate_name_scopes() {
    let files = BTreeMap::from([(
        "duplicate-scopes.sysml".to_string(),
        r#"package DuplicateScopes {
    private import StandardViewDefinitions::*;
    package P1 {
        part def Base;
        part def Child specializes Base;
        part x;
        part y;
        connection link connect x to y;
    }
    package P2 {
        part def Base;
        part def Child;
        part x;
        part y;
    }
    view p2 : GeneralView { expose P2::**; }
    view mixed : GeneralView {
        expose P1::x;
        expose P2::y;
    }
    view partial : GeneralView {
        expose P1;
        expose P1::x;
    }
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::SysmlView(ElementId::new("DuplicateScopes::p2")),
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "duplicate scopes",
    );

    assert!(
        diagram.input.nodes.iter().any(|node| node.label == "Base"),
        "visible P2::Base must be rendered"
    );
    assert!(
        diagram.input.nodes.iter().any(|node| node.label == "Child"),
        "visible P2::Child must be rendered"
    );
    let visible_base = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "Base")
        .expect("visible Base");
    let visible_child = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "Child")
        .expect("visible Child");
    assert!(
        diagram.input.edges.iter().all(|edge| {
            edge.kind != RelationshipKind::Specialization
                || edge.source_node != visible_child.path
                || edge.target_node != visible_base.path
        }),
        "hidden P1 specialization must not bind visible P2::Child to P2::Base; edges={:#?}",
        diagram
            .input
            .edges
            .iter()
            .filter(|edge| edge.kind == RelationshipKind::Specialization)
            .collect::<Vec<_>>()
    );
    let visible_x = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "x")
        .expect("visible x");
    let visible_y = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "y")
        .expect("visible y");
    assert!(
        diagram.input.edges.iter().all(|edge| {
            edge.kind != RelationshipKind::Connection
                || edge.source_node != visible_x.path
                || edge.target_node != visible_y.path
        }),
        "hidden P1 connection must not bind visible P2::x to P2::y"
    );

    for (view_name, source_label, target_label) in [("mixed", "x", "y"), ("partial", "x", "P1")] {
        let diagram = build_scene_for_scope(
            &graph,
            &ViewScope::SysmlView(ElementId::new(format!("DuplicateScopes::{view_name}"))),
            ViewKind::General,
            default_direction_for_view(ViewKind::General),
            view_name,
        );
        let source = diagram
            .input
            .nodes
            .iter()
            .find(|node| node.label == source_label)
            .expect("visible source");
        let target = diagram
            .input
            .nodes
            .iter()
            .find(|node| node.label == target_label)
            .expect("visible target");
        assert!(
            diagram.input.edges.iter().all(|edge| {
                edge.kind != RelationshipKind::Connection
                    || edge.source_node != source.path
                    || edge.target_node != target.path
            }),
            "hidden or missing endpoint must not be redirected in {view_name}"
        );
    }
}

#[test]
fn unnamed_perform_action_reference_has_an_exact_graphical_endpoint() {
    let files = BTreeMap::from([(
        "perform-reference.sysml".to_string(),
        r#"package PerformReference {
    private import StandardViewDefinitions::*;
    action target;
    action def A {
        action body {
            perform target;
        }
    }
    view all : GeneralView { expose PerformReference::**; }
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::SysmlView(ElementId::new("PerformReference::all")),
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "perform reference",
    );
    let target = diagram
        .input
        .nodes
        .iter()
        .find(|node| {
            node.label == "target"
                && node
                    .path
                    .leaf()
                    .is_some_and(|leaf| leaf.as_str() == "PerformReference::target")
        })
        .expect("referenced action");
    let performed = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "target" && node.path.canonical_key().contains("body/"))
        .expect("unnamed perform usage");
    assert!(
        diagram.input.edges.iter().any(|edge| {
            edge.kind == RelationshipKind::ReferenceSubsetting
                && edge.source_node == performed.path
                && edge.target_node == target.path
        }),
        "perform reference must connect the exact nested usage to the referenced action"
    );
}

#[test]
fn package_owned_action_usage_is_a_top_level_graphical_node() {
    let files = BTreeMap::from([(
        "package-action.sysml".to_string(),
        r#"package PackageAction {
    action screen;
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("PackageAction")),
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "package action",
    );
    assert!(diagram.input.nodes.iter().any(|node| {
        node.label == "screen"
            && node
                .path
                .leaf()
                .is_some_and(|leaf| leaf.as_str() == "PackageAction::screen")
    }));
}

#[test]
fn nested_compartment_only_features_keep_their_qualified_paths() {
    let files = BTreeMap::from([(
        "nested-features.sysml".to_string(),
        r#"package NestedFeatures {
    attribute def Request;
    port def API {
        port http {
            out request : Request;
        }
    }
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("NestedFeatures")),
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "nested features",
    );
    let entries: Vec<_> = diagram
        .notation
        .nodes
        .get("NestedFeatures::API")
        .expect("port definition node")
        .compartments
        .iter()
        .flat_map(|compartment| {
            compartment
                .entries
                .iter()
                .chain(compartment.visible_entries.iter())
        })
        .collect();
    assert!(
        entries.iter().any(|entry| entry.contains("http.request")),
        "nested port feature is absent: {entries:?}"
    );
}

#[test]
fn enumeration_literals_keep_nested_redefined_features() {
    let files = BTreeMap::from([(
        "nested-enumeration.sysml".to_string(),
        r#"package NestedEnumeration {
    private import ScalarValues::*;
    attribute def Classification {
        attribute code : String;
    }
    enum def Kind :> Classification {
        low {
            :>> code = "low";
        }
    }
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("NestedEnumeration")),
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "nested enumeration",
    );
    let entries: Vec<_> = diagram
        .notation
        .nodes
        .get("NestedEnumeration::Kind")
        .expect("enumeration node")
        .compartments
        .iter()
        .flat_map(|compartment| {
            compartment
                .entries
                .iter()
                .chain(compartment.visible_entries.iter())
        })
        .collect();
    assert!(
        entries.iter().any(|entry| entry.contains("low.code")),
        "nested enumeration feature is absent: {entries:?}"
    );
}

#[test]
fn reverse_directed_successions_are_both_rendered() {
    let files = BTreeMap::from([(
        "reverse-successions.sysml".to_string(),
        r#"package ReverseSuccessions {
    action def Work {
        action A;
        action B;
        first A then B;
        first B then A;
    }
    view all : ActionFlowView { expose ReverseSuccessions::Work; }
}"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let diagram = build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ReverseSuccessions::Work")),
        ViewKind::ActionFlow,
        default_direction_for_view(ViewKind::ActionFlow),
        "reverse successions",
    );
    let first = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "A")
        .expect("A");
    let second = diagram
        .input
        .nodes
        .iter()
        .find(|node| node.label == "B")
        .expect("B");
    assert!(diagram.input.edges.iter().any(|edge| {
        edge.kind == RelationshipKind::Succession
            && edge.source_node == first.path
            && edge.target_node == second.path
    }));
    assert!(diagram.input.edges.iter().any(|edge| {
        edge.kind == RelationshipKind::Succession
            && edge.source_node == second.path
            && edge.target_node == first.path
    }));
}

#[test]
fn expose_scope_and_relationship_filter_are_not_bypassed() {
    let graph = parse_model();
    let diagram = scene(&graph, "interconnection", ViewKind::Interconnection);
    let keys: Vec<&str> = diagram
        .notation
        .nodes
        .values()
        .map(|node| node.element_id.as_str())
        .collect();
    assert!(keys.iter().all(|id| !id.contains("Operating")));
    assert!(keys.iter().all(|id| !id.contains("Work")));
    assert!(diagram
        .notation
        .edges
        .values()
        .all(|edge| diagram
            .input
            .edges
            .iter()
            .any(
                |actual| actual.source_node.canonical_key() == edge.source_element_id
                    && actual.target_node.canonical_key() == edge.target_element_id
                    && actual.kind == edge.kind
            )));
}

#[test]
fn semantic_scene_fallback_keeps_nested_features_and_standard_view_scope() {
    let files = BTreeMap::from([(
        "nested-scene.sysml".to_string(),
        r#"
package SceneGaps {
    private import StandardViewDefinitions::*;
    port def FuelPort;
    part def Hub;
    part def Vehicle {
        part hub : Hub;
        port fuelPort : FuelPort;
    }
    part vehicle : Vehicle {
        part nested : Hub;
        port configuredFuelPort : FuelPort {
            in item fuelCommand;
        }
    }
    action def Build {
        action prepare {
            action inspect;
        }
    }
    state def Operating {
        state active {
            state ready;
        }
    }
    use case def EnterVehicle {
        actor driver;
    }
    use case enterVehicle : EnterVehicle;
    view parts : GeneralView { expose SceneGaps::vehicle::**; }
    view actions : ActionFlowView { expose SceneGaps::Build::**; }
    view states : StateTransitionView { expose SceneGaps::Operating::**; }
    view cases : GeneralView {
        expose SceneGaps::EnterVehicle;
        expose SceneGaps::enterVehicle;
    }
}
"#
        .to_string(),
    )]);
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;

    let view = |name: &str, kind: ViewKind| {
        build_scene_for_scope(
            &graph,
            &ViewScope::SysmlView(ElementId::new(format!("SceneGaps::{name}"))),
            kind,
            default_direction_for_view(kind),
            name,
        )
    };
    let has_semantic_id = |diagram: &syssur_export::DiagramScene, id: &str| {
        diagram
            .notation
            .nodes
            .values()
            .any(|node| node.element_id == id)
    };

    let parts = view("parts", ViewKind::General);
    assert!(
        has_semantic_id(&parts, "SceneGaps::vehicle::nested"),
        "parts nodes: {:?}",
        parts
            .notation
            .nodes
            .values()
            .map(|node| (&node.element_id, &node.metaclass))
            .collect::<Vec<_>>()
    );
    assert!(has_semantic_id(
        &parts,
        "SceneGaps::vehicle::configuredFuelPort::fuelCommand"
    ));
    assert!(!parts.input.nodes.iter().any(|node| {
        node.path
            .leaf()
            .is_some_and(|id| id.as_str().contains("Build") || id.as_str().contains("Operating"))
    }));

    let actions = view("actions", ViewKind::ActionFlow);
    assert!(has_semantic_id(
        &actions,
        "SceneGaps::Build::prepare::inspect"
    ));
    assert!(actions.input.nodes.iter().all(|node| {
        parts_forbidden_in_action_flow(&node.shape)
            && actions
                .notation
                .nodes
                .get(&node.path.canonical_key())
                .is_some_and(|notation| {
                    notation.metaclass.as_deref().is_none_or(|metaclass| {
                        standard_view_allows_metaclass(ViewKind::ActionFlow, metaclass)
                    })
                })
    }));

    let states = view("states", ViewKind::StateTransition);
    assert!(has_semantic_id(
        &states,
        "SceneGaps::Operating::active::ready"
    ));
    assert!(states
        .notation
        .nodes
        .values()
        .all(|node| node.metaclass.as_deref().is_none_or(|metaclass| {
            standard_view_allows_metaclass(ViewKind::StateTransition, metaclass)
        })));

    let cases = view("cases", ViewKind::General);
    assert!(cases.input.edges.iter().any(|edge| {
        edge.kind == RelationshipKind::Membership
            && edge
                .source_node
                .leaf()
                .is_some_and(|id| id.as_str() == "SceneGaps::EnterVehicle")
            && edge
                .target_node
                .leaf()
                .is_some_and(|id| id.as_str() == "SceneGaps::EnterVehicle::driver")
    }));
}

fn parts_forbidden_in_action_flow(shape: &syssur_layout::NodeShape) -> bool {
    !matches!(
        shape,
        syssur_layout::NodeShape::PartBlock | syssur_layout::NodeShape::PackageFolder
    )
}

#[test]
fn graphical_metaclasses_support_crud_and_transactional_undo_redo() {
    use syssur_cmd::{CommandHistory, HistoryEntry};

    for spec in OMG_8_3_METACLASS_SPECS {
        let mut model = CanonicalModel::default();
        model.register_metaclass(Default::default(), spec.metaclass);
        let before = serde_json::to_string(&model).unwrap();
        let element = CanonicalElement::new(format!("x-{}", spec.metaclass), spec.metaclass);
        model.create(element).unwrap();
        let after_create = serde_json::to_string(&model).unwrap();

        let mut history = CommandHistory::default();
        history.record(HistoryEntry::single(
            "create graphical element",
            "model.json",
            before.clone(),
            after_create.clone(),
        ));
        let id = format!("x-{}", spec.metaclass);
        model
            .update(&id, |element| element.name = Some("Ω graphical".into()))
            .unwrap();
        let after_update = serde_json::to_string(&model).unwrap();
        history.record(HistoryEntry::single(
            "update graphical element",
            "model.json",
            after_create.clone(),
            after_update.clone(),
        ));
        assert_eq!(
            model.read(&id).unwrap().name.as_deref(),
            Some("Ω graphical")
        );
        let removed = model.delete(&id).unwrap();
        assert_eq!(removed.metaclass, spec.metaclass);
        let after_delete = serde_json::to_string(&model).unwrap();
        history.record(HistoryEntry::single(
            "delete graphical element",
            "model.json",
            after_update,
            after_delete,
        ));

        let undo = history.undo().unwrap();
        model = serde_json::from_str(&undo.before).unwrap();
        assert!(model.read(&id).is_some());
        let redo = history.redo().unwrap();
        model = serde_json::from_str(&redo.after).unwrap();
        assert!(model.read(&id).is_none());
    }
}

#[test]
fn every_normative_compartment_has_native_and_svg_structure() {
    use syssur_export::NodeMeta;
    use syssur_export::{DiagramScene, LayoutDirection};
    use syssur_layout::{
        LayoutInput, LayoutNodeSpec, LayoutOutput, NodeShape, PositionedNode, Rect2,
    };
    use syssur_model::{FeatureOrigin, InstancePath, Span};

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/omg-conformance/graphical_oracles.json");
    let oracle: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let compartments: Vec<&str> = oracle["productions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|production| production["is_compartment"] == true)
        .map(|production| production["name"].as_str().unwrap())
        .collect();
    assert_eq!(compartments.len(), 130);

    for production in compartments {
        let id = ElementId::new(format!("C::{production}"));
        let instance = InstancePath::root(id.clone());
        let key = instance.canonical_key();
        let span = Span {
            file: "compartment.sysml".into(),
            start: 0,
            end: 1,
        };
        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 1.0,
            nodes: vec![LayoutNodeSpec {
                path: instance.clone(),
                parent: None,
                label: "Compartment".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 100.0,
                header_height: 30.0,
                ports: Vec::new(),
                span: span.clone(),
            }],
            edges: Vec::new(),
        };
        let mut nodes = BTreeMap::new();
        nodes.insert(
            key.clone(),
            PositionedNode {
                path: instance,
                parent: None,
                label: "Compartment".into(),
                shape: NodeShape::PartBlock,
                rect: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 160.0,
                    h: 100.0,
                },
                ports: Vec::new(),
            },
        );
        let mut meta = BTreeMap::new();
        meta.insert(
            key.clone(),
            NodeMeta {
                is_def: true,
                type_name: None,
                type_def: Some(id),
                specializes: None,
                multiplicity: None,
                source_file: span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: vec![format!("## {production}"), "Ω entry".into()],
                short_id: None,
                doc: Some("Unicode compartment".into()),
                stereotype: "«part def»".into(),
                badges: Vec::new(),
                icon_uri: None,
            },
        );
        let diagram = DiagramScene {
            title: production.into(),
            view_kind: ViewKind::General,
            direction: LayoutDirection::LeftToRight,
            input,
            layout: LayoutOutput {
                nodes,
                edges: Vec::new(),
                bounds: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 160.0,
                    h: 100.0,
                },
            },
            meta,
            notation: Default::default(),
        };
        let svg = export_svg(&diagram, &SvgOptions::default());
        assert!(
            svg.contains(&format!("data-compartment=\"{production}\"")),
            "SVG omitted compartment {production}"
        );
        assert!(
            svg.contains("Ω entry"),
            "SVG omitted Unicode compartment text"
        );
        syssur_export::parse_svg_tree(&svg, None).unwrap();
    }
}

#[test]
fn mapped_metaclasses_reference_exact_kgbnf_productions() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/omg-conformance/graphical_oracles.json");
    let oracle: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let productions: std::collections::BTreeSet<&str> = oracle["productions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|production| production["name"].as_str())
        .collect();
    for spec in OMG_8_3_METACLASS_SPECS {
        if let Some(production) = syssur_export::production_for_metaclass(spec.metaclass) {
            assert!(
                productions.contains(production),
                "{} maps to non-KGBNF production {}",
                spec.metaclass,
                production
            );
        }
    }
}

#[test]
fn compartment_overflow_is_bounded_to_the_shape_and_keeps_quoted_unicode_text() {
    use syssur_export::NodeMeta;
    use syssur_export::{DiagramScene, LayoutDirection};
    use syssur_layout::{LayoutInput, LayoutOutput, NodeShape, PositionedNode, Rect2};
    use syssur_model::{FeatureOrigin, InstancePath};

    let path = InstancePath::root(ElementId::new("Overflow"));
    let key = path.canonical_key();
    let mut attributes = vec!["## attributes-compartment".into()];
    attributes.extend((0..80).map(|index| format!("quoted-'Ω'-{index:02}")));
    let diagram = DiagramScene {
        title: "Overflow".into(),
        view_kind: ViewKind::General,
        direction: LayoutDirection::LeftToRight,
        input: LayoutInput::default(),
        layout: LayoutOutput {
            nodes: BTreeMap::from([(
                key.clone(),
                PositionedNode {
                    path,
                    parent: None,
                    label: "Overflow".into(),
                    shape: NodeShape::PartBlock,
                    rect: Rect2 {
                        x: 0.0,
                        y: 0.0,
                        w: 300.0,
                        h: 80.0,
                    },
                    ports: Vec::new(),
                },
            )]),
            edges: Vec::new(),
            bounds: Rect2 {
                x: 0.0,
                y: 0.0,
                w: 300.0,
                h: 80.0,
            },
        },
        meta: BTreeMap::from([(
            key,
            NodeMeta {
                is_def: false,
                type_name: None,
                type_def: Some(ElementId::new("Overflow")),
                specializes: None,
                multiplicity: None,
                source_file: "overflow.sysml".into(),
                origin: FeatureOrigin::Owned,
                attributes,
                short_id: None,
                doc: None,
                stereotype: "«part»".into(),
                badges: Vec::new(),
                icon_uri: None,
            },
        )]),
        notation: Default::default(),
    };
    let svg = export_svg(&diagram, &SvgOptions::default());
    assert!(svg.contains("quoted-") && svg.contains("Ω"));
    assert!(!svg.contains("-79"));
    assert!(
        svg.matches("data-compartment=\"attributes-compartment\"")
            .count()
            < 80
    );
    syssur_export::parse_svg_tree(&svg, None).unwrap();
}

#[test]
fn every_relationship_line_and_arrow_variant_has_svg_structure() {
    use syssur_export::{DiagramScene, LayoutDirection};
    use syssur_layout::{
        LayoutInput, LayoutOutput, NodeShape, Point2, PositionedNode, Rect2, RoutedEdge,
    };
    use syssur_model::InstancePath;

    let kinds = [
        RelationshipKind::Composition,
        RelationshipKind::Specialization,
        RelationshipKind::FeatureTyping,
        RelationshipKind::Subsetting,
        RelationshipKind::Redefinition,
        RelationshipKind::Connection,
        RelationshipKind::Interface,
        RelationshipKind::Flow,
        RelationshipKind::SuccessionFlow,
        RelationshipKind::Succession,
        RelationshipKind::Transition,
        RelationshipKind::ReferenceSubsetting,
        RelationshipKind::Satisfy,
        RelationshipKind::Verify,
        RelationshipKind::Allocate,
        RelationshipKind::Dependency,
        RelationshipKind::Binding,
        RelationshipKind::Message,
        RelationshipKind::Annotation,
        RelationshipKind::Import,
        RelationshipKind::Membership,
        RelationshipKind::ReferenceMembership,
        RelationshipKind::Include,
        RelationshipKind::Frame,
        RelationshipKind::Causation,
        RelationshipKind::Derivation,
        RelationshipKind::Refinement,
        RelationshipKind::Expose,
    ];
    for kind in kinds {
        let a = InstancePath::root(ElementId::new("A"));
        let b = InstancePath::root(ElementId::new("B"));
        let mut nodes = BTreeMap::new();
        for (path, x) in [(a, 0.0), (b, 180.0)] {
            nodes.insert(
                path.canonical_key(),
                PositionedNode {
                    path,
                    parent: None,
                    label: "node".into(),
                    shape: NodeShape::GenericElement,
                    rect: Rect2 {
                        x,
                        y: 0.0,
                        w: 60.0,
                        h: 40.0,
                    },
                    ports: Vec::new(),
                },
            );
        }
        let diagram = DiagramScene {
            title: format!("{kind:?}"),
            view_kind: ViewKind::General,
            direction: LayoutDirection::LeftToRight,
            input: LayoutInput::default(),
            layout: LayoutOutput {
                nodes,
                edges: vec![RoutedEdge {
                    id: format!("{kind:?}"),
                    canonical_key: format!("A-{kind:?}-B"),
                    kind,
                    label: Some("«label»".into()),
                    guard: Some("guard".into()),
                    end_labels: None,
                    waypoints: vec![Point2 { x: 60.0, y: 20.0 }, Point2 { x: 180.0, y: 20.0 }],
                }],
                bounds: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 240.0,
                    h: 40.0,
                },
            },
            meta: BTreeMap::new(),
            notation: Default::default(),
        };
        let spec = edge_style_for(kind);
        let svg = export_svg(&diagram, &SvgOptions::default());
        if spec.line == LineStyle::Dashed {
            assert!(svg.contains("stroke-dasharray=\"6 4\""), "{kind:?}");
        } else {
            assert!(!svg.contains("stroke-dasharray=\"6 4\""), "{kind:?}");
        }
        match spec.arrow {
            EdgeArrowSpec::None => {
                assert!(!svg.contains("<polygon "), "{kind:?}");
                assert_eq!(svg.matches("<polyline points=").count(), 1, "{kind:?}");
            }
            EdgeArrowSpec::OpenV => {
                assert!(svg.matches("<polyline points=").count() >= 2, "{kind:?}")
            }
            EdgeArrowSpec::CirclePlusStart => assert!(
                svg.contains("<circle ") && svg.contains("stroke-width=\"1.4\""),
                "{kind:?}"
            ),
            _ => assert!(svg.contains("<polygon "), "{kind:?}"),
        }
    }
}

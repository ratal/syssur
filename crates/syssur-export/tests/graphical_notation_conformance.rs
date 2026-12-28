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
fn five_standard_views_enforce_allowed_and_forbidden_nodes_and_edges() {
    let graph = parse_model();
    for (name, kind) in [
        ("general", ViewKind::General),
        ("interconnection", ViewKind::Interconnection),
        ("actionFlow", ViewKind::ActionFlow),
        ("stateTransition", ViewKind::StateTransition),
        ("sequence", ViewKind::Sequence),
    ] {
        let diagram = scene(&graph, name, kind);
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

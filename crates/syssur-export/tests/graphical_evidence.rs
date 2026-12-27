use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use syssur_export::diagram::metaclass_spec::edge_style_for;
use syssur_export::diagram::{build_graphical_scene, GraphicalLabelRole};
use syssur_export::{export_svg, DiagramScene, NodeMeta, SvgOptions};
use syssur_layout::{
    LayoutDirection, LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutOutput, NodeShape, Point2,
    PositionedNode, Rect2, RoutedEdge,
};
use syssur_model::{
    DefinitionGraph, EdgeEndLabels, ElementId, FeatureOrigin, InstancePath, RelationshipKind,
    SemanticElement, Span, ViewKind,
};

#[derive(Debug, Deserialize)]
struct EvidenceRegistry {
    cases: Vec<EvidenceCase>,
}

#[derive(Debug, Deserialize)]
struct EvidenceCase {
    id: String,
    kind: String,
    requirement_ids: Vec<String>,
    oracle: serde_json::Value,
    expected: serde_json::Value,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(relative: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(repo_root().join(relative)).expect("read JSON"))
        .expect("parse JSON")
}

fn registry() -> EvidenceRegistry {
    serde_json::from_value(read_json(
        "tools/omg-conformance/graphical_notation_evidence.json",
    ))
    .expect("parse graphical evidence registry")
}

fn span() -> Span {
    Span {
        file: "evidence.sysml".into(),
        start: 0,
        end: 1,
    }
}

fn shape_from_name(name: &str) -> NodeShape {
    match name {
        "GenericElement" => NodeShape::GenericElement,
        "PartBlock" => NodeShape::PartBlock,
        "ActionBox" => NodeShape::ActionBox,
        "StateBox" => NodeShape::StateBox,
        "RequirementCard" => NodeShape::RequirementCard,
        "ConstraintCard" => NodeShape::ConstraintCard,
        "CaseOval" => NodeShape::CaseOval,
        "TerminateCross" => NodeShape::TerminateCross,
        "DecideDiamond" => NodeShape::DecideDiamond,
        "MergeDiamond" => NodeShape::MergeDiamond,
        "ForkJoinBar" => NodeShape::ForkJoinBar,
        "PackageFolder" => NodeShape::PackageFolder,
        "CommentNote" => NodeShape::CommentNote,
        other => panic!("unsupported evidence shape {other}"),
    }
}

fn node_scene(case: &EvidenceCase) -> (DiagramScene, String) {
    let expected = &case.expected;
    let metaclass = expected["metaclass"].as_str().expect("metaclass");
    let stereotype = expected["stereotype"].as_str().expect("stereotype");
    let shape = shape_from_name(expected["shape"].as_str().expect("shape"));
    let id = ElementId::new(format!("Evidence::{}", case.id));
    let path = InstancePath::root(id.clone());
    let key = path.canonical_key();
    let mut graph = DefinitionGraph::default();
    graph.semantic.elements.insert(
        id.clone(),
        SemanticElement {
            id: id.clone(),
            metaclass: metaclass.into(),
            name: Some("EvidenceNode".into()),
            short_name: Some("EvidenceNode".into()),
            owner: None,
            is_def: metaclass.ends_with("Definition"),
            doc: None,
            type_refs: vec![],
            specializes: vec![],
            subsets: vec![],
            redefines: vec![],
            references: vec![],
            span: span(),
        },
    );
    let input = LayoutInput {
        direction: LayoutDirection::TopToBottom,
        target_aspect_ratio: 1.0,
        nodes: vec![LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: "EvidenceNode".into(),
            shape,
            width: 240.0,
            height: 140.0,
            header_height: 42.0,
            ports: vec![],
            span: span(),
        }],
        edges: vec![],
    };
    let attributes = if metaclass == "TextualRepresentation" {
        vec!["language=\"SysML\"".into()]
    } else if metaclass == "MetadataUsage" {
        vec!["value = Ω".into()]
    } else {
        vec![]
    };
    let meta = BTreeMap::from([(
        key.clone(),
        NodeMeta {
            is_def: metaclass.ends_with("Definition"),
            type_name: Some("EvidenceType".into()),
            type_def: Some(ElementId::new("EvidenceType")),
            specializes: None,
            multiplicity: Some(2),
            source_file: "evidence.sysml".into(),
            origin: FeatureOrigin::Owned,
            attributes,
            short_id: Some("E-1".into()),
            doc: Some("independent Ω documentation".into()),
            stereotype: stereotype.into(),
            badges: vec![],
            icon_uri: None,
        },
    )]);
    let layout = LayoutOutput {
        nodes: BTreeMap::from([(
            key.clone(),
            PositionedNode {
                path,
                parent: None,
                label: "EvidenceNode".into(),
                shape,
                rect: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 240.0,
                    h: 140.0,
                },
                ports: vec![],
            },
        )]),
        edges: vec![],
        bounds: Rect2 {
            x: 0.0,
            y: 0.0,
            w: 240.0,
            h: 140.0,
        },
    };
    let notation = build_graphical_scene(&graph, &input, &meta);
    (
        DiagramScene {
            title: case.id.clone(),
            view_kind: ViewKind::General,
            direction: LayoutDirection::TopToBottom,
            input,
            layout,
            meta,
            notation,
        },
        key,
    )
}

fn xml_escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn assert_registered_label_evidence(case: &EvidenceCase, native_labels: &[&str], svg: &str) {
    for label in case.expected["labels"].as_array().expect("expected labels") {
        let text = label["text"].as_str().expect("expected label text");
        assert!(
            native_labels.contains(&text),
            "{} must contain exact native label {text:?}",
            case.id
        );
        assert!(
            svg.contains(&format!(">{}</text>", xml_escape_text(text))),
            "{} must contain exact SVG label {text:?}",
            case.id
        );
    }
}

fn node_group<'a>(svg: &'a str, production: &str) -> &'a str {
    let marker = format!("data-production=\"{production}\"");
    let start = svg
        .find(&marker)
        .unwrap_or_else(|| panic!("SVG omitted production {production}"));
    let end = svg[start..]
        .find("    </g>")
        .expect("graphical node group must close")
        + start
        + "    </g>".len();
    &svg[start..end]
}

#[test]
fn registry_addresses_only_unique_graphical_requirements() {
    let inventory = read_json("tools/omg-conformance/part2a_requirements.json");
    let requirements: BTreeMap<&str, &serde_json::Value> = inventory["requirements"]
        .as_array()
        .expect("requirements")
        .iter()
        .map(|item| (item["id"].as_str().expect("id"), item))
        .collect();
    let mut seen = BTreeSet::new();
    for case in registry().cases {
        assert!(!case.requirement_ids.is_empty(), "{} is empty", case.id);
        for id in case.requirement_ids {
            assert!(requirements.contains_key(id.as_str()), "unknown ID {id}");
            assert_eq!(
                requirements[id.as_str()]["dimension"],
                "graphical-syntax",
                "{id}"
            );
            assert!(
                seen.insert(id.clone()),
                "requirement {id} is independently addressed twice"
            );
        }
    }
}

#[test]
fn requirement_keyed_node_evidence_matches_pinned_oracle() {
    let oracles = read_json("tools/omg-conformance/graphical_oracles.json");
    let glyphs = &oracles["glyphs"];
    for case in registry().cases.iter().filter(|case| case.kind == "node") {
        let glyph = case.oracle["glyph"].as_str().expect("glyph");
        assert_eq!(
            case.oracle["glyph_sha256"], glyphs[glyph]["sha256"],
            "{} must pin the independent glyph",
            case.id
        );
        let (scene, key) = node_scene(case);
        let node = &scene.notation.nodes[&key];
        assert_eq!(
            node.production.as_deref(),
            case.oracle["production"].as_str(),
            "{} production",
            case.id
        );
        assert_eq!(
            node.metaclass.as_deref(),
            case.expected["metaclass"].as_str(),
            "{} metaclass",
            case.id
        );
        assert_eq!(
            node.shape,
            case.expected["shape"].as_str().expect("shape"),
            "{} shape",
            case.id
        );
        assert_eq!(
            scene.layout.nodes[&key].rect,
            Rect2 {
                x: 0.0,
                y: 0.0,
                w: case.expected["bounds"]["width"].as_f64().expect("width") as f32,
                h: case.expected["bounds"]["height"].as_f64().expect("height") as f32,
            },
            "{} geometry",
            case.id
        );
        assert!(
            node.labels.iter().any(|label| {
                label.text == case.expected["stereotype"].as_str().expect("stereotype")
            }),
            "{} stereotype in native notation",
            case.id
        );
        assert!(
            node.labels.iter().any(|label| label.text == "2"),
            "{} cardinality in native notation",
            case.id
        );

        let svg = export_svg(&scene, &SvgOptions::default());
        let native_labels: Vec<&str> = node
            .labels
            .iter()
            .map(|label| label.text.as_str())
            .collect();
        assert_registered_label_evidence(case, &native_labels, &svg);
        let group = node_group(
            &svg,
            case.oracle["production"].as_str().expect("production"),
        );
        let outline = case.expected["outline"].as_str().expect("outline");
        match outline {
            "lines" => assert_eq!(group.matches("<line ").count(), 2, "{}", case.id),
            "path" => assert!(group.contains("<path "), "{}", case.id),
            other => assert!(
                group.contains(&format!("<{other} ")),
                "{} omitted {other}",
                case.id
            ),
        }
        if let Some(stroke_width) = case.expected["stroke_width"].as_str() {
            assert!(
                group.contains(&format!("stroke-width=\"{stroke_width}\"")),
                "{} stroke style",
                case.id
            );
        }
        if outline == "rect" {
            let rx = case.expected["corner_radius"].as_f64().expect("rx");
            assert!(
                group.contains(&format!("rx=\"{rx:.1}\""))
                    || (rx.fract() == 0.0 && group.contains(&format!("rx=\"{}\"", rx as i32))),
                "{} corner radius",
                case.id
            );
        }
        if !matches!(
            case.expected["shape"].as_str(),
            Some("TerminateCross" | "DecideDiamond" | "MergeDiamond" | "ForkJoinBar")
        ) {
            assert!(
                group.contains(&xml_escape_text(
                    case.expected["stereotype"].as_str().expect("stereotype")
                )),
                "{} stereotype in SVG",
                case.id
            );
        }
        if node.production.as_deref() == Some("textual-representation-node") {
            assert!(group.contains("language=&quot;SysML&quot;"), "{}", case.id);
        }
        syssur_export::parse_svg_tree(&svg, None).expect("valid SVG");
    }
}

fn relationship_from_name(name: &str) -> RelationshipKind {
    match name {
        "Annotation" => RelationshipKind::Annotation,
        "Binding" => RelationshipKind::Binding,
        "Composition" => RelationshipKind::Composition,
        "Connection" => RelationshipKind::Connection,
        "Dependency" => RelationshipKind::Dependency,
        "FeatureTyping" => RelationshipKind::FeatureTyping,
        "Flow" => RelationshipKind::Flow,
        "Frame" => RelationshipKind::Frame,
        "Import" => RelationshipKind::Import,
        "Include" => RelationshipKind::Include,
        "Interface" => RelationshipKind::Interface,
        "Membership" => RelationshipKind::Membership,
        "Message" => RelationshipKind::Message,
        "ReferenceMembership" => RelationshipKind::ReferenceMembership,
        "ReferenceSubsetting" => RelationshipKind::ReferenceSubsetting,
        "Redefinition" => RelationshipKind::Redefinition,
        "Satisfy" => RelationshipKind::Satisfy,
        "Specialization" => RelationshipKind::Specialization,
        "Subsetting" => RelationshipKind::Subsetting,
        "Succession" => RelationshipKind::Succession,
        "SuccessionFlow" => RelationshipKind::SuccessionFlow,
        "Transition" => RelationshipKind::Transition,
        "Verify" => RelationshipKind::Verify,
        "Allocate" => RelationshipKind::Allocate,
        "Expose" => RelationshipKind::Expose,
        other => panic!("unsupported evidence relationship {other}"),
    }
}

fn edge_scene(kind: RelationshipKind, label: Option<String>, ends: EdgeEndLabels) -> DiagramScene {
    let source = InstancePath::root(ElementId::new("Evidence::source"));
    let target = InstancePath::root(ElementId::new("Evidence::target"));
    let source_key = source.canonical_key();
    let target_key = target.canonical_key();
    let guard = label
        .as_ref()
        .map_or_else(|| Some("guard Ω".into()), |_| None);
    let input = LayoutInput {
        direction: LayoutDirection::LeftToRight,
        target_aspect_ratio: 2.0,
        nodes: vec![
            LayoutNodeSpec {
                path: source.clone(),
                parent: None,
                label: "source".into(),
                shape: NodeShape::GenericElement,
                width: 80.0,
                height: 48.0,
                header_height: 24.0,
                ports: vec![],
                span: span(),
            },
            LayoutNodeSpec {
                path: target.clone(),
                parent: None,
                label: "target".into(),
                shape: NodeShape::GenericElement,
                width: 80.0,
                height: 48.0,
                header_height: 24.0,
                ports: vec![],
                span: span(),
            },
        ],
        edges: vec![LayoutEdgeSpec {
            id: "evidence-edge".into(),
            source_node: source.clone(),
            source_port: None,
            target_node: target.clone(),
            target_port: None,
            kind,
            label: label.clone(),
            guard: guard.clone(),
            end_labels: Some(ends.clone()),
            span: span(),
        }],
    };
    let mut layout_nodes = BTreeMap::new();
    for (path, label, x) in [(source, "source", 0.0), (target, "target", 180.0)] {
        layout_nodes.insert(
            path.canonical_key(),
            PositionedNode {
                path,
                parent: None,
                label: label.into(),
                shape: NodeShape::GenericElement,
                rect: Rect2 {
                    x,
                    y: 0.0,
                    w: 80.0,
                    h: 48.0,
                },
                ports: vec![],
            },
        );
    }
    let notation = build_graphical_scene(&DefinitionGraph::default(), &input, &BTreeMap::new());
    DiagramScene {
        title: "edge evidence".into(),
        view_kind: ViewKind::General,
        direction: LayoutDirection::LeftToRight,
        input,
        layout: LayoutOutput {
            nodes: layout_nodes,
            edges: vec![RoutedEdge {
                id: "evidence-edge".into(),
                canonical_key: format!("{source_key}->{target_key}/{kind:?}"),
                kind,
                label,
                guard,
                end_labels: Some(ends),
                waypoints: vec![Point2 { x: 80.0, y: 24.0 }, Point2 { x: 180.0, y: 24.0 }],
            }],
            bounds: Rect2 {
                x: 0.0,
                y: 0.0,
                w: 260.0,
                h: 48.0,
            },
        },
        meta: BTreeMap::new(),
        notation,
    }
}

#[test]
fn requirement_keyed_edge_evidence_matches_pinned_oracle() {
    let oracles = read_json("tools/omg-conformance/graphical_oracles.json");
    let glyphs = &oracles["glyphs"];
    for case in registry().cases.iter().filter(|case| case.kind == "edge") {
        let glyph = case.oracle["glyph"].as_str().expect("glyph");
        assert_eq!(case.oracle["glyph_sha256"], glyphs[glyph]["sha256"]);
        let kind = relationship_from_name(
            case.expected["relationship"]
                .as_str()
                .expect("relationship"),
        );
        let expected_label = case.expected["label"].as_str();
        let visual = edge_style_for(kind);
        assert_eq!(
            visual.default_label, expected_label,
            "{} renderer default label",
            case.id
        );
        let ends = EdgeEndLabels {
            source_role: Some("sourceRole".into()),
            source_multiplicity: Some("0..1".into()),
            target_role: Some("targetRole".into()),
            target_multiplicity: Some("1..*".into()),
        };
        let scene = edge_scene(kind, expected_label.map(str::to_string), ends);
        let notation_edge = scene.notation.edges.values().next().expect("notation edge");
        let expected_line = case.expected["line"].as_str().expect("line");
        assert_eq!(
            format!("{:?}", notation_edge.line).to_ascii_lowercase(),
            expected_line,
            "{} line",
            case.id
        );
        assert_eq!(
            notation_edge.arrow,
            case.expected["arrow"].as_str().expect("arrow"),
            "{} arrow",
            case.id
        );
        for text in ["0..1", "1..*", "sourceRole", "targetRole"] {
            assert!(
                notation_edge.labels.iter().any(|label| label.text == text),
                "{} missing native {text}",
                case.id
            );
        }
        if let Some(text) = expected_label {
            assert!(
                notation_edge
                    .labels
                    .iter()
                    .any(|label| label.role == GraphicalLabelRole::Name && label.text == text),
                "{} missing exact native edge label {text:?}",
                case.id
            );
        } else {
            assert!(
                notation_edge
                    .labels
                    .iter()
                    .all(|label| label.role != GraphicalLabelRole::Name),
                "{} unexpectedly has an edge name",
                case.id
            );
        }

        let svg = export_svg(&scene, &SvgOptions::default());
        let native_labels: Vec<&str> = notation_edge
            .labels
            .iter()
            .map(|label| label.text.as_str())
            .collect();
        assert_registered_label_evidence(case, &native_labels, &svg);
        assert!(
            svg.contains("points=\"80.0,24.0 180.0,24.0\"") || svg.contains("d=\"M 80.0,24.0"),
            "{} route geometry",
            case.id
        );
        assert!(
            svg.contains(&format!("data-kind=\"{kind:?}\"")),
            "{} kind",
            case.id
        );
        assert!(
            svg.contains("data-line=\"") && svg.contains("data-arrow=\""),
            "{} style metadata",
            case.id
        );
        if expected_line == "dashed" {
            assert!(svg.contains("stroke-dasharray=\"6 4\""), "{}", case.id);
        } else {
            assert!(!svg.contains("stroke-dasharray=\"6 4\""), "{}", case.id);
        }
        if let Some(text) = expected_label {
            assert!(
                svg.contains(&format!(">{}</text>", xml_escape_text(text))),
                "{} missing exact SVG edge label {text:?}",
                case.id
            );
        } else {
            assert!(svg.contains("guard Ω"), "{} missing SVG guard", case.id);
        }
        for text in ["0..1", "1..*", "sourceRole", "targetRole"] {
            assert!(svg.contains(text), "{} missing SVG label {text}", case.id);
        }
        match case.expected["arrow"].as_str().expect("arrow") {
            "None" => {}
            "OpenV" => assert!(svg.matches("<polyline points=").count() >= 2),
            "FilledTriangle"
            | "HollowTriangle"
            | "HollowTriangleColon"
            | "HollowTriangleBar"
            | "HollowTriangleDoubleColon"
            | "FilledDiamondStart"
            | "HollowDiamondStart" => assert!(svg.contains("<polygon ")),
            "CirclePlusStart" => {
                assert!(svg.contains("<circle "));
                assert!(svg.contains("stroke-width=\"1.4\""));
            }
            other => panic!("unsupported arrow evidence {other}"),
        }
        syssur_export::parse_svg_tree(&svg, None).expect("valid SVG");
    }
}

#[test]
fn requirement_keyed_cardinality_evidence_matches_exact_text() {
    let cases = [("0", "0..1"), ("1", "1"), ("0..1", "1..*"), ("1..*", "*")];
    for (source, target) in cases {
        let scene = edge_scene(
            RelationshipKind::Connection,
            None,
            EdgeEndLabels {
                source_role: None,
                source_multiplicity: Some(source.into()),
                target_role: None,
                target_multiplicity: Some(target.into()),
            },
        );
        let notation = scene.notation.edges.values().next().expect("edge");
        assert!(notation.labels.iter().any(|label| label.text == source));
        assert!(notation.labels.iter().any(|label| label.text == target));
        let svg = export_svg(&scene, &SvgOptions::default());
        assert!(svg.contains(source), "SVG omitted source {source}");
        assert!(svg.contains(target), "SVG omitted target {target}");
    }
}

#[test]
fn requirement_keyed_compartment_evidence_matches_pinned_oracle() {
    let oracles = read_json("tools/omg-conformance/graphical_oracles.json");
    let glyphs = &oracles["glyphs"];
    for case in registry()
        .cases
        .iter()
        .filter(|case| case.kind == "compartment")
    {
        let glyph = case.oracle["glyph"].as_str().expect("glyph");
        assert_eq!(case.oracle["glyph_sha256"], glyphs[glyph]["sha256"]);
        let production = case.oracle["production"].as_str().expect("production");
        let heading = case.expected["heading"].as_str().expect("heading");
        let id = ElementId::new(format!("Evidence::{production}"));
        let path = InstancePath::root(id.clone());
        let key = path.canonical_key();
        let mut attributes = vec![
            format!("## {heading}"),
            "first Ω entry".into(),
            "second 日本語 entry".into(),
        ];
        attributes.extend((2..25).map(|index| format!("entry-{index:02}")));
        let mut graph = DefinitionGraph::default();
        graph.semantic.elements.insert(
            id.clone(),
            SemanticElement {
                id,
                metaclass: "PartDefinition".into(),
                name: Some("CompartmentEvidence".into()),
                short_name: Some("CompartmentEvidence".into()),
                owner: None,
                is_def: true,
                doc: None,
                type_refs: vec![],
                specializes: vec![],
                subsets: vec![],
                redefines: vec![],
                references: vec![],
                span: span(),
            },
        );
        let input = LayoutInput {
            direction: LayoutDirection::TopToBottom,
            target_aspect_ratio: 1.0,
            nodes: vec![LayoutNodeSpec {
                path: path.clone(),
                parent: None,
                label: "CompartmentEvidence".into(),
                shape: NodeShape::PartBlock,
                width: 320.0,
                height: 500.0,
                header_height: 42.0,
                ports: vec![],
                span: span(),
            }],
            edges: vec![],
        };
        let meta = BTreeMap::from([(
            key.clone(),
            NodeMeta {
                is_def: true,
                type_name: None,
                type_def: None,
                specializes: None,
                multiplicity: None,
                source_file: "evidence.sysml".into(),
                origin: FeatureOrigin::Owned,
                attributes,
                short_id: None,
                doc: None,
                stereotype: "«part def»".into(),
                badges: vec![],
                icon_uri: None,
            },
        )]);
        let notation = build_graphical_scene(&graph, &input, &meta);
        let scene = DiagramScene {
            title: case.id.clone(),
            view_kind: ViewKind::General,
            direction: LayoutDirection::TopToBottom,
            input,
            layout: LayoutOutput {
                nodes: BTreeMap::from([(
                    key.clone(),
                    PositionedNode {
                        path,
                        parent: None,
                        label: "CompartmentEvidence".into(),
                        shape: NodeShape::PartBlock,
                        rect: Rect2 {
                            x: 0.0,
                            y: 0.0,
                            w: 320.0,
                            h: 500.0,
                        },
                        ports: vec![],
                    },
                )]),
                edges: vec![],
                bounds: Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: 320.0,
                    h: 500.0,
                },
            },
            meta,
            notation,
        };
        let native = &scene.notation.nodes[&key].compartments[0];
        assert_eq!(native.production, production, "{}", case.id);
        assert_eq!(native.entries[0], "first Ω entry", "{}", case.id);
        assert_eq!(native.entries[1], "second 日本語 entry", "{}", case.id);
        assert!(native.overflow, "{}", case.id);
        assert_eq!(native.visible_entries.len(), 18, "{}", case.id);

        let svg = export_svg(&scene, &SvgOptions::default());
        let native_labels: Vec<&str> = native.visible_entries.iter().map(String::as_str).collect();
        assert_registered_label_evidence(case, &native_labels, &svg);
        assert!(
            svg.contains(&format!("data-compartment=\"{production}\"")),
            "{} normalized production",
            case.id
        );
        assert!(
            svg.contains("x1=\"1.0\" y1=") && svg.contains("x2=\"319.0\""),
            "{} compartment geometry",
            case.id
        );
        assert!(svg.contains("first Ω entry"), "{}", case.id);
        assert!(svg.contains("second 日本語 entry"), "{}", case.id);
        assert!(svg.contains('…'), "{}", case.id);
        assert!(!svg.contains("entry-24"), "{} clipped tail", case.id);
        syssur_export::parse_svg_tree(&svg, None).expect("valid SVG");
    }
}

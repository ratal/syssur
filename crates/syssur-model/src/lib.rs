//! Core Syssur domain model separating the SysML v2 Definition Graph
//! from the dynamic Contextual Instance Tree (`InstancePath`), view filters,
//! and cross-model traceability graph.

pub mod canonical;
pub mod diagnostics;
mod elements;
mod filter;
mod graph;
mod ids;
mod instance;
pub mod policy;
mod query;
mod semantic;
pub mod version;
#[cfg(not(target_arch = "wasm32"))]
mod workspace_io;

pub use canonical::*;
pub use elements::*;
pub use filter::*;
pub use graph::*;
pub use ids::*;
pub use instance::*;
pub use query::{DefinitionGraphIndex, IndexedDefinitionGraph, SemanticGraphIndex};
pub use semantic::*;
#[cfg(not(target_arch = "wasm32"))]
pub use workspace_io::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_part_def(id: &str, name: &str) -> PartDef {
        PartDef {
            id: ElementId::new(id),
            name: name.into(),
            specializes: vec![],
            ports: vec![],
            parts: vec![],
            attributes: vec![],
            attribute_usages: vec![],
            owned_features: vec![],
            doc: None,
            span: Span::new("test.sysml", 0, 1),
        }
    }

    fn test_alias(id: &str, name: &str, target: &str) -> SysmlElement {
        SysmlElement {
            id: ElementId::new(id),
            name: name.into(),
            kind: SysmlElementKind::Alias,
            is_def: false,
            short_id: None,
            type_ref: Some(ElementId::new(target)),
            specializes: vec![],
            doc: None,
            is_anonymous: false,
            annotated_elements: vec![],
            locale: None,
            language: None,
            custom_keyword: None,
            custom_keywords: vec![],
            members: vec![],
            result_expr: None,
            span: Span::new("test.sysml", 0, 1),
        }
    }

    #[test]
    fn legacy_geometry_items_deserialize_with_new_shape_metadata_defaults() {
        let item = GeometryItem {
            id: ElementId::new("shape"),
            owner_id: ElementId::new("owner"),
            name: "legacy".to_string(),
            shape_kind: ShapeKind::Box,
            source_type: "ShapeItems::Box".to_string(),
            length_um: Some(1_000_000),
            width_um: Some(2_000_000),
            height_um: Some(3_000_000),
            radius_um: None,
            position_um: [0, 0, 0],
            rotation_micro: identity_rotation_micro(),
            box_corner_origin: true,
            is_definition_template: false,
            csg_role: CsgRole::Solid,
            raw_dimensions: BTreeMap::new(),
            parameters: GeometryParameters::default(),
            topology: GeometryTopology::default(),
            span: Span::new("legacy.sysml", 1, 2),
        };
        let mut value = serde_json::to_value(item).expect("serialize current geometry item");
        let object = value.as_object_mut().expect("geometry JSON object");
        object.remove("source_type");
        object.remove("parameters");
        object.remove("topology");

        let restored: GeometryItem =
            serde_json::from_value(value).expect("deserialize legacy geometry item");
        assert_eq!(restored.shape_kind, ShapeKind::Box);
        assert_eq!(restored.length_um, Some(1_000_000));
        assert!(restored.source_type.is_empty());
        assert_eq!(restored.parameters, GeometryParameters::default());
        assert_eq!(restored.topology, GeometryTopology::default());
    }

    #[test]
    fn ambiguous_short_part_names_are_not_resolved() {
        let mut graph = DefinitionGraph::default();
        graph.part_defs.insert(
            ElementId::new("PkgA::Widget"),
            test_part_def("PkgA::Widget", "Widget"),
        );
        graph.part_defs.insert(
            ElementId::new("PkgB::Widget"),
            test_part_def("PkgB::Widget", "Widget"),
        );

        assert!(graph.resolve_part_def(&ElementId::new("Widget")).is_none());
        assert!(graph
            .resolve_part_def(&ElementId::new("PkgA::Widget"))
            .is_some());
    }

    #[test]
    fn ambiguous_short_port_names_are_not_resolved() {
        let mut graph = DefinitionGraph::default();
        for id in ["PkgA::Port", "PkgB::Port"] {
            graph.port_defs.insert(
                ElementId::new(id),
                PortDef {
                    id: ElementId::new(id),
                    name: "Port".into(),
                    specializes: vec![],
                    direction: PortDirection::In,
                    item_type: None,
                    features: vec![],
                    nested_ports: vec![],
                    doc: None,
                    span: Span::new("test.sysml", 0, 1),
                },
            );
        }

        assert!(graph.resolve_port_def(&ElementId::new("Port")).is_none());
        assert!(graph
            .resolve_port_def(&ElementId::new("PkgA::Port"))
            .is_some());
    }

    #[test]
    fn ambiguous_short_aliases_are_not_resolved() {
        let mut graph = DefinitionGraph::default();
        graph.part_defs.insert(
            ElementId::new("PkgA::Widget"),
            test_part_def("PkgA::Widget", "Widget"),
        );
        graph.part_defs.insert(
            ElementId::new("PkgB::Widget"),
            test_part_def("PkgB::Widget", "Widget"),
        );
        graph.generic_elements.insert(
            ElementId::new("PkgA::Alias"),
            test_alias("PkgA::Alias", "Alias", "PkgA::Widget"),
        );
        graph.generic_elements.insert(
            ElementId::new("PkgB::Alias"),
            test_alias("PkgB::Alias", "Alias", "PkgB::Widget"),
        );

        assert!(graph.resolve_part_def(&ElementId::new("Alias")).is_none());
        assert_eq!(
            graph
                .resolve_part_def(&ElementId::new("PkgA::Alias"))
                .map(|part| part.id.clone()),
            Some(ElementId::new("PkgA::Widget"))
        );
    }

    #[test]
    fn conjugated_port_flips_direction() {
        assert_eq!(
            PortDirection::Out.effective_direction(false),
            PortDirection::Out
        );
        assert_eq!(
            PortDirection::Out.effective_direction(true),
            PortDirection::In
        );
        assert_eq!(
            PortDirection::In.effective_direction(true),
            PortDirection::Out
        );
        assert_eq!(
            PortDirection::InOut.effective_direction(true),
            PortDirection::InOut
        );
    }

    #[test]
    fn instance_tree_expands_multiplicity_and_keeps_paths_distinct() {
        let mut graph = DefinitionGraph::default();
        let wheel_def = ElementId::new("ChassisPkg::Wheel");
        graph.part_defs.insert(
            wheel_def.clone(),
            PartDef {
                id: wheel_def.clone(),
                name: "Wheel".into(),
                specializes: vec![],
                ports: vec![],
                parts: vec![],
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::new("chassis.sysml", 10, 40),
            },
        );
        let chassis_def = ElementId::new("ChassisPkg::Chassis");
        graph.part_defs.insert(
            chassis_def.clone(),
            PartDef {
                id: chassis_def.clone(),
                name: "Chassis".into(),
                specializes: vec![],
                ports: vec![],
                parts: vec![PartUsage {
                    id: ElementId::new("ChassisPkg::Chassis::wheel"),
                    name: "wheel".into(),
                    type_def: Some(wheel_def),
                    multiplicity: Some(4),
                    origin: FeatureOrigin::Owned,
                    ports: vec![],
                    nested_parts: vec![],
                    attributes: vec![],
                    owned_features: vec![],
                    doc: None,
                    span: Span::new("chassis.sysml", 60, 85),
                }],
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::new("chassis.sysml", 50, 100),
            },
        );

        let tree = InstanceNode::expand_from_graph(&graph, &chassis_def, 3).unwrap();
        assert_eq!(tree.children.len(), 4);
        assert_eq!(tree.children[0].label, "wheel[1]");
        assert_eq!(tree.children[3].label, "wheel[4]");
        assert_ne!(
            tree.children[0].path.canonical_key(),
            tree.children[3].path.canonical_key()
        );
    }

    #[test]
    fn view_filter_matches_recursive_and_direct_expose() {
        let filter = ViewFilter {
            expose_patterns: vec!["Power::**".into(), "RoverSystem::*".into()],
            element_filters: vec![],
            filter_exprs: vec![],
            include_relationships: vec![RelationshipKind::Connection],
        };
        assert!(filter.matches_element(&ElementId::new("Power::BatteryPack::powerOut")));
        assert!(filter.matches_element(&ElementId::new("RoverSystem::Rover")));
        assert!(!filter.matches_element(&ElementId::new("RoverSystem::Rover::chassis")));
        assert!(filter.allows_relationship(RelationshipKind::Connection));
        assert!(!filter.allows_relationship(RelationshipKind::Satisfy));

        let rel_filter = ViewFilter {
            expose_patterns: vec!["PartsTree::**".into()],
            element_filters: vec![],
            filter_exprs: vec![],
            include_relationships: vec![],
        };
        assert!(rel_filter.matches_element(&ElementId::new(
            "SimpleVehicleModel::VehicleConfigurations::VehicleConfiguration_b::PartsTree::vehicle_b"
        )));
        let direct_rel = ViewFilter {
            expose_patterns: vec!["PartsTree::*".into()],
            element_filters: vec![],
            filter_exprs: vec![],
            include_relationships: vec![],
        };
        assert!(direct_rel.matches_element(&ElementId::new(
            "SimpleVehicleModel::VehicleConfigurations::VehicleConfiguration_b::PartsTree::vehicle_b"
        )));
        assert!(!direct_rel.matches_element(&ElementId::new(
            "SimpleVehicleModel::VehicleConfigurations::VehicleConfiguration_b::PartsTree::vehicle_b::engine"
        )));
    }

    #[test]
    fn port_compatibility_checks_type_and_conjugated_direction() {
        let mut graph = DefinitionGraph::default();
        let power_def = ElementId::new("Power::PowerPort");
        let torque_def = ElementId::new("ChassisPkg::DriveTorquePort");
        graph.port_defs.insert(
            power_def.clone(),
            PortDef {
                id: power_def.clone(),
                name: "PowerPort".into(),
                specializes: vec![],
                direction: PortDirection::Out,
                item_type: Some("PowerFlow".into()),
                features: vec![],
                nested_ports: vec![],
                doc: None,
                span: Span::default(),
            },
        );
        graph.port_defs.insert(
            torque_def.clone(),
            PortDef {
                id: torque_def.clone(),
                name: "DriveTorquePort".into(),
                specializes: vec![],
                direction: PortDirection::Out,
                item_type: Some("Real".into()),
                features: vec![],
                nested_ports: vec![],
                doc: None,
                span: Span::default(),
            },
        );

        let p_out = PortUsage {
            id: ElementId::new("pOut"),
            name: "powerOut".into(),
            port_def: Some(power_def.clone()),
            is_conjugated: false,
            direction: PortDirection::Out,
            explicit_direction: None,
            origin: FeatureOrigin::Owned,
            span: Span::default(),
        };
        let p_in_conj = PortUsage {
            id: ElementId::new("pIn"),
            name: "powerIn".into(),
            port_def: Some(power_def.clone()),
            is_conjugated: true,
            direction: PortDirection::In,
            explicit_direction: None,
            origin: FeatureOrigin::Owned,
            span: Span::default(),
        };
        let p_out_unconj = PortUsage {
            is_conjugated: false,
            direction: PortDirection::Out,
            explicit_direction: None,
            ..p_in_conj.clone()
        };
        let torque_in = PortUsage {
            id: ElementId::new("tIn"),
            name: "driveIn".into(),
            port_def: Some(torque_def),
            is_conjugated: true,
            direction: PortDirection::In,
            explicit_direction: None,
            origin: FeatureOrigin::Owned,
            span: Span::default(),
        };

        assert_eq!(
            graph.check_port_compatibility(&p_out, &p_in_conj),
            PortCompatibility::Compatible
        );
        assert_eq!(
            graph.check_port_compatibility(&p_out, &p_out_unconj),
            PortCompatibility::DirectionMismatch {
                source_dir: PortDirection::Out,
                target_dir: PortDirection::Out,
            }
        );
        assert_eq!(
            graph.check_port_compatibility(&p_out, &torque_in),
            PortCompatibility::TypeMismatch {
                source_type: "PowerPort".into(),
                target_type: "DriveTorquePort".into(),
            }
        );

        // Explicit `inout` on a PortUsage typed by an `out` PortDef must remain `InOut`.
        let block_id = ElementId::new("Power::Block");
        graph.part_defs.insert(
            block_id.clone(),
            PartDef {
                id: block_id.clone(),
                name: "Block".into(),
                specializes: vec![],
                ports: vec![PortUsage {
                    id: block_id.child("bi"),
                    name: "bi".into(),
                    port_def: Some(power_def.clone()),
                    is_conjugated: false,
                    direction: PortDirection::InOut,
                    explicit_direction: Some(PortDirection::InOut),
                    origin: FeatureOrigin::Owned,
                    span: Span::default(),
                }],
                parts: vec![],
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::default(),
            },
        );
        let eff = graph.effective_ports_for_def(&block_id);
        assert_eq!(eff[0].direction, PortDirection::InOut);
        assert_eq!(eff[0].explicit_direction, Some(PortDirection::InOut));
        assert_eq!(
            graph.check_port_compatibility(&eff[0], &p_out),
            PortCompatibility::Compatible
        );
        assert_eq!(
            graph.check_port_compatibility(&eff[0], &p_in_conj),
            PortCompatibility::Compatible
        );
    }

    #[test]
    fn resolve_action_matches_exact_and_short_name() {
        let mut graph = DefinitionGraph::default();
        let act_id = ElementId::new("System Behavior::Visitor Arrival Story");
        graph.actions.insert(
            act_id.clone(),
            ActionNode {
                id: act_id.clone(),
                name: "Visitor Arrival Story".into(),
                kind: ActionNodeKind::Action,
                is_def: false,
                type_def: None,
                specializes: vec![],
                params: vec![],
                detail: None,
                return_param: None,
                doc: None,
                children: vec![],
                span: Span::new("behavior.sysml", 0, 20),
            },
        );
        assert_eq!(graph.resolve_action(&act_id).map(|a| &a.id), Some(&act_id));
        assert_eq!(
            graph
                .resolve_action(&ElementId::new("Visitor Arrival Story"))
                .map(|a| &a.id),
            Some(&act_id)
        );
        assert_eq!(ViewKind::default(), ViewKind::General);
    }
}

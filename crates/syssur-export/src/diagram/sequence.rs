use super::sizing::fit_generic_element_size;
use super::NodeMeta;
use super::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, FeatureOrigin, InstancePath, PortDirection, RelationshipKind, SequenceNode,
    ViewFilter,
};

fn split_event_endpoint(endpoint: &str) -> (&str, Option<&str>) {
    match endpoint.split_once('.') {
        Some((lifeline, ev)) => (lifeline, Some(ev)),
        None => (endpoint, None),
    }
}

pub(super) fn build_sequence_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut seqs: Vec<&SequenceNode> = Vec::new();
    match scope {
        ViewScope::AdHocRoot(id) => {
            if let Some(s) = graph.resolve_sequence(id) {
                seqs.push(s);
            } else {
                let prefix = format!("{}::", id.as_str());
                for s in graph.sequences.values() {
                    if s.id.as_str().starts_with(&prefix) {
                        seqs.push(s);
                    }
                }
            }
        }
        ViewScope::SysmlView(_) => {
            for s in graph.sequences.values() {
                if filter.is_none_or(|f| f.matches_element(&s.id)) {
                    seqs.push(s);
                }
            }
        }
        ViewScope::Workspace => {
            for s in graph.sequences.values() {
                if !s.span.file.starts_with("<stdlib>")
                    && (!s.lifelines.is_empty() || !s.messages.is_empty())
                    && filter.is_none_or(|f| f.matches_element(&s.id))
                {
                    seqs.push(s);
                }
            }
        }
    }

    for seq in seqs {
        let frame_path = InstancePath::root(seq.id.clone());
        let frame_stereo = if graph.part_defs.contains_key(&seq.id) {
            "«part def»"
        } else if graph.top_level_parts.contains_key(&seq.id) {
            "«part»"
        } else if seq.is_def {
            "«occurrence def»"
        } else {
            "«occurrence»"
        };
        let (frame_w, frame_h) = fit_generic_element_size(
            frame_stereo,
            &seq.name,
            None,
            NodeShape::GenericElement,
            seq.doc.is_some(),
        );
        let gate_ports: Vec<LayoutPortSpec> = seq
            .gates
            .iter()
            .map(|g| LayoutPortSpec {
                name: g.name.clone(),
                direction: PortDirection::InOut,
                is_conjugated: false,
                type_label: None,
                span: g.span.clone(),
            })
            .collect();
        let gate_names: BTreeSet<&str> = seq.gates.iter().map(|g| g.name.as_str()).collect();
        input.nodes.push(LayoutNodeSpec {
            path: frame_path.clone(),
            parent: None,
            label: seq.name.clone(),
            shape: NodeShape::GenericElement,
            width: frame_w.max(240.0),
            height: frame_h.max(160.0),
            header_height: 48.0,
            ports: gate_ports,
            span: seq.span.clone(),
        });
        meta.insert(
            frame_path.canonical_key(),
            NodeMeta {
                is_def: seq.is_def,
                type_name: None,
                type_def: Some(seq.id.clone()),
                specializes: None,
                multiplicity: None,
                source_file: seq.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: Vec::new(),
                short_id: None,
                doc: seq.doc.clone(),
                stereotype: frame_stereo.to_string(),
                badges: Vec::new(),
                icon_uri: None,
            },
        );

        let mut lifeline_paths: BTreeMap<String, InstancePath> = BTreeMap::new();
        for ll in &seq.lifelines {
            let ll_path = frame_path.push(ll.id.clone());
            let type_name = ll.type_def.as_ref().map(|t| t.short_name().to_string());
            let title_len = ll.name.chars().count()
                + type_name.as_deref().map_or(0, |tn| tn.chars().count() + 3);
            let width = (title_len as f32 * 8.2 + 34.0).clamp(120.0, 240.0);
            let ports: Vec<LayoutPortSpec> = ll
                .events
                .iter()
                .map(|ev| LayoutPortSpec {
                    name: ev.name.clone(),
                    direction: PortDirection::InOut,
                    is_conjugated: false,
                    type_label: None,
                    span: ev.span.clone(),
                })
                .collect();

            input.nodes.push(LayoutNodeSpec {
                path: ll_path.clone(),
                parent: Some(frame_path.clone()),
                label: ll.name.clone(),
                shape: NodeShape::Lifeline,
                width,
                height: 160.0,
                header_height: 0.0,
                ports,
                span: ll.span.clone(),
            });
            meta.insert(
                ll_path.canonical_key(),
                NodeMeta {
                    is_def: false,
                    type_name,
                    type_def: ll.type_def.clone(),
                    specializes: None,
                    multiplicity: None,
                    source_file: ll.span.file.clone(),
                    origin: FeatureOrigin::Owned,
                    attributes: Vec::new(),
                    short_id: None,
                    doc: None,
                    stereotype: "«part»".to_string(),
                    badges: Vec::new(),
                    icon_uri: None,
                },
            );
            lifeline_paths.insert(ll.name.clone(), ll_path);
        }

        let resolve_seq_endpoint = |ep: &str| -> Option<(InstancePath, Option<String>)> {
            let (ll_or_gate, ev_opt) = split_event_endpoint(ep);
            if let Some(p) = lifeline_paths.get(ll_or_gate) {
                Some((p.clone(), ev_opt.map(str::to_string)))
            } else if ev_opt.is_none() && gate_names.contains(ll_or_gate) {
                Some((frame_path.clone(), Some(ll_or_gate.to_string())))
            } else {
                None
            }
        };

        for (idx, msg) in seq.messages.iter().enumerate() {
            let (Some((src_path, src_ev)), Some((dst_path, dst_ev))) = (
                resolve_seq_endpoint(&msg.source),
                resolve_seq_endpoint(&msg.target),
            ) else {
                continue;
            };
            let label = match (&msg.name, &msg.payload) {
                (Some(n), Some(p)) => Some(format!("{n} : {p}")),
                (Some(n), None) => Some(n.clone()),
                (None, Some(p)) => Some(format!(": {p}")),
                (None, None) => None,
            };
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", msg.id),
                source_node: src_path,
                source_port: src_ev,
                target_node: dst_path,
                target_port: dst_ev,
                kind: RelationshipKind::Message,
                label,
                guard: None,
                end_labels: None,
                span: msg.span.clone(),
            });
        }

        for (idx, ord) in seq.orders.iter().enumerate() {
            let (src_ll, src_ev) = split_event_endpoint(&ord.before);
            let (dst_ll, dst_ev) = split_event_endpoint(&ord.after);
            let (Some(src_path), Some(dst_path)) =
                (lifeline_paths.get(src_ll), lifeline_paths.get(dst_ll))
            else {
                continue;
            };
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#ord_{idx}", seq.id),
                source_node: src_path.clone(),
                source_port: src_ev.map(str::to_string),
                target_node: dst_path.clone(),
                target_port: dst_ev.map(str::to_string),
                kind: RelationshipKind::Succession,
                label: None,
                guard: None,
                end_labels: None,
                span: ord.span.clone(),
            });
        }
    }
}

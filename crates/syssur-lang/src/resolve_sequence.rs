use std::collections::{BTreeMap, BTreeSet, HashMap};
use syssur_model::{
    DefinitionGraph, ElementId, SequenceEvent, SequenceLifeline, SequenceMessage, SequenceNode,
    SequenceOrder, SysmlElementKind,
};

fn direct_base_refs(graph: &DefinitionGraph, id: &ElementId) -> Vec<ElementId> {
    let mut refs = Vec::new();
    let mut push_unique = |cand: &ElementId| {
        if !refs.iter().any(|existing: &ElementId| existing == cand) {
            refs.push(cand.clone());
        }
    };
    if let Some(pu) = graph.top_level_parts.get(id) {
        if let Some(ref td) = pu.type_def {
            push_unique(td);
        }
    }
    if let Some(pd) = graph.part_defs.get(id) {
        for base in &pd.specializes {
            push_unique(base);
        }
    }
    if let Some(ge) = graph.generic_elements.get(id) {
        if let Some(ref tr) = ge.type_ref {
            push_unique(tr);
        }
        for base in &ge.specializes {
            push_unique(base);
        }
    }
    refs
}

fn build_seq_by_short(
    sequences: &BTreeMap<ElementId, SequenceNode>,
) -> HashMap<String, Vec<ElementId>> {
    let mut by_short: HashMap<String, Vec<ElementId>> = HashMap::new();
    for id in sequences.keys() {
        by_short
            .entry(id.short_name().to_string())
            .or_default()
            .push(id.clone());
    }
    by_short
}

fn resolve_base_sequence_id(
    sequences: &BTreeMap<ElementId, SequenceNode>,
    seq_by_short: &HashMap<String, Vec<ElementId>>,
    child_id: &ElementId,
    base_ref: &ElementId,
) -> Option<ElementId> {
    if base_ref != child_id && sequences.contains_key(base_ref) {
        return Some(base_ref.clone());
    }
    let short = base_ref.short_name();
    if let Some((prefix, _)) = child_id.as_str().rsplit_once("::") {
        let sibling = ElementId::new(format!("{prefix}::{short}"));
        if sibling != *child_id && sequences.contains_key(&sibling) {
            return Some(sibling);
        }
    }
    let candidates = seq_by_short.get(short)?;
    candidates
        .iter()
        .find(|cand| *cand != child_id && sequences.get(*cand).is_some_and(|s| s.is_def))
        .or_else(|| candidates.iter().find(|cand| *cand != child_id))
        .cloned()
}

fn promote_sequence_realizations(graph: &mut DefinitionGraph) {
    for _ in 0..4 {
        let seq_by_short = build_seq_by_short(&graph.sequences);
        let mut to_insert: Vec<SequenceNode> = Vec::new();

        for (id, pu) in &graph.top_level_parts {
            if graph.sequences.contains_key(id) || pu.nested_parts.is_empty() {
                continue;
            }
            let Some(ref td) = pu.type_def else {
                continue;
            };
            if resolve_base_sequence_id(&graph.sequences, &seq_by_short, id, td).is_some() {
                to_insert.push(SequenceNode {
                    id: id.clone(),
                    name: pu.name.clone(),
                    is_def: false,
                    doc: None,
                    lifelines: Vec::new(),
                    messages: Vec::new(),
                    orders: Vec::new(),
                    gates: Vec::new(),
                    span: pu.span.clone(),
                });
            }
        }

        for (id, pd) in &graph.part_defs {
            if graph.sequences.contains_key(id) || pd.parts.is_empty() {
                continue;
            }
            if pd.specializes.iter().any(|base| {
                resolve_base_sequence_id(&graph.sequences, &seq_by_short, id, base).is_some()
            }) {
                to_insert.push(SequenceNode {
                    id: id.clone(),
                    name: pd.name.clone(),
                    is_def: true,
                    doc: pd.doc.clone(),
                    lifelines: Vec::new(),
                    messages: Vec::new(),
                    orders: Vec::new(),
                    gates: Vec::new(),
                    span: pd.span.clone(),
                });
            }
        }

        for (id, ge) in &graph.generic_elements {
            if graph.sequences.contains_key(id)
                || ge.kind != SysmlElementKind::Occurrence
                || ge.members.is_empty()
            {
                continue;
            }
            let matches_base = ge.type_ref.iter().chain(ge.specializes.iter()).any(|base| {
                resolve_base_sequence_id(&graph.sequences, &seq_by_short, id, base).is_some()
            });
            if matches_base {
                to_insert.push(SequenceNode {
                    id: id.clone(),
                    name: ge.name.clone(),
                    is_def: ge.is_def,
                    doc: ge.doc.clone(),
                    lifelines: Vec::new(),
                    messages: Vec::new(),
                    orders: Vec::new(),
                    gates: Vec::new(),
                    span: ge.span.clone(),
                });
            }
        }

        if to_insert.is_empty() {
            break;
        }
        for node in to_insert {
            graph.sequences.insert(node.id.clone(), node);
        }
    }
}

fn collect_ancestors(
    graph: &DefinitionGraph,
    base_sequences: &BTreeMap<ElementId, SequenceNode>,
    seq_by_short: &HashMap<String, Vec<ElementId>>,
    seq_id: &ElementId,
    visited: &mut BTreeSet<ElementId>,
    out: &mut Vec<ElementId>,
) {
    if !visited.insert(seq_id.clone()) {
        return;
    }
    for base_ref in direct_base_refs(graph, seq_id) {
        if let Some(anc_id) =
            resolve_base_sequence_id(base_sequences, seq_by_short, seq_id, &base_ref)
        {
            if !visited.contains(&anc_id) {
                collect_ancestors(graph, base_sequences, seq_by_short, &anc_id, visited, out);
                if !out.contains(&anc_id) {
                    out.push(anc_id);
                }
            }
        }
    }
}

fn is_known_event_endpoint(
    events_by_ll: &BTreeMap<String, BTreeSet<String>>,
    gate_names: &BTreeSet<String>,
    ep: &str,
) -> bool {
    match ep.split_once('.') {
        Some((ll, ev)) => events_by_ll.get(ll).is_some_and(|evs| evs.contains(ev)),
        None => gate_names.contains(ep),
    }
}

fn is_known_lifeline_or_gate(
    events_by_ll: &BTreeMap<String, BTreeSet<String>>,
    gate_names: &BTreeSet<String>,
    ep: &str,
) -> bool {
    let head = ep.split_once('.').map_or(ep, |(ll, _)| ll);
    events_by_ll.contains_key(head) || gate_names.contains(head)
}

fn merge_inherited_lifelines(seq: &mut SequenceNode, inherited_lifelines: Vec<SequenceLifeline>) {
    for anc_ll in inherited_lifelines {
        if let Some(ll) = seq.lifelines.iter_mut().find(|l| l.name == anc_ll.name) {
            if ll.type_def.is_none() {
                ll.type_def = anc_ll.type_def;
            }
            for anc_ev in anc_ll.events {
                if !ll.events.iter().any(|e| e.name == anc_ev.name) {
                    ll.events.push(SequenceEvent {
                        id: ll.id.child(&anc_ev.name),
                        name: anc_ev.name,
                        span: anc_ev.span,
                    });
                }
            }
        } else {
            let ll_id = seq.id.child(&anc_ll.name);
            let events = anc_ll
                .events
                .into_iter()
                .map(|ev| SequenceEvent {
                    id: ll_id.child(&ev.name),
                    name: ev.name,
                    span: ev.span,
                })
                .collect();
            seq.lifelines.push(SequenceLifeline {
                id: ll_id,
                name: anc_ll.name,
                type_def: anc_ll.type_def,
                events,
                span: anc_ll.span,
            });
        }
    }
}

struct AncestorBaseline {
    lifelines: Vec<SequenceLifeline>,
    gates: Vec<SequenceEvent>,
    messages_by_name: BTreeMap<String, SequenceMessage>,
    messages_order: Vec<SequenceMessage>,
    orders: Vec<SequenceOrder>,
}

fn collect_ancestor_baseline(
    base_sequences: &BTreeMap<ElementId, SequenceNode>,
    ancestors: &[ElementId],
) -> AncestorBaseline {
    let mut inherited_lifelines: Vec<SequenceLifeline> = Vec::new();
    let mut inherited_gates: Vec<SequenceEvent> = Vec::new();
    let mut inherited_messages_by_name: BTreeMap<String, SequenceMessage> = BTreeMap::new();
    let mut inherited_messages_order: Vec<SequenceMessage> = Vec::new();
    let mut inherited_orders: Vec<SequenceOrder> = Vec::new();

    for anc_id in ancestors {
        let Some(anc) = base_sequences.get(anc_id) else {
            continue;
        };
        for anc_ll in &anc.lifelines {
            if let Some(ll) = inherited_lifelines
                .iter_mut()
                .find(|l| l.name == anc_ll.name)
            {
                if ll.type_def.is_none() {
                    ll.type_def = anc_ll.type_def.clone();
                }
                for anc_ev in &anc_ll.events {
                    if !ll.events.iter().any(|e| e.name == anc_ev.name) {
                        ll.events.push(anc_ev.clone());
                    }
                }
            } else {
                inherited_lifelines.push(anc_ll.clone());
            }
        }
        for anc_g in &anc.gates {
            if !inherited_gates.iter().any(|g| g.name == anc_g.name) {
                inherited_gates.push(anc_g.clone());
            }
        }
        for anc_m in &anc.messages {
            if let Some(ref name) = anc_m.name {
                inherited_messages_by_name.insert(name.clone(), anc_m.clone());
                if let Some(pos) = inherited_messages_order
                    .iter()
                    .position(|m| m.name.as_deref() == Some(name.as_str()))
                {
                    inherited_messages_order[pos] = anc_m.clone();
                } else {
                    inherited_messages_order.push(anc_m.clone());
                }
            } else {
                inherited_messages_order.push(anc_m.clone());
            }
        }
        for ord in &anc.orders {
            if !inherited_orders
                .iter()
                .any(|o| o.before == ord.before && o.after == ord.after)
            {
                inherited_orders.push(ord.clone());
            }
        }
    }

    AncestorBaseline {
        lifelines: inherited_lifelines,
        gates: inherited_gates,
        messages_by_name: inherited_messages_by_name,
        messages_order: inherited_messages_order,
        orders: inherited_orders,
    }
}

/// Resolves sequence inheritance and realization bindings after cross-file `type_def` /
/// `specializes` canonicalization:
/// - Promotes sequence realizations/specializations without local `event` clauses when they
///   redefine lifelines/parts of a base `SequenceNode`.
/// - Inherits missing lifelines, events, gates, messages, payloads, and chronological `then`
///   `orders`.
/// - Reconciles redefined flow endpoints (`producer.publicationPort`, bare `server`, etc.) back
///   onto their base sequence's event occurrence endpoints so lifeline dots align directly with
///   message arrows.
pub(crate) fn resolve_sequence_inheritance(graph: &mut DefinitionGraph) {
    promote_sequence_realizations(graph);

    let base_sequences = graph.sequences.clone();
    let seq_by_short = build_seq_by_short(&base_sequences);
    let seq_ids: Vec<ElementId> = base_sequences.keys().cloned().collect();

    for seq_id in seq_ids {
        let mut visited = BTreeSet::new();
        let mut ancestors = Vec::new();
        collect_ancestors(
            graph,
            &base_sequences,
            &seq_by_short,
            &seq_id,
            &mut visited,
            &mut ancestors,
        );
        if ancestors.is_empty() {
            continue;
        }

        let baseline = collect_ancestor_baseline(&base_sequences, &ancestors);

        let Some(seq) = graph.sequences.get_mut(&seq_id) else {
            continue;
        };

        merge_inherited_lifelines(seq, baseline.lifelines);
        for anc_g in baseline.gates {
            if !seq.gates.iter().any(|g| g.name == anc_g.name) {
                seq.gates.push(SequenceEvent {
                    id: seq.id.child(&anc_g.name),
                    name: anc_g.name,
                    span: anc_g.span,
                });
            }
        }

        let events_by_ll: BTreeMap<String, BTreeSet<String>> = seq
            .lifelines
            .iter()
            .map(|ll| {
                let evs = ll.events.iter().map(|e| e.name.clone()).collect();
                (ll.name.clone(), evs)
            })
            .collect();
        let gate_names: BTreeSet<String> = seq.gates.iter().map(|g| g.name.clone()).collect();

        for m in &mut seq.messages {
            let Some(name) = m.name.as_deref() else {
                continue;
            };
            let Some(base_m) = baseline.messages_by_name.get(name) else {
                continue;
            };
            if !is_known_event_endpoint(&events_by_ll, &gate_names, &m.source)
                && is_known_event_endpoint(&events_by_ll, &gate_names, &base_m.source)
            {
                m.source = base_m.source.clone();
            }
            if !is_known_event_endpoint(&events_by_ll, &gate_names, &m.target)
                && is_known_event_endpoint(&events_by_ll, &gate_names, &base_m.target)
            {
                m.target = base_m.target.clone();
            }
            if m.payload.is_none() && base_m.payload.is_some() {
                m.payload = base_m.payload.clone();
            }
        }

        let had_no_messages = seq.messages.is_empty();
        let existing_msg_names: BTreeSet<String> =
            seq.messages.iter().filter_map(|m| m.name.clone()).collect();
        for base_m in baseline.messages_order {
            let missing = match base_m.name.as_ref() {
                Some(n) => !existing_msg_names.contains(n),
                None => had_no_messages,
            };
            if missing
                && is_known_lifeline_or_gate(&events_by_ll, &gate_names, &base_m.source)
                && is_known_lifeline_or_gate(&events_by_ll, &gate_names, &base_m.target)
            {
                seq.messages.push(SequenceMessage {
                    id: seq.id.child(&format!("msg_{}", seq.messages.len())),
                    name: base_m.name,
                    payload: base_m.payload,
                    source: base_m.source,
                    target: base_m.target,
                    span: base_m.span,
                });
            }
        }

        let mut existing_orders: BTreeSet<(String, String)> = seq
            .orders
            .iter()
            .map(|o| (o.before.clone(), o.after.clone()))
            .collect();
        for ord in baseline.orders {
            if is_known_event_endpoint(&events_by_ll, &gate_names, &ord.before)
                && is_known_event_endpoint(&events_by_ll, &gate_names, &ord.after)
                && existing_orders.insert((ord.before.clone(), ord.after.clone()))
            {
                seq.orders.push(ord);
            }
        }
    }
}

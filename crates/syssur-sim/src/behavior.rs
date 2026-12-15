//! Pure-Rust native SysML v2 / KerML step-by-step behavioral execution engine.
//!
//! Executes SysML v2 Actions (`ActionNode` + `SuccessionEdge`), States (`StateNode` +
//! `TransitionEdge`, including orthogonal `parallel` regions & `entry`/`do`/`exit`), and
//! Sequences (`SequenceNode` lifelines, messages, and partial-order successions) using
//! native SysML v2 Occurrences and Snapshots (no UML fUML or W3C SCXML bloat).

use crate::expr::{apply_assignment, eval_bool, SimValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, SequenceNode, StateNode,
    SuccessionEdge, TransitionEdge,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BehaviorTarget {
    Action(ElementId),
    StateMachine(ElementId),
    Sequence(ElementId),
}

impl BehaviorTarget {
    pub fn element_id(&self) -> &ElementId {
        match self {
            Self::Action(id) | Self::StateMachine(id) | Self::Sequence(id) => id,
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Action(_) => "Action",
            Self::StateMachine(_) => "State",
            Self::Sequence(_) => "Sequence",
        }
    }

    pub fn display_label(&self) -> String {
        format!("[{}] {}", self.kind_label(), self.element_id().short_name())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OccurrenceRecord {
    pub step: usize,
    pub sim_time_s: f64,
    pub element_id: ElementId,
    pub kind: String,
    pub label: String,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimSnapshot {
    pub step: usize,
    pub sim_time_s: f64,
    pub active_nodes: BTreeSet<ElementId>,
    pub visited_nodes: BTreeSet<ElementId>,
    pub recent_edges: Vec<(String, String)>,
    pub variables: BTreeMap<String, SimValue>,
    pub pending_signals: Vec<String>,
    pub sequence_cursor: usize,
    pub state_dwell_s: BTreeMap<ElementId, f64>,
    pub completed: bool,
    pub hit_breakpoint: Option<ElementId>,
}

/// Lightweight live animation projection consumed by `syssur-app::canvas::render`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasAnimationState {
    pub active: bool,
    pub active_nodes: BTreeSet<ElementId>,
    pub visited_nodes: BTreeSet<ElementId>,
    pub recent_edges: Vec<(String, String)>,
    pub breakpoints: BTreeSet<ElementId>,
    pub live_badges: BTreeMap<ElementId, String>,
    pub sim_time_s: f64,
    pub step: usize,
}

/// Discovers all executable behavioral roots (`Action`, `State`, `Sequence`) in a `DefinitionGraph`.
pub fn list_executable_behaviors(graph: &DefinitionGraph) -> Vec<BehaviorTarget> {
    let mut out = Vec::new();
    for (id, st) in &graph.states {
        if !st.children.is_empty()
            || graph
                .transitions
                .iter()
                .any(|t| t.owner_scope == *id || t.owner_scope.short_name() == st.name)
        {
            out.push(BehaviorTarget::StateMachine(id.clone()));
        }
    }
    for (id, act) in &graph.actions {
        if !act.children.is_empty()
            || graph
                .successions
                .iter()
                .any(|s| s.owner_scope == *id || s.owner_scope.short_name() == act.name)
        {
            out.push(BehaviorTarget::Action(id.clone()));
        }
    }
    for id in graph.sequences.keys() {
        out.push(BehaviorTarget::Sequence(id.clone()));
    }
    if out.is_empty() {
        for id in graph.states.keys() {
            out.push(BehaviorTarget::StateMachine(id.clone()));
        }
        for id in graph.actions.keys() {
            out.push(BehaviorTarget::Action(id.clone()));
        }
    }
    out
}

/// Interactive step-by-step SysML v2 behavioral execution session.
#[derive(Clone, Debug)]
pub struct SysmlBehaviorEngine {
    pub target: BehaviorTarget,
    pub step: usize,
    pub sim_time_s: f64,
    pub active_nodes: BTreeSet<ElementId>,
    pub visited_nodes: BTreeSet<ElementId>,
    pub recent_edges: Vec<(String, String)>,
    pub breakpoints: BTreeSet<ElementId>,
    pub variables: BTreeMap<String, SimValue>,
    pub pending_signals: VecDeque<String>,
    pub sequence_cursor: usize,
    pub state_dwell_s: BTreeMap<ElementId, f64>,
    pub occurrences: Vec<OccurrenceRecord>,
    pub snapshots: Vec<SimSnapshot>,
    pub completed: bool,
    pub hit_breakpoint: Option<ElementId>,
    pub signal_history: BTreeMap<String, Vec<(f64, f64)>>,
}

impl SysmlBehaviorEngine {
    pub fn new(graph: &DefinitionGraph, target: BehaviorTarget) -> Self {
        let mut variables = seed_initial_variables(graph);
        variables.insert("simTime".to_string(), SimValue::Real(0.0));
        let mut engine = Self {
            target,
            step: 0,
            sim_time_s: 0.0,
            active_nodes: BTreeSet::new(),
            visited_nodes: BTreeSet::new(),
            recent_edges: Vec::new(),
            breakpoints: BTreeSet::new(),
            variables,
            pending_signals: VecDeque::new(),
            sequence_cursor: 0,
            state_dwell_s: BTreeMap::new(),
            occurrences: Vec::new(),
            snapshots: Vec::new(),
            completed: false,
            hit_breakpoint: None,
            signal_history: BTreeMap::new(),
        };
        engine.initialize(graph);
        engine
    }

    pub fn reset(&mut self, graph: &DefinitionGraph) {
        let saved_bps = self.breakpoints.clone();
        let target = self.target.clone();
        *self = Self::new(graph, target);
        self.breakpoints = saved_bps;
    }

    pub fn toggle_breakpoint(&mut self, id: &ElementId) -> bool {
        if self.breakpoints.contains(id) {
            self.breakpoints.remove(id);
            false
        } else {
            self.breakpoints.insert(id.clone());
            true
        }
    }

    pub fn inject_signal(&mut self, signal: impl Into<String>) {
        let sig = signal.into().trim().to_string();
        if !sig.is_empty() {
            self.pending_signals.push_back(sig);
        }
    }

    pub fn set_variable(&mut self, name: impl Into<String>, value: SimValue) {
        let key = name.into();
        if let Some(num) = value.as_f64() {
            self.signal_history
                .entry(key.clone())
                .or_default()
                .push((self.sim_time_s, num));
        }
        self.variables.insert(key, value);
    }

    fn initialize(&mut self, graph: &DefinitionGraph) {
        match self.target.clone() {
            BehaviorTarget::StateMachine(root_id) => {
                if let Some(root) = find_state_node(graph, &root_id) {
                    enter_initial_states(
                        root,
                        &mut self.active_nodes,
                        &mut self.variables,
                        &mut self.occurrences,
                        0,
                        0.0,
                    );
                    for id in &self.active_nodes {
                        self.visited_nodes.insert(id.clone());
                        self.state_dwell_s.insert(id.clone(), 0.0);
                    }
                }
            }
            BehaviorTarget::Action(root_id) => {
                if let Some(root) = find_action_node(graph, &root_id) {
                    let starts = initial_action_nodes(root, &graph.successions);
                    for id in starts {
                        self.active_nodes.insert(id.clone());
                        self.visited_nodes.insert(id.clone());
                        self.occurrences.push(OccurrenceRecord {
                            step: 0,
                            sim_time_s: 0.0,
                            element_id: id.clone(),
                            kind: "ActionStart".to_string(),
                            label: id.short_name().to_string(),
                            details: "Initial Action Performance activated".to_string(),
                        });
                    }
                }
            }
            BehaviorTarget::Sequence(root_id) => {
                if let Some(seq) = graph.resolve_sequence(&root_id) {
                    if let Some(first_ll) = seq.lifelines.first() {
                        self.active_nodes.insert(first_ll.id.clone());
                        self.visited_nodes.insert(first_ll.id.clone());
                    }
                    self.occurrences.push(OccurrenceRecord {
                        step: 0,
                        sim_time_s: 0.0,
                        element_id: seq.id.clone(),
                        kind: "SequenceStart".to_string(),
                        label: seq.name.clone(),
                        details: format!("{} message(s) ready", seq.messages.len()),
                    });
                }
            }
        }
        self.record_numeric_history();
        self.push_snapshot();
    }

    fn record_numeric_history(&mut self) {
        for (k, v) in &self.variables {
            if k == "simTime" {
                continue;
            }
            if let Some(num) = v.as_f64() {
                let hist = self.signal_history.entry(k.clone()).or_default();
                if hist.len() >= 1000 {
                    hist.remove(0);
                }
                hist.push((self.sim_time_s, num));
            }
        }
    }

    fn push_snapshot(&mut self) {
        self.snapshots.push(SimSnapshot {
            step: self.step,
            sim_time_s: self.sim_time_s,
            active_nodes: self.active_nodes.clone(),
            visited_nodes: self.visited_nodes.clone(),
            recent_edges: self.recent_edges.clone(),
            variables: self.variables.clone(),
            pending_signals: self.pending_signals.iter().cloned().collect(),
            sequence_cursor: self.sequence_cursor,
            state_dwell_s: self.state_dwell_s.clone(),
            completed: self.completed,
            hit_breakpoint: self.hit_breakpoint.clone(),
        });
    }

    /// Reverts the simulation cleanly to the previous SysML v2 `Snapshot`.
    pub fn step_back(&mut self) -> bool {
        if self.snapshots.len() <= 1 {
            return false;
        }
        self.snapshots.pop();
        if let Some(prev) = self.snapshots.last().cloned() {
            self.step = prev.step;
            self.sim_time_s = prev.sim_time_s;
            self.active_nodes = prev.active_nodes;
            self.visited_nodes = prev.visited_nodes;
            self.recent_edges = prev.recent_edges;
            self.variables = prev.variables;
            self.pending_signals = prev.pending_signals.into_iter().collect();
            self.sequence_cursor = prev.sequence_cursor;
            self.state_dwell_s = prev.state_dwell_s;
            self.completed = prev.completed;
            self.hit_breakpoint = prev.hit_breakpoint;
            self.occurrences.retain(|o| o.step <= self.step);
            true
        } else {
            false
        }
    }

    /// Advances the native SysML v2 behavioral execution by one discrete step (`dt_s`).
    pub fn step_forward(&mut self, graph: &DefinitionGraph, dt_s: f64) -> bool {
        if self.completed {
            return false;
        }
        let dt = dt_s.max(1e-4);
        self.step += 1;
        self.sim_time_s += dt;
        self.variables
            .insert("simTime".to_string(), SimValue::Real(self.sim_time_s));
        self.recent_edges.clear();
        self.hit_breakpoint = None;

        match self.target.clone() {
            BehaviorTarget::StateMachine(root_id) => {
                self.step_state_machine(graph, &root_id, dt);
            }
            BehaviorTarget::Action(root_id) => {
                self.step_action(graph, &root_id);
            }
            BehaviorTarget::Sequence(root_id) => {
                self.step_sequence(graph, &root_id);
            }
        }

        // Check breakpoints against newly active nodes
        for act_id in &self.active_nodes {
            if self.breakpoints.contains(act_id) {
                self.hit_breakpoint = Some(act_id.clone());
                break;
            }
        }

        self.record_numeric_history();
        self.push_snapshot();
        !self.completed
    }

    /// Runs up to `max_steps` steps, stopping early on completion or breakpoint hit.
    pub fn run_until_breakpoint(
        &mut self,
        graph: &DefinitionGraph,
        max_steps: usize,
        dt_s: f64,
    ) -> usize {
        let mut executed = 0usize;
        for _ in 0..max_steps {
            if self.completed {
                break;
            }
            self.step_forward(graph, dt_s);
            executed += 1;
            if self.hit_breakpoint.is_some() || self.completed {
                break;
            }
        }
        executed
    }

    fn step_state_machine(&mut self, graph: &DefinitionGraph, root_id: &ElementId, dt: f64) {
        let Some(root) = find_state_node(graph, root_id) else {
            self.completed = true;
            return;
        };
        let mut all_states = BTreeMap::new();
        index_states(root, &mut all_states);

        for id in &self.active_nodes {
            *self.state_dwell_s.entry(id.clone()).or_insert(0.0) += dt;
            if let Some(st) = all_states.get(id) {
                if let Some(ref do_act) = st.do_action {
                    if let Some((k, v)) = apply_assignment(do_act, &mut self.variables) {
                        self.occurrences.push(OccurrenceRecord {
                            step: self.step,
                            sim_time_s: self.sim_time_s,
                            element_id: id.clone(),
                            kind: "StateDoAction".to_string(),
                            label: st.name.clone(),
                            details: format!("{k} := {}", v.display_compact()),
                        });
                    }
                }
            }
        }

        let transitions: Vec<&TransitionEdge> = graph
            .transitions
            .iter()
            .filter(|t| {
                t.owner_scope == *root_id
                    || t.owner_scope
                        .as_str()
                        .starts_with(&format!("{}::", root_id.as_str()))
                    || t.owner_scope.short_name() == root.name
            })
            .collect();

        let current_active: Vec<ElementId> = self.active_nodes.iter().cloned().collect();
        let mut next_active = self.active_nodes.clone();
        let mut consumed_signal = false;
        let front_sig = self.pending_signals.front().cloned();

        for src_id in current_active {
            let src_short = src_id.short_name();
            let dwell = self.state_dwell_s.get(&src_id).copied().unwrap_or(0.0);
            let matching = transitions.iter().find(|tr| {
                let src_match = tr.source == src_id.as_str()
                    || tr.source.rsplit("::").next() == Some(src_short)
                    || tr.source.rsplit('.').next() == Some(src_short);
                if !src_match {
                    return false;
                }
                let trig_ok = match tr
                    .trigger
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    None => true,
                    Some(trig) => {
                        if let Some(delay_s) = parse_after_trigger_seconds(trig) {
                            dwell >= delay_s
                        } else if let Some(cond) = trig.strip_prefix("when ") {
                            eval_bool(cond, &self.variables)
                        } else if let Some(ref sig) = front_sig {
                            trig_matches_signal(trig, sig)
                        } else {
                            false
                        }
                    }
                };
                if !trig_ok {
                    return false;
                }
                tr.guard
                    .as_deref()
                    .is_none_or(|g| eval_bool(g, &self.variables))
            });

            if let Some(tr) = matching {
                if let Some(trig) = tr.trigger.as_deref() {
                    if let Some(ref sig) = front_sig {
                        if trig_matches_signal(trig, sig) {
                            consumed_signal = true;
                        }
                    }
                }
                // Run exit action on source state
                if let Some(src_node) = all_states.get(&src_id) {
                    if let Some(ref ex) = src_node.exit_action {
                        apply_assignment(ex, &mut self.variables);
                    }
                }
                next_active.remove(&src_id);
                self.state_dwell_s.remove(&src_id);

                // Run transition effect
                if let Some(ref eff) = tr.effect {
                    apply_assignment(eff, &mut self.variables);
                }

                // Resolve target state
                let dst_id = resolve_state_target(&tr.target, &all_states).unwrap_or_else(|| {
                    root_id.child(tr.target.rsplit("::").next().unwrap_or(&tr.target))
                });
                next_active.insert(dst_id.clone());
                self.visited_nodes.insert(dst_id.clone());
                self.state_dwell_s.insert(dst_id.clone(), 0.0);
                if let Some(dst_node) = all_states.get(&dst_id) {
                    if let Some(ref en) = dst_node.entry_action {
                        apply_assignment(en, &mut self.variables);
                    }
                    if !dst_node.children.is_empty() {
                        enter_initial_states(
                            dst_node,
                            &mut next_active,
                            &mut self.variables,
                            &mut self.occurrences,
                            self.step,
                            self.sim_time_s,
                        );
                    }
                }

                self.recent_edges
                    .push((src_id.as_str().to_string(), dst_id.as_str().to_string()));
                self.occurrences.push(OccurrenceRecord {
                    step: self.step,
                    sim_time_s: self.sim_time_s,
                    element_id: dst_id.clone(),
                    kind: "Transition".to_string(),
                    label: format!("{} -> {}", src_short, dst_id.short_name()),
                    details: format!(
                        "trigger={} guard={}",
                        tr.trigger.as_deref().unwrap_or("completion"),
                        tr.guard.as_deref().unwrap_or("true")
                    ),
                });
            }
        }

        if consumed_signal {
            self.pending_signals.pop_front();
        }
        self.active_nodes = next_active;
        if self.active_nodes.is_empty() {
            self.completed = true;
        }
    }

    fn step_action(&mut self, graph: &DefinitionGraph, root_id: &ElementId) {
        let Some(root) = find_action_node(graph, root_id) else {
            self.completed = true;
            return;
        };
        let mut all_actions = BTreeMap::new();
        index_actions(root, &mut all_actions);

        let succs: Vec<&SuccessionEdge> = graph
            .successions
            .iter()
            .filter(|s| {
                s.owner_scope == *root_id
                    || s.owner_scope
                        .as_str()
                        .starts_with(&format!("{}::", root_id.as_str()))
                    || s.owner_scope.short_name() == root.name
            })
            .collect();

        let current_active: Vec<ElementId> = self.active_nodes.iter().cloned().collect();
        let mut next_active = BTreeSet::new();
        let mut consumed_signal = false;
        let front_sig = self.pending_signals.front().cloned();

        for cur_id in current_active {
            let node = all_actions.get(&cur_id).copied();
            let cur_short = cur_id.short_name();

            if let Some(act) = node {
                match act.kind {
                    ActionNodeKind::Done | ActionNodeKind::Terminate => {
                        self.occurrences.push(OccurrenceRecord {
                            step: self.step,
                            sim_time_s: self.sim_time_s,
                            element_id: cur_id.clone(),
                            kind: "ActionDone".to_string(),
                            label: act.name.clone(),
                            details: "Performance terminated".to_string(),
                        });
                        continue;
                    }
                    ActionNodeKind::Accept => {
                        let expected = act.detail.as_deref().unwrap_or(&act.name);
                        let matched = front_sig
                            .as_deref()
                            .is_some_and(|s| trig_matches_signal(expected, s));
                        if !matched {
                            // Keep waiting on this AcceptAction performance
                            next_active.insert(cur_id.clone());
                            continue;
                        }
                        consumed_signal = true;
                        self.occurrences.push(OccurrenceRecord {
                            step: self.step,
                            sim_time_s: self.sim_time_s,
                            element_id: cur_id.clone(),
                            kind: "AcceptAction".to_string(),
                            label: act.name.clone(),
                            details: format!(
                                "Accepted signal '{}'",
                                front_sig.as_deref().unwrap_or("")
                            ),
                        });
                    }
                    ActionNodeKind::Send => {
                        let sig = act
                            .detail
                            .as_deref()
                            .unwrap_or(&act.name)
                            .trim()
                            .to_string();
                        self.pending_signals.push_back(sig.clone());
                        self.occurrences.push(OccurrenceRecord {
                            step: self.step,
                            sim_time_s: self.sim_time_s,
                            element_id: cur_id.clone(),
                            kind: "SendAction".to_string(),
                            label: act.name.clone(),
                            details: format!("Sent '{sig}'"),
                        });
                    }
                    ActionNodeKind::Assign => {
                        if let Some(ref detail) = act.detail {
                            if let Some((k, v)) = apply_assignment(detail, &mut self.variables) {
                                self.occurrences.push(OccurrenceRecord {
                                    step: self.step,
                                    sim_time_s: self.sim_time_s,
                                    element_id: cur_id.clone(),
                                    kind: "AssignAction".to_string(),
                                    label: act.name.clone(),
                                    details: format!("{k} := {}", v.display_compact()),
                                });
                            }
                        }
                    }
                    _ => {
                        if let Some(ref detail) = act.detail {
                            apply_assignment(detail, &mut self.variables);
                        }
                    }
                }
            }

            // Follow outgoing successions
            let outgoing: Vec<&SuccessionEdge> = succs
                .iter()
                .copied()
                .filter(|e| {
                    e.source == cur_id.as_str()
                        || e.source.rsplit("::").next() == Some(cur_short)
                        || e.source.rsplit('.').next() == Some(cur_short)
                })
                .collect();

            if outgoing.is_empty() {
                continue;
            }

            let is_fork = node.is_some_and(|n| matches!(n.kind, ActionNodeKind::Fork));
            let is_decide =
                node.is_some_and(|n| matches!(n.kind, ActionNodeKind::Decide | ActionNodeKind::If));

            let mut fired_any = false;
            for edge in outgoing {
                let guard_ok = edge
                    .guard
                    .as_deref()
                    .is_none_or(|g| eval_bool(g, &self.variables));
                if !guard_ok {
                    continue;
                }
                let dst_id =
                    resolve_action_target(&edge.target, &all_actions).unwrap_or_else(|| {
                        root_id.child(edge.target.rsplit("::").next().unwrap_or(&edge.target))
                    });
                next_active.insert(dst_id.clone());
                self.visited_nodes.insert(dst_id.clone());
                self.recent_edges
                    .push((cur_id.as_str().to_string(), dst_id.as_str().to_string()));
                self.occurrences.push(OccurrenceRecord {
                    step: self.step,
                    sim_time_s: self.sim_time_s,
                    element_id: dst_id.clone(),
                    kind: if is_fork { "ForkBranch" } else { "Succession" }.to_string(),
                    label: format!("{} -> {}", cur_short, dst_id.short_name()),
                    details: edge.guard.clone().unwrap_or_else(|| "then".to_string()),
                });
                fired_any = true;
                if is_decide {
                    break;
                }
            }
            if !fired_any {
                // No guard satisfied yet; remain active
                next_active.insert(cur_id);
            }
        }

        if consumed_signal {
            self.pending_signals.pop_front();
        }
        self.active_nodes = next_active;
        if self.active_nodes.is_empty() {
            self.completed = true;
        }
    }

    fn step_sequence(&mut self, graph: &DefinitionGraph, root_id: &ElementId) {
        let Some(seq) = graph.resolve_sequence(root_id) else {
            self.completed = true;
            return;
        };
        if self.sequence_cursor >= seq.messages.len() {
            self.active_nodes.clear();
            self.completed = true;
            return;
        }
        let msg = &seq.messages[self.sequence_cursor];
        self.sequence_cursor += 1;

        self.active_nodes.clear();
        let src_ll = find_sequence_lifeline(seq, &msg.source);
        let dst_ll = find_sequence_lifeline(seq, &msg.target);
        if let Some(ref s) = src_ll {
            self.active_nodes.insert(s.clone());
            self.visited_nodes.insert(s.clone());
        }
        if let Some(ref d) = dst_ll {
            self.active_nodes.insert(d.clone());
            self.visited_nodes.insert(d.clone());
        }
        self.recent_edges.push((
            src_ll
                .as_ref()
                .map(|id| id.as_str().to_string())
                .unwrap_or_else(|| msg.source.clone()),
            dst_ll
                .as_ref()
                .map(|id| id.as_str().to_string())
                .unwrap_or_else(|| msg.target.clone()),
        ));
        let label = msg
            .name
            .as_deref()
            .or(msg.payload.as_deref())
            .unwrap_or("message");
        self.occurrences.push(OccurrenceRecord {
            step: self.step,
            sim_time_s: self.sim_time_s,
            element_id: msg.id.clone(),
            kind: "MessageTransfer".to_string(),
            label: format!("{} -> {} : {label}", msg.source, msg.target),
            details: msg.payload.clone().unwrap_or_default(),
        });
        if self.sequence_cursor >= seq.messages.len() {
            self.completed = true;
        }
    }

    /// Builds a lightweight overlay projection for real-time diagram canvas animation.
    pub fn canvas_animation_state(&self) -> CanvasAnimationState {
        let mut live_badges = BTreeMap::new();
        for id in &self.active_nodes {
            let dwell = self
                .state_dwell_s
                .get(id)
                .map(|d| format!("ACTIVE ({d:.1}s)"))
                .unwrap_or_else(|| format!("ACTIVE #{}", self.step));
            live_badges.insert(id.clone(), dwell);
        }
        CanvasAnimationState {
            active: true,
            active_nodes: self.active_nodes.clone(),
            visited_nodes: self.visited_nodes.clone(),
            recent_edges: self.recent_edges.clone(),
            breakpoints: self.breakpoints.clone(),
            live_badges,
            sim_time_s: self.sim_time_s,
            step: self.step,
        }
    }

    /// Exports the recorded runtime trace as native SysML v2 `occurrence` / `snapshot` syntax.
    pub fn export_sysml_snapshots(&self) -> String {
        let mut out = String::new();
        let target_short = self.target.element_id().short_name();
        out.push_str(&format!(
            "package SimulationTrace_{target_short} {{\n    private import ScalarValues::*;\n\n    occurrence simExecution {{\n"
        ));
        for snap in &self.snapshots {
            out.push_str(&format!("        snapshot step_{} {{\n", snap.step));
            out.push_str(&format!(
                "            attribute simTime_s : Real = {:.4};\n",
                snap.sim_time_s
            ));
            let active_csv: Vec<&str> =
                snap.active_nodes.iter().map(|id| id.short_name()).collect();
            out.push_str(&format!(
                "            attribute activePerformances : String = \"{}\";\n",
                active_csv.join(", ")
            ));
            for (k, v) in &snap.variables {
                if k == "simTime" || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                let ty = match v {
                    SimValue::Real(_) => "Real",
                    SimValue::Int(_) => "Integer",
                    SimValue::Bool(_) => "Boolean",
                    SimValue::String(_) | SimValue::Enum(_) => "String",
                };
                out.push_str(&format!(
                    "            attribute {k} : {ty} = {};\n",
                    v.display_compact()
                ));
            }
            out.push_str("        }\n");
        }
        out.push_str("    }\n}\n");
        out
    }

    /// Exports occurrence history as CSV.
    pub fn export_csv(&self) -> String {
        let mut out = String::from("step,sim_time_s,element,kind,label,details\n");
        for o in &self.occurrences {
            out.push_str(&format!(
                "{},{:.4},\"{}\",\"{}\",\"{}\",\"{}\"\n",
                o.step,
                o.sim_time_s,
                o.element_id.as_str().replace('"', "\"\""),
                o.kind.replace('"', "\"\""),
                o.label.replace('"', "\"\""),
                o.details.replace('"', "\"\""),
            ));
        }
        out
    }
}

fn seed_initial_variables(graph: &DefinitionGraph) -> BTreeMap<String, SimValue> {
    let mut vars = BTreeMap::new();
    for def in graph.part_defs.values() {
        for au in &def.attribute_usages {
            if let Some(ref expr) = au.value_expr {
                let val = SimValue::parse_literal(expr);
                vars.entry(au.name.clone()).or_insert_with(|| val.clone());
                vars.insert(format!("{}.{}", def.name, au.name), val);
            }
        }
    }
    for pu in graph.top_level_parts.values() {
        for au in &pu.attributes {
            if let Some(ref expr) = au.value_expr {
                let val = SimValue::parse_literal(expr);
                vars.insert(au.name.clone(), val.clone());
                vars.insert(format!("{}.{}", pu.name, au.name), val);
            }
        }
    }
    vars
}

fn find_state_node<'a>(graph: &'a DefinitionGraph, id: &ElementId) -> Option<&'a StateNode> {
    if let Some(st) = graph.resolve_state(id) {
        return Some(st);
    }
    for st in graph.states.values() {
        if let Some(found) = find_state_recursive(st, id) {
            return Some(found);
        }
    }
    None
}

fn find_state_recursive<'a>(node: &'a StateNode, id: &ElementId) -> Option<&'a StateNode> {
    if node.id == *id || node.name == id.short_name() {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_state_recursive(ch, id) {
            return Some(found);
        }
    }
    None
}

fn find_action_node<'a>(graph: &'a DefinitionGraph, id: &ElementId) -> Option<&'a ActionNode> {
    if let Some(act) = graph.resolve_action(id) {
        return Some(act);
    }
    for act in graph.actions.values() {
        if let Some(found) = find_action_recursive(act, id) {
            return Some(found);
        }
    }
    None
}

fn find_action_recursive<'a>(node: &'a ActionNode, id: &ElementId) -> Option<&'a ActionNode> {
    if node.id == *id || node.name == id.short_name() {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_action_recursive(ch, id) {
            return Some(found);
        }
    }
    None
}

fn index_states<'a>(node: &'a StateNode, out: &mut BTreeMap<ElementId, &'a StateNode>) {
    out.insert(node.id.clone(), node);
    for ch in &node.children {
        index_states(ch, out);
    }
}

fn index_actions<'a>(node: &'a ActionNode, out: &mut BTreeMap<ElementId, &'a ActionNode>) {
    out.insert(node.id.clone(), node);
    for ch in &node.children {
        index_actions(ch, out);
    }
}

fn enter_initial_states(
    parent: &StateNode,
    active: &mut BTreeSet<ElementId>,
    vars: &mut BTreeMap<String, SimValue>,
    occurrences: &mut Vec<OccurrenceRecord>,
    step: usize,
    sim_time_s: f64,
) {
    if parent.children.is_empty() {
        active.insert(parent.id.clone());
        if let Some(ref en) = parent.entry_action {
            apply_assignment(en, vars);
        }
        occurrences.push(OccurrenceRecord {
            step,
            sim_time_s,
            element_id: parent.id.clone(),
            kind: "StateEntry".to_string(),
            label: parent.name.clone(),
            details: "State entered".to_string(),
        });
        return;
    }
    if parent.is_parallel {
        // Enter EVERY orthogonal region in parallel!
        for region in &parent.children {
            enter_initial_states(region, active, vars, occurrences, step, sim_time_s);
        }
    } else if let Some(first_child) = parent.children.first() {
        enter_initial_states(first_child, active, vars, occurrences, step, sim_time_s);
    }
}

fn initial_action_nodes(root: &ActionNode, successions: &[SuccessionEdge]) -> Vec<ElementId> {
    if root.children.is_empty() {
        return vec![root.id.clone()];
    }
    let explicit_starts: Vec<ElementId> = root
        .children
        .iter()
        .filter(|c| matches!(c.kind, ActionNodeKind::Start))
        .map(|c| c.id.clone())
        .collect();
    if !explicit_starts.is_empty() {
        return explicit_starts;
    }
    let targets: BTreeSet<&str> = successions
        .iter()
        .filter(|s| s.owner_scope == root.id || s.owner_scope.short_name() == root.name)
        .map(|s| s.target.rsplit("::").next().unwrap_or(&s.target))
        .collect();
    let roots: Vec<ElementId> = root
        .children
        .iter()
        .filter(|c| !targets.contains(c.name.as_str()))
        .map(|c| c.id.clone())
        .collect();
    if roots.is_empty() {
        vec![root.children[0].id.clone()]
    } else {
        roots
    }
}

fn resolve_state_target(raw: &str, states: &BTreeMap<ElementId, &StateNode>) -> Option<ElementId> {
    let tail = raw
        .trim()
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw);
    states
        .keys()
        .find(|id| id.as_str() == raw || id.short_name() == tail)
        .cloned()
}

fn resolve_action_target(
    raw: &str,
    actions: &BTreeMap<ElementId, &ActionNode>,
) -> Option<ElementId> {
    let tail = raw
        .trim()
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw);
    actions
        .keys()
        .find(|id| id.as_str() == raw || id.short_name() == tail)
        .cloned()
}

fn find_sequence_lifeline(seq: &SequenceNode, endpoint: &str) -> Option<ElementId> {
    let tail = endpoint
        .trim()
        .split('.')
        .next()
        .unwrap_or(endpoint)
        .rsplit("::")
        .next()
        .unwrap_or(endpoint);
    seq.lifelines
        .iter()
        .find(|ll| ll.name == tail || ll.id.as_str() == endpoint)
        .map(|ll| ll.id.clone())
}

fn trig_matches_signal(trigger: &str, signal: &str) -> bool {
    let norm = |s: &str| {
        s.trim()
            .trim_start_matches("accept ")
            .trim()
            .split(':')
            .next()
            .unwrap_or(s)
            .trim()
            .to_ascii_lowercase()
    };
    let t = norm(trigger);
    let s = norm(signal);
    !t.is_empty() && (t == s || t.contains(&s) || s.contains(&t))
}

fn parse_after_trigger_seconds(trigger: &str) -> Option<f64> {
    let rest = trigger.trim().strip_prefix("after ")?.trim();
    let num_str: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let val = num_str.parse::<f64>().ok()?;
    let unit = rest[num_str.len()..].trim().to_ascii_lowercase();
    if unit.starts_with("ms") {
        Some(val / 1000.0)
    } else if unit.starts_with("min") {
        Some(val * 60.0)
    } else {
        Some(val)
    }
}

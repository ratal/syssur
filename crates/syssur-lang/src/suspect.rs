//! Semantic Suspect Links detection, transitive impact propagation,
//! in-source `@SuspectBaseline` / `@LinkReview` persistence, and CI/lint reporting.

use crate::safety::clean_value_token;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    ActionNode, DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, MetadataAnnotation,
    PartUsage, RelationshipKind, Span, StateNode, SysmlElementKind,
};

/// Native SysML v2 traceability relationship covered by Suspect Links analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuspectLinkKind {
    Satisfy,
    Verify,
    Refine,
    Derive,
}

impl SuspectLinkKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Satisfy => "Satisfy",
            Self::Verify => "Verify",
            Self::Refine => "Refine",
            Self::Derive => "Derive",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match clean_value_token(raw).to_ascii_lowercase().as_str() {
            "satisfy" => Some(Self::Satisfy),
            "verify" => Some(Self::Verify),
            "refine" | "refinement" => Some(Self::Refine),
            "derive" | "derivation" => Some(Self::Derive),
            _ => None,
        }
    }
}

/// Review and drift state of a traceability link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuspectStatus {
    Clean,
    Unbaselined,
    DirectSuspect,
    TransitiveSuspect,
}

impl SuspectStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Unbaselined => "Unbaselined",
            Self::DirectSuspect => "Direct Suspect",
            Self::TransitiveSuspect => "Transitive Suspect",
        }
    }

    pub const fn is_suspect(self) -> bool {
        matches!(self, Self::DirectSuspect | Self::TransitiveSuspect)
    }

    fn severity_rank(self) -> u8 {
        match self {
            Self::DirectSuspect => 3,
            Self::TransitiveSuspect => 2,
            Self::Unbaselined => 1,
            Self::Clean => 0,
        }
    }
}

/// Deterministic semantic snapshot + SHA-256 fingerprint of a SysML v2 element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticSnapshot {
    pub fingerprint: String,
    pub summary: String,
    pub fields: BTreeMap<String, String>,
}

/// Semantic Before/After change detected on an upstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDiff {
    pub field: String,
    pub before: String,
    pub after: String,
}

/// Parsed `@LinkReview` metadata attached to a downstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkReviewRecord {
    pub source: String,
    pub kind: String,
    pub verified_fingerprint: String,
    pub reviewer: String,
    pub reviewed_at: String,
    pub rationale: String,
    pub target: ElementId,
    pub span: Span,
}

/// Parsed `@SuspectBaseline` metadata attached to an upstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineRecord {
    pub target: ElementId,
    pub fingerprint: String,
    pub snapshot: String,
    pub baselined_at: String,
    pub baselined_by: String,
    pub span: Span,
}

/// Single traceability link evaluated for direct or transitive upstream drift.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspectLinkItem {
    pub id: String,
    pub kind: SuspectLinkKind,
    pub upstream_id: ElementId,
    pub upstream_name: String,
    pub downstream_id: ElementId,
    pub downstream_name: String,
    pub status: SuspectStatus,
    pub hops: usize,
    pub root_cause_id: Option<ElementId>,
    pub propagation_path: Vec<String>,
    pub baseline_fingerprint: Option<String>,
    pub current_fingerprint: String,
    pub diffs: Vec<FieldDiff>,
    pub last_review: Option<LinkReviewRecord>,
    pub file: String,
    pub span: Span,
}

/// Full Suspect Links report across the SysML v2 workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspectReport {
    pub links: Vec<SuspectLinkItem>,
    pub direct_suspect_count: usize,
    pub transitive_suspect_count: usize,
    pub unbaselined_count: usize,
    pub clean_count: usize,
    pub impacted_elements: BTreeMap<ElementId, SuspectStatus>,
}

impl SuspectReport {
    pub fn total_suspect_count(&self) -> usize {
        self.direct_suspect_count + self.transitive_suspect_count
    }
}

/// Pure-Rust SHA-256 returning `"sha256:<16hex>"` over normalized semantic fields.
fn sha256_short_hex(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (slot, word) in w.iter_mut().take(16).zip(chunk.as_chunks::<4>().0.iter()) {
            *slot = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let next = [a, b, c, d, e, f, g, hh];
        for (slot, delta) in h.iter_mut().zip(next.iter()) {
            *slot = slot.wrapping_add(*delta);
        }
    }
    format!("sha256:{:08x}{:08x}", h[0], h[1])
}

fn normalize_ws(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn encode_snapshot_summary(fields: &BTreeMap<String, String>) -> String {
    fields
        .iter()
        .map(|(k, v)| {
            let esc = v
                .replace('\\', "\\\\")
                .replace(';', ",")
                .replace('=', ":")
                .replace('"', "'");
            format!("{k}={esc}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn decode_snapshot_summary(raw: &str) -> BTreeMap<String, String> {
    let cleaned = clean_value_token(raw);
    let mut map = BTreeMap::new();
    for segment in cleaned.split("; ") {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }
        if let Some((k, v)) = seg.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// Computes a formatting-insensitive semantic fingerprint & snapshot for an element.
pub fn compute_element_snapshot(graph: &DefinitionGraph, id: &ElementId) -> SemanticSnapshot {
    let mut fields = BTreeMap::new();
    let canonical_id =
        resolve_existing_element_id(graph, None, id.as_str()).unwrap_or_else(|| id.clone());

    if let Some(req) = graph.requirements.get(&canonical_id) {
        fields.insert("kind".to_string(), "Requirement".to_string());
        fields.insert("name".to_string(), req.name.clone());
        if let Some(ref sid) = req.short_id {
            fields.insert("shortId".to_string(), normalize_ws(sid));
        }
        if let Some(ref td) = req.type_def {
            fields.insert("type".to_string(), td.short_name().to_string());
        }
        if let Some(ref subj) = req.subject {
            let ty = subj
                .type_def
                .as_ref()
                .map(|d| d.short_name().to_string())
                .unwrap_or_default();
            fields.insert("subject".to_string(), format!("{}:{}", subj.name, ty));
        }
        let type_def_req = req.type_def.as_ref().and_then(|td| {
            graph.requirements.get(td).or_else(|| {
                let short = td.short_name();
                graph.requirements.values().find(|cand| {
                    cand.name == short || cand.id.as_str().ends_with(&format!("::{short}"))
                })
            })
        });
        let eff_doc = req
            .doc
            .as_ref()
            .or_else(|| type_def_req.and_then(|d| d.doc.as_ref()));
        if let Some(doc) = eff_doc {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        let mut assume_items: Vec<String> = req
            .assume_constraints
            .iter()
            .map(|s| normalize_ws(s))
            .collect();
        if assume_items.is_empty() {
            if let Some(td_req) = type_def_req {
                assume_items = td_req
                    .assume_constraints
                    .iter()
                    .map(|s| normalize_ws(s))
                    .collect();
            }
        }
        if !assume_items.is_empty() {
            assume_items.sort();
            fields.insert("assume".to_string(), assume_items.join(" | "));
        }
        let mut require_items: Vec<String> = req
            .require_constraints
            .iter()
            .map(|s| normalize_ws(s))
            .collect();
        if require_items.is_empty() {
            if let Some(td_req) = type_def_req {
                require_items = td_req
                    .require_constraints
                    .iter()
                    .map(|s| normalize_ws(s))
                    .collect();
            }
        }
        if !require_items.is_empty() {
            require_items.sort();
            fields.insert("require".to_string(), require_items.join(" | "));
        }
        if !req.attributes.is_empty() {
            let mut pairs: Vec<String> = req
                .attributes
                .iter()
                .map(|a| normalize_ws(&a.display_label()))
                .collect();
            pairs.sort();
            fields.insert("attributes".to_string(), pairs.join(", "));
        }
    } else if let Some(def) = graph.part_defs.get(&canonical_id) {
        fields.insert("kind".to_string(), "PartDef".to_string());
        fields.insert("name".to_string(), def.name.clone());
        if let Some(doc) = graph
            .generic_elements
            .get(&canonical_id)
            .and_then(|e| e.doc.as_ref())
        {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        if !def.specializes.is_empty() {
            let specs: Vec<String> = def
                .specializes
                .iter()
                .map(|s| s.short_name().to_string())
                .collect();
            fields.insert("specializes".to_string(), specs.join(", "));
        }
        if !def.attribute_usages.is_empty() {
            let mut pairs: Vec<String> = def
                .attribute_usages
                .iter()
                .map(|a| normalize_ws(&a.display_label()))
                .collect();
            pairs.sort();
            fields.insert("attributes".to_string(), pairs.join(", "));
        }
        if !def.ports.is_empty() {
            let mut ports: Vec<String> = def.ports.iter().map(|p| p.name.clone()).collect();
            ports.sort();
            fields.insert("ports".to_string(), ports.join(", "));
        }
    } else if let Some(pu) = find_part_usage_by_id(graph, &canonical_id) {
        fields.insert("kind".to_string(), "PartUsage".to_string());
        fields.insert("name".to_string(), pu.name.clone());
        if let Some(ref td) = pu.type_def {
            fields.insert("type".to_string(), td.short_name().to_string());
        }
        if let Some(mult) = pu.multiplicity {
            fields.insert("multiplicity".to_string(), mult.to_string());
        }
        if let Some(doc) = graph
            .generic_elements
            .get(&canonical_id)
            .and_then(|e| e.doc.as_ref())
        {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        if !pu.attributes.is_empty() {
            let mut pairs: Vec<String> = pu
                .attributes
                .iter()
                .map(|a| normalize_ws(&a.display_label()))
                .collect();
            pairs.sort();
            fields.insert("attributes".to_string(), pairs.join(", "));
        }
    } else if let Some(act) = find_action_by_id(graph, &canonical_id) {
        fields.insert("kind".to_string(), "Action".to_string());
        fields.insert("name".to_string(), act.name.clone());
        if let Some(ref td) = act.type_def {
            fields.insert("type".to_string(), td.short_name().to_string());
        }
        if let Some(ref doc) = act.doc {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        if let Some(ref det) = act.detail {
            fields.insert("detail".to_string(), normalize_ws(det));
        }
    } else if let Some(st) = find_state_by_id(graph, &canonical_id) {
        fields.insert("kind".to_string(), "State".to_string());
        fields.insert("name".to_string(), st.name.clone());
        if let Some(ref doc) = st.doc {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        if let Some(ref do_act) = st.do_action {
            fields.insert("do".to_string(), normalize_ws(do_act));
        }
    } else if let Some(el) = graph.generic_elements.get(&canonical_id) {
        fields.insert("kind".to_string(), format!("{:?}", el.kind));
        fields.insert("name".to_string(), el.name.clone());
        if let Some(ref doc) = el.doc {
            let norm = normalize_ws(doc);
            if !norm.is_empty() {
                fields.insert("doc".to_string(), norm);
            }
        }
        if let Some(ref res) = el.result_expr {
            fields.insert("result".to_string(), normalize_ws(res));
        }
        if !el.members.is_empty() {
            let mut m: Vec<String> = el.members.iter().map(|s| normalize_ws(s)).collect();
            m.sort();
            fields.insert("members".to_string(), m.join(", "));
        }
    } else {
        fields.insert("name".to_string(), canonical_id.short_name().to_string());
    }

    let summary = encode_snapshot_summary(&fields);
    let mut canonical_buf = String::new();
    for (k, v) in &fields {
        canonical_buf.push_str(k);
        canonical_buf.push('=');
        canonical_buf.push_str(v);
        canonical_buf.push('\n');
    }
    let fingerprint = sha256_short_hex(canonical_buf.as_bytes());
    SemanticSnapshot {
        fingerprint,
        summary,
        fields,
    }
}

fn find_part_usage_by_id<'a>(graph: &'a DefinitionGraph, id: &ElementId) -> Option<&'a PartUsage> {
    if let Some(p) = graph.top_level_parts.get(id) {
        return Some(p);
    }
    for def in graph.part_defs.values() {
        if let Some(found) = find_part_in_slice(&def.parts, id) {
            return Some(found);
        }
    }
    for top in graph.top_level_parts.values() {
        if let Some(found) = find_part_in_slice(&top.nested_parts, id) {
            return Some(found);
        }
    }
    None
}

fn find_part_in_slice<'a>(parts: &'a [PartUsage], id: &ElementId) -> Option<&'a PartUsage> {
    for p in parts {
        if &p.id == id {
            return Some(p);
        }
        if let Some(found) = find_part_in_slice(&p.nested_parts, id) {
            return Some(found);
        }
    }
    None
}

fn find_action_by_id<'a>(graph: &'a DefinitionGraph, id: &ElementId) -> Option<&'a ActionNode> {
    if let Some(a) = graph.actions.get(id) {
        return Some(a);
    }
    for a in graph.actions.values() {
        if let Some(found) = find_action_in_slice(&a.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_action_in_slice<'a>(nodes: &'a [ActionNode], id: &ElementId) -> Option<&'a ActionNode> {
    for a in nodes {
        if &a.id == id {
            return Some(a);
        }
        if let Some(found) = find_action_in_slice(&a.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_state_by_id<'a>(graph: &'a DefinitionGraph, id: &ElementId) -> Option<&'a StateNode> {
    if let Some(s) = graph.states.get(id) {
        return Some(s);
    }
    for s in graph.states.values() {
        if let Some(found) = find_state_in_slice(&s.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_state_in_slice<'a>(nodes: &'a [StateNode], id: &ElementId) -> Option<&'a StateNode> {
    for s in nodes {
        if &s.id == id {
            return Some(s);
        }
        if let Some(found) = find_state_in_slice(&s.children, id) {
            return Some(found);
        }
    }
    None
}

fn resolve_existing_element_id(
    graph: &DefinitionGraph,
    owner_scope: Option<&ElementId>,
    raw_path: &str,
) -> Option<ElementId> {
    let normalized = raw_path.trim().replace('.', "::");
    if normalized.is_empty() {
        return None;
    }
    let direct = ElementId::new(&normalized);
    if has_known_element(graph, &direct) {
        return Some(direct);
    }
    if let Some(scope) = owner_scope {
        let mut cur = Some(scope.as_str());
        while let Some(prefix) = cur {
            if !prefix.is_empty() {
                let candidate = ElementId::new(format!("{prefix}::{normalized}"));
                if has_known_element(graph, &candidate) {
                    return Some(candidate);
                }
            }
            cur = prefix.rsplit_once("::").map(|(p, _)| p);
        }
    }
    let suffix = format!("::{normalized}");
    let short = normalized.rsplit("::").next().unwrap_or(&normalized);

    for k in graph.requirements.keys() {
        if k.as_str().ends_with(&suffix) || k.short_name() == short {
            return Some(k.clone());
        }
    }
    for k in graph.part_defs.keys() {
        if k.as_str().ends_with(&suffix) || k.short_name() == short {
            return Some(k.clone());
        }
    }
    for k in graph.top_level_parts.keys() {
        if k.as_str().ends_with(&suffix) || k.short_name() == short {
            return Some(k.clone());
        }
    }
    for k in graph.actions.keys() {
        if k.as_str().ends_with(&suffix) || k.short_name() == short {
            return Some(k.clone());
        }
    }
    for k in graph.states.keys() {
        if k.as_str().ends_with(&suffix) || k.short_name() == short {
            return Some(k.clone());
        }
    }
    for (k, el) in &graph.generic_elements {
        if k.as_str().ends_with(&suffix) || el.name == short {
            return Some(k.clone());
        }
    }
    None
}

fn has_known_element(graph: &DefinitionGraph, id: &ElementId) -> bool {
    graph.requirements.contains_key(id)
        || graph.part_defs.contains_key(id)
        || find_part_usage_by_id(graph, id).is_some()
        || find_action_by_id(graph, id).is_some()
        || find_state_by_id(graph, id).is_some()
        || graph.generic_elements.contains_key(id)
}

#[derive(Clone, Debug)]
struct RawTraceEdge {
    kind: SuspectLinkKind,
    upstream_id: ElementId,
    downstream_id: ElementId,
    file: String,
    span: Span,
}

fn collect_trace_edges(graph: &DefinitionGraph) -> Vec<RawTraceEdge> {
    let mut edges = Vec::new();
    let mut seen = BTreeSet::new();

    for tl in &graph.trace_links {
        if tl.span.file.is_empty() {
            continue;
        }
        let kind = match tl.kind {
            RelationshipKind::Satisfy => SuspectLinkKind::Satisfy,
            RelationshipKind::Verify => SuspectLinkKind::Verify,
            _ => continue,
        };
        let upstream_id = resolve_existing_element_id(graph, None, tl.requirement.as_str())
            .unwrap_or_else(|| tl.requirement.clone());
        // Skip View -> Viewpoint satisfactions unless they refer to a real requirement.
        let is_viewpoint = graph
            .generic_elements
            .get(&upstream_id)
            .is_some_and(|e| matches!(e.kind, SysmlElementKind::Viewpoint));
        if is_viewpoint && !graph.requirements.contains_key(&upstream_id) {
            continue;
        }
        let upstream_scope = upstream_id
            .as_str()
            .rsplit_once("::")
            .map(|(p, _)| ElementId::new(p));
        let downstream_id = resolve_existing_element_id(graph, upstream_scope.as_ref(), &tl.target)
            .unwrap_or_else(|| {
                let norm = tl.target.replace('.', "::");
                match upstream_scope {
                    Some(ref scope)
                        if !norm.contains("::") || !norm.starts_with(scope.as_str()) =>
                    {
                        ElementId::new(format!("{}::{norm}", scope.as_str()))
                    }
                    _ => ElementId::new(norm),
                }
            });
        if upstream_id == downstream_id {
            continue;
        }
        let key = (
            kind,
            upstream_id.as_str().to_string(),
            downstream_id.as_str().to_string(),
        );
        if seen.insert(key) {
            edges.push(RawTraceEdge {
                kind,
                upstream_id,
                downstream_id,
                file: tl.span.file.clone(),
                span: tl.span.clone(),
            });
        }
    }

    for conn in &graph.connections {
        if conn.span.file.is_empty() {
            continue;
        }
        let (kind, up_raw, down_raw) = match conn.kind {
            RelationshipKind::Derivation => (
                SuspectLinkKind::Derive,
                conn.source_path.as_str(),
                conn.target_path.as_str(),
            ),
            // In `#refinement dependency client to supplier;`, supplier is the abstract element being refined (upstream)
            // and client is the detailed refining element (downstream).
            RelationshipKind::Refinement => (
                SuspectLinkKind::Refine,
                conn.target_path.as_str(),
                conn.source_path.as_str(),
            ),
            _ => continue,
        };
        let upstream_id = resolve_existing_element_id(graph, Some(&conn.owner_scope), up_raw)
            .unwrap_or_else(|| ElementId::new(up_raw.replace('.', "::")));
        let downstream_id = resolve_existing_element_id(graph, Some(&conn.owner_scope), down_raw)
            .unwrap_or_else(|| ElementId::new(down_raw.replace('.', "::")));
        if upstream_id == downstream_id {
            continue;
        }
        let key = (
            kind,
            upstream_id.as_str().to_string(),
            downstream_id.as_str().to_string(),
        );
        if seen.insert(key) {
            edges.push(RawTraceEdge {
                kind,
                upstream_id,
                downstream_id,
                file: conn.span.file.clone(),
                span: conn.span.clone(),
            });
        }
    }

    edges
}

fn extract_baselines(graph: &DefinitionGraph) -> BTreeMap<ElementId, BaselineRecord> {
    let mut map = BTreeMap::new();
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "SuspectBaseline" {
            continue;
        }
        let Some(fp) = ann
            .properties
            .get("fingerprint")
            .map(|s| clean_value_token(s))
        else {
            continue;
        };
        if fp.is_empty() {
            continue;
        }
        let target = resolve_existing_element_id(graph, None, ann.target.as_str())
            .unwrap_or_else(|| ann.target.clone());
        map.insert(
            target.clone(),
            BaselineRecord {
                target,
                fingerprint: fp,
                snapshot: ann
                    .properties
                    .get("baselineSummary")
                    .or_else(|| ann.properties.get("snapshot"))
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                baselined_at: ann
                    .properties
                    .get("baselinedAt")
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                baselined_by: ann
                    .properties
                    .get("baselinedBy")
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                span: ann.span.clone(),
            },
        );
    }
    map
}

fn extract_link_reviews(graph: &DefinitionGraph) -> Vec<LinkReviewRecord> {
    let mut reviews = Vec::new();
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "LinkReview" {
            continue;
        }
        let source = ann
            .properties
            .get("upstreamSource")
            .or_else(|| ann.properties.get("source"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let kind = ann
            .properties
            .get("linkKind")
            .or_else(|| ann.properties.get("kind"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let verified_fingerprint = ann
            .properties
            .get("verifiedFingerprint")
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        if source.is_empty() || verified_fingerprint.is_empty() {
            continue;
        }
        let target = resolve_existing_element_id(graph, None, ann.target.as_str())
            .unwrap_or_else(|| ann.target.clone());
        reviews.push(LinkReviewRecord {
            source,
            kind,
            verified_fingerprint,
            reviewer: ann
                .properties
                .get("reviewer")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            reviewed_at: ann
                .properties
                .get("reviewedAt")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            rationale: ann
                .properties
                .get("rationale")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            target,
            span: ann.span.clone(),
        });
    }
    reviews
}

fn matching_review<'a>(
    reviews: &'a [LinkReviewRecord],
    edge: &RawTraceEdge,
) -> Option<&'a LinkReviewRecord> {
    let up_qn = edge.upstream_id.as_str();
    let up_short = edge.upstream_id.short_name();
    let kind_lbl = edge.kind.label();
    reviews.iter().rfind(|r| {
        let target_matches = r.target == edge.downstream_id
            || r.target.short_name() == edge.downstream_id.short_name()
            || edge
                .downstream_id
                .as_str()
                .starts_with(&format!("{}::", r.target.as_str()));
        let src_matches = r.source == up_qn
            || r.source == up_short
            || r.source.rsplit("::").next() == Some(up_short);
        let kind_matches = r.kind.is_empty() || r.kind.eq_ignore_ascii_case(kind_lbl);
        target_matches && src_matches && kind_matches
    })
}

fn compute_field_diffs(
    before_snapshot: &str,
    after_fields: &BTreeMap<String, String>,
) -> Vec<FieldDiff> {
    let before_fields = decode_snapshot_summary(before_snapshot);
    let mut keys = BTreeSet::new();
    for k in before_fields.keys() {
        keys.insert(k.clone());
    }
    for k in after_fields.keys() {
        keys.insert(k.clone());
    }
    let mut diffs = Vec::new();
    for k in keys {
        let b = before_fields.get(&k).cloned().unwrap_or_default();
        let a = after_fields.get(&k).cloned().unwrap_or_default();
        if b != a {
            diffs.push(FieldDiff {
                field: k,
                before: b,
                after: a,
            });
        }
    }
    diffs
}

/// Evaluates all `Satisfy`, `Verify`, `Refine`, and `Derive` links for direct drift
/// and transitive cascading impacts.
pub fn analyze_suspect_links(graph: &DefinitionGraph) -> SuspectReport {
    let edges = collect_trace_edges(graph);
    if edges.is_empty() {
        return SuspectReport::default();
    }
    let baselines = extract_baselines(graph);
    let reviews = extract_link_reviews(graph);

    let mut snapshots: BTreeMap<ElementId, SemanticSnapshot> = BTreeMap::new();
    for e in &edges {
        snapshots
            .entry(e.upstream_id.clone())
            .or_insert_with(|| compute_element_snapshot(graph, &e.upstream_id));
        snapshots
            .entry(e.downstream_id.clone())
            .or_insert_with(|| compute_element_snapshot(graph, &e.downstream_id));
    }

    // 1. Identify direct drift / direct suspect links
    let mut outgoing: BTreeMap<ElementId, Vec<usize>> = BTreeMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        outgoing
            .entry(edge.upstream_id.clone())
            .or_default()
            .push(idx);
    }

    let mut link_statuses = Vec::with_capacity(edges.len());
    let mut link_hops = vec![1usize; edges.len()];
    let mut link_roots: Vec<Option<ElementId>> = vec![None; edges.len()];
    let mut link_paths: Vec<Vec<String>> = vec![Vec::new(); edges.len()];
    let mut direct_diffs: Vec<Vec<FieldDiff>> = vec![Vec::new(); edges.len()];

    // BFS queue of (drifted_element, root_cause_id, hop_depth, path_names)
    let mut queue: VecDeque<(ElementId, ElementId, usize, Vec<String>)> = VecDeque::new();
    let mut best_transitive_hop: BTreeMap<ElementId, usize> = BTreeMap::new();

    for (idx, edge) in edges.iter().enumerate() {
        let up_snap = &snapshots[&edge.upstream_id];
        let base_opt = baselines.get(&edge.upstream_id);
        let rev_opt = matching_review(&reviews, edge);

        let status = match base_opt {
            None => SuspectStatus::Unbaselined,
            Some(base) => {
                if base.fingerprint == up_snap.fingerprint
                    || rev_opt.is_some_and(|r| r.verified_fingerprint == up_snap.fingerprint)
                {
                    SuspectStatus::Clean
                } else {
                    direct_diffs[idx] = compute_field_diffs(&base.snapshot, &up_snap.fields);
                    link_roots[idx] = Some(edge.upstream_id.clone());
                    link_paths[idx] = vec![
                        edge.upstream_id.short_name().to_string(),
                        format!(
                            "{} ({})",
                            edge.downstream_id.short_name(),
                            edge.kind.label()
                        ),
                    ];
                    queue.push_back((
                        edge.downstream_id.clone(),
                        edge.upstream_id.clone(),
                        1,
                        link_paths[idx].clone(),
                    ));
                    best_transitive_hop.insert(edge.downstream_id.clone(), 1);
                    SuspectStatus::DirectSuspect
                }
            }
        };
        link_statuses.push(status);
    }

    // 2. Transitive BFS propagation through downstream links
    while let Some((cur_elem, root_id, depth, path)) = queue.pop_front() {
        let Some(out_indices) = outgoing.get(&cur_elem) else {
            continue;
        };
        for &idx in out_indices {
            let edge = &edges[idx];
            if link_statuses[idx] == SuspectStatus::DirectSuspect {
                continue;
            }
            let up_snap = &snapshots[&edge.upstream_id];
            // If this specific downstream link was already reviewed for the current upstream fingerprint
            // AND was not superseded by a deeper hop, check if acknowledged:
            let next_depth = depth + 1;
            let already_better = best_transitive_hop
                .get(&edge.downstream_id)
                .is_some_and(|&d| d <= next_depth);
            if link_statuses[idx] == SuspectStatus::TransitiveSuspect
                && link_hops[idx] <= next_depth
            {
                continue;
            }
            let acked_for_root = matching_review(&reviews, edge).is_some_and(|r| {
                r.verified_fingerprint
                    == format!("{}::{}", up_snap.fingerprint, root_id.short_name())
            });
            if acked_for_root {
                continue;
            }
            link_statuses[idx] = SuspectStatus::TransitiveSuspect;
            link_hops[idx] = next_depth;
            link_roots[idx] = Some(root_id.clone());
            let mut next_path = path.clone();
            next_path.push(format!(
                "{} ({})",
                edge.downstream_id.short_name(),
                edge.kind.label()
            ));
            link_paths[idx] = next_path.clone();

            if !already_better {
                best_transitive_hop.insert(edge.downstream_id.clone(), next_depth);
                queue.push_back((
                    edge.downstream_id.clone(),
                    root_id.clone(),
                    next_depth,
                    next_path,
                ));
            }
        }
    }

    // 3. Assemble final report
    let mut report = SuspectReport::default();
    for (idx, edge) in edges.into_iter().enumerate() {
        let status = link_statuses[idx];
        match status {
            SuspectStatus::DirectSuspect => report.direct_suspect_count += 1,
            SuspectStatus::TransitiveSuspect => report.transitive_suspect_count += 1,
            SuspectStatus::Unbaselined => report.unbaselined_count += 1,
            SuspectStatus::Clean => report.clean_count += 1,
        }
        if status.is_suspect() {
            let entry = report
                .impacted_elements
                .entry(edge.downstream_id.clone())
                .or_insert(status);
            if status.severity_rank() > entry.severity_rank() {
                *entry = status;
            }
        }
        let up_snap = &snapshots[&edge.upstream_id];
        let baseline_fp = baselines
            .get(&edge.upstream_id)
            .map(|b| b.fingerprint.clone());
        let rev = matching_review(&reviews, &edge).cloned();
        let path = if link_paths[idx].is_empty() {
            vec![
                edge.upstream_id.short_name().to_string(),
                format!(
                    "{} ({})",
                    edge.downstream_id.short_name(),
                    edge.kind.label()
                ),
            ]
        } else {
            link_paths[idx].clone()
        };
        let id = format!(
            "{}::{}->{}",
            edge.kind.label(),
            edge.upstream_id.as_str(),
            edge.downstream_id.as_str()
        );
        report.links.push(SuspectLinkItem {
            id,
            kind: edge.kind,
            upstream_id: edge.upstream_id.clone(),
            upstream_name: edge.upstream_id.short_name().to_string(),
            downstream_id: edge.downstream_id.clone(),
            downstream_name: edge.downstream_id.short_name().to_string(),
            status,
            hops: link_hops[idx],
            root_cause_id: link_roots[idx].clone(),
            propagation_path: path,
            baseline_fingerprint: baseline_fp,
            current_fingerprint: up_snap.fingerprint.clone(),
            diffs: direct_diffs[idx].clone(),
            last_review: rev,
            file: edge.file,
            span: edge.span,
        });
    }

    report
}

/// Returns the suspect severity for a single element (`DirectSuspect` / `TransitiveSuspect`), if impacted.
pub fn element_suspect_status(graph: &DefinitionGraph, id: &ElementId) -> Option<SuspectStatus> {
    if !graph
        .metadata_annotations
        .iter()
        .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
    {
        return None;
    }
    let report = analyze_suspect_links(graph);
    report.impacted_elements.get(id).copied()
}

/// Emits non-intrusive `DiagnosticSeverity::Warning` lint diagnostics (`rule = "suspect-link"`)
/// for every `DirectSuspect` or `TransitiveSuspect` link. Unbaselined workspaces emit 0 warnings.
pub fn run_suspect_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !graph
        .metadata_annotations
        .iter()
        .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
    {
        return Vec::new();
    }
    let report = analyze_suspect_links(graph);
    let mut diags = Vec::new();
    for link in &report.links {
        if !link.status.is_suspect() {
            continue;
        }
        let kind_note = if link.status == SuspectStatus::DirectSuspect {
            "Direct suspect link"
        } else {
            "Transitive suspect link"
        };
        let root_note = link
            .root_cause_id
            .as_ref()
            .map(|r| format!(" (root change: {})", r.short_name()))
            .unwrap_or_default();
        diags.push(DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: format!(
                "{kind_note}: {} [{}] -> `{}` may be outdated{root_note}",
                link.upstream_name,
                link.kind.label(),
                link.downstream_name,
            ),
            span: link.span.clone(),
            rule: Some("suspect-link".to_string()),
            is_lint: true,
            fixes: Vec::new(),
        });
    }
    diags
}

// ---------------------------------------------------------------------------
// Deterministic In-Source Edit Planners (@SuspectBaseline & @LinkReview)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct SpanEdit {
    start: usize,
    end: usize,
    replacement: String,
}

fn find_element_span(graph: &DefinitionGraph, id: &ElementId) -> Option<Span> {
    let resolved =
        resolve_existing_element_id(graph, None, id.as_str()).unwrap_or_else(|| id.clone());
    let mut cur = Some(resolved.as_str());
    while let Some(cand_str) = cur {
        let cand = ElementId::new(cand_str);
        if let Some(r) = graph.requirements.get(&cand) {
            return Some(r.span.clone());
        }
        if let Some(d) = graph.part_defs.get(&cand) {
            return Some(d.span.clone());
        }
        if let Some(p) = find_part_usage_by_id(graph, &cand) {
            return Some(p.span.clone());
        }
        if let Some(a) = find_action_by_id(graph, &cand) {
            return Some(a.span.clone());
        }
        if let Some(s) = find_state_by_id(graph, &cand) {
            return Some(s.span.clone());
        }
        if let Some(e) = graph.generic_elements.get(&cand) {
            return Some(e.span.clone());
        }
        cur = cand_str.rsplit_once("::").map(|(parent, _)| parent);
    }
    None
}

fn find_existing_annotation<'a>(
    anns: &'a [MetadataAnnotation],
    metaclass_tail: &str,
    target: &ElementId,
) -> Option<&'a MetadataAnnotation> {
    anns.iter().find(|a| {
        a.metaclass.rsplit("::").next() == Some(metaclass_tail)
            && (a.target == *target || a.target.short_name() == target.short_name())
    })
}

fn build_baseline_block(indent: &str, snap: &SemanticSnapshot, actor: &str, ts: &str) -> String {
    let esc_snap = escape_sysml_str(&snap.summary);
    let esc_actor = escape_sysml_str(actor);
    let esc_ts = escape_sysml_str(ts);
    format!(
        "{indent}@SuspectBaseline {{\n\
         {indent}    fingerprint = \"{}\";\n\
         {indent}    baselineSummary = \"{esc_snap}\";\n\
         {indent}    baselinedAt = \"{esc_ts}\";\n\
         {indent}    baselinedBy = \"{esc_actor}\";\n\
         {indent}}}",
        snap.fingerprint
    )
}

fn build_review_block(
    indent: &str,
    source: &str,
    kind: &str,
    fp: &str,
    reviewer: &str,
    ts: &str,
    rationale: &str,
) -> String {
    format!(
        "{indent}@LinkReview {{\n\
         {indent}    upstreamSource = \"{}\";\n\
         {indent}    linkKind = \"{}\";\n\
         {indent}    verifiedFingerprint = \"{}\";\n\
         {indent}    reviewer = \"{}\";\n\
         {indent}    reviewedAt = \"{}\";\n\
         {indent}    rationale = \"{}\";\n\
         {indent}}}",
        escape_sysml_str(source),
        escape_sysml_str(kind),
        escape_sysml_str(fp),
        escape_sysml_str(reviewer),
        escape_sysml_str(ts),
        escape_sysml_str(rationale),
    )
}

fn escape_sysml_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "'")
        .replace(['\n', '\r'], " ")
}

fn line_indent_at(src: &str, byte_offset: usize) -> String {
    let safe = byte_offset.min(src.len());
    let line_start = src[..safe].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..safe]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn plan_insert_inside_element(
    src: &str,
    elem_span: &Span,
    block_with_inner_indent: impl FnOnce(&str) -> String,
) -> Option<SpanEdit> {
    let start = elem_span.start.min(src.len());
    let end = elem_span.end.min(src.len());
    if start >= end {
        return None;
    }
    let slice = &src[start..end];
    let outer_indent = line_indent_at(src, start);
    let inner_indent = format!("{outer_indent}    ");
    let block = block_with_inner_indent(&inner_indent);

    // Prefer first top-level `{` or trailing `;` of this element declaration.
    if let Some(rel_brace) = slice.find('{') {
        let insert_pos = start + rel_brace + 1;
        return Some(SpanEdit {
            start: insert_pos,
            end: insert_pos,
            replacement: format!("\n{block}"),
        });
    }
    if let Some(rel_semi) = slice.rfind(';') {
        let semi_pos = start + rel_semi;
        return Some(SpanEdit {
            start: semi_pos,
            end: semi_pos + 1,
            replacement: format!(" {{\n{block}\n{outer_indent}}}"),
        });
    }
    None
}

fn ensure_package_import_edit(src: &str, file: &str, graph: &DefinitionGraph) -> Option<SpanEdit> {
    if src.contains("Traceability::SuspectLinks") {
        return None;
    }
    // Find first top-level package in this file
    let pkg = graph
        .packages
        .values()
        .filter(|p| p.span.file == file && !p.id.as_str().contains("::"))
        .min_by_key(|p| p.span.start)
        .or_else(|| {
            graph
                .packages
                .values()
                .filter(|p| p.span.file == file)
                .min_by_key(|p| p.span.start)
        })?;
    let start = pkg.span.start.min(src.len());
    let end = pkg.span.end.min(src.len());
    let brace_rel = src[start..end].find('{')?;
    let insert_pos = start + brace_rel + 1;
    let indent = format!("{}    ", line_indent_at(src, start));
    Some(SpanEdit {
        start: insert_pos,
        end: insert_pos,
        replacement: format!("\n{indent}private import Traceability::SuspectLinks::*;"),
    })
}

fn apply_span_edits(src: &str, mut edits: Vec<SpanEdit>) -> String {
    edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    let mut out = src.to_string();
    let mut last_start = usize::MAX;
    for e in edits {
        if e.end > out.len() || e.start > e.end || e.end > last_start {
            continue;
        }
        out.replace_range(e.start..e.end, &e.replacement);
        last_start = e.start;
    }
    out
}

/// Plans atomic `.sysml` file edits writing or refreshing `@SuspectBaseline` annotations on all
/// upstream elements participating in `Satisfy`, `Verify`, `Refine`, or `Derive` links.
pub fn plan_baseline_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    actor: &str,
    timestamp: &str,
) -> BTreeMap<String, String> {
    let edges = collect_trace_edges(graph);
    if edges.is_empty() {
        return BTreeMap::new();
    }
    let mut upstream_ids = BTreeSet::new();
    for e in &edges {
        upstream_ids.insert(e.upstream_id.clone());
    }

    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    for up_id in upstream_ids {
        let Some(elem_span) = find_element_span(graph, &up_id) else {
            continue;
        };
        let Some(src) = files.get(&elem_span.file) else {
            continue;
        };
        let snap = compute_element_snapshot(graph, &up_id);
        let edit = if let Some(existing) =
            find_existing_annotation(&graph.metadata_annotations, "SuspectBaseline", &up_id)
        {
            let start = existing.span.start.min(src.len());
            let end = existing.span.end.min(src.len());
            if start >= end {
                continue;
            }
            let indent = line_indent_at(src, start);
            let block = build_baseline_block(&indent, &snap, actor, timestamp);
            let trim_block = block.strip_prefix(&indent).unwrap_or(&block).to_string();
            SpanEdit {
                start,
                end,
                replacement: trim_block,
            }
        } else {
            let Some(ins) = plan_insert_inside_element(src, &elem_span, |inner| {
                build_baseline_block(inner, &snap, actor, timestamp)
            }) else {
                continue;
            };
            ins
        };
        per_file
            .entry(elem_span.file.clone())
            .or_default()
            .push(edit);
    }

    let mut result = BTreeMap::new();
    for (file, mut edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        if let Some(imp) = ensure_package_import_edit(src, &file, graph) {
            edits.push(imp);
        }
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}

/// Plans atomic `.sysml` file edits writing or updating `@LinkReview` annotations on the
/// downstream elements of the specified `link_ids`.
pub fn plan_acknowledge_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    link_ids: &[String],
    reviewer: &str,
    timestamp: &str,
    rationale: &str,
) -> BTreeMap<String, String> {
    let report = analyze_suspect_links(graph);
    let wanted: BTreeSet<&str> = link_ids.iter().map(String::as_str).collect();
    let reviews = extract_link_reviews(graph);

    struct ReviewInsertItem {
        upstream: String,
        kind: String,
        fp: String,
    }
    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    let mut grouped_inserts: BTreeMap<(String, usize, usize), Vec<ReviewInsertItem>> =
        BTreeMap::new();
    for link in &report.links {
        if !wanted.contains(link.id.as_str()) {
            continue;
        }
        let fp = match link.status {
            SuspectStatus::TransitiveSuspect => {
                if let Some(ref root) = link.root_cause_id {
                    if *root != link.upstream_id {
                        format!("{}::{}", link.current_fingerprint, root.short_name())
                    } else {
                        link.current_fingerprint.clone()
                    }
                } else {
                    link.current_fingerprint.clone()
                }
            }
            _ => link.current_fingerprint.clone(),
        };

        let existing = reviews.iter().find(|r| {
            let t_match = r.target == link.downstream_id
                || link
                    .downstream_id
                    .as_str()
                    .starts_with(&format!("{}::", r.target.as_str()));
            t_match
                && (r.source == link.upstream_id.as_str()
                    || r.source == link.upstream_name
                    || r.source.rsplit("::").next() == Some(link.upstream_name.as_str()))
                && r.kind.eq_ignore_ascii_case(link.kind.label())
        });

        let Some(elem_span) = find_element_span(graph, &link.downstream_id) else {
            continue;
        };
        let file = existing
            .map(|r| r.span.file.clone())
            .unwrap_or_else(|| elem_span.file.clone());
        let Some(src) = files.get(&file) else {
            continue;
        };

        if let Some(ex) = existing {
            let start = ex.span.start.min(src.len());
            let end = ex.span.end.min(src.len());
            if start >= end {
                continue;
            }
            let indent = line_indent_at(src, start);
            let block = build_review_block(
                &indent,
                &link.upstream_name,
                link.kind.label(),
                &fp,
                reviewer,
                timestamp,
                rationale,
            );
            let trimmed = block.strip_prefix(&indent).unwrap_or(&block).to_string();
            per_file.entry(file).or_default().push(SpanEdit {
                start,
                end,
                replacement: trimmed,
            });
        } else {
            grouped_inserts
                .entry((file, elem_span.start, elem_span.end))
                .or_default()
                .push(ReviewInsertItem {
                    upstream: link.upstream_name.clone(),
                    kind: link.kind.label().to_string(),
                    fp,
                });
        }
    }

    for ((file, start, end), items) in grouped_inserts {
        let Some(src) = files.get(&file) else {
            continue;
        };
        let span = Span::new(file.clone(), start, end);
        if let Some(ins) = plan_insert_inside_element(src, &span, |inner| {
            items
                .iter()
                .map(|item| {
                    build_review_block(
                        inner,
                        &item.upstream,
                        &item.kind,
                        &item.fp,
                        reviewer,
                        timestamp,
                        rationale,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }) {
            per_file.entry(file).or_default().push(ins);
        }
    }

    let mut result = BTreeMap::new();
    for (file, mut edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        if let Some(imp) = ensure_package_import_edit(src, &file, graph) {
            edits.push(imp);
        }
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}

/// Plans atomic `.sysml` edits removing `@LinkReview` annotations for `link_ids` (re-flagging for review).
pub fn plan_reflag_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    link_ids: &[String],
) -> BTreeMap<String, String> {
    let report = analyze_suspect_links(graph);
    let wanted: BTreeSet<&str> = link_ids.iter().map(String::as_str).collect();
    let reviews = extract_link_reviews(graph);

    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    for link in &report.links {
        if !wanted.contains(link.id.as_str()) {
            continue;
        }
        let Some(ex) = reviews.iter().find(|r| {
            r.target == link.downstream_id
                && (r.source == link.upstream_id.as_str()
                    || r.source == link.upstream_name
                    || r.source.rsplit("::").next() == Some(link.upstream_name.as_str()))
                && r.kind.eq_ignore_ascii_case(link.kind.label())
        }) else {
            continue;
        };
        let Some(src) = files.get(&ex.span.file) else {
            continue;
        };
        let mut start = ex.span.start.min(src.len());
        let end = ex.span.end.min(src.len());
        if start >= end {
            continue;
        }
        // Extend backward over leading spaces on the same line + preceding newline cleanly.
        let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
        if src[line_start..start]
            .chars()
            .all(|c| c == ' ' || c == '\t')
        {
            start = if line_start > 0 { line_start - 1 } else { 0 };
        }
        per_file
            .entry(ex.span.file.clone())
            .or_default()
            .push(SpanEdit {
                start,
                end,
                replacement: String::new(),
            });
    }

    let mut result = BTreeMap::new();
    for (file, edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}

/// Formats the Suspect Links report as RFC 4180 CSV.
pub fn format_suspect_csv(report: &SuspectReport) -> String {
    let mut out = String::from(
        "LinkId,Kind,Upstream,Downstream,Status,Hops,RootCause,PropagationPath,BaselineFp,CurrentFp,DiffSummary,Reviewer\n",
    );
    for l in &report.links {
        let diff_txt: Vec<String> = l
            .diffs
            .iter()
            .map(|d| format!("{}: '{}' -> '{}'", d.field, d.before, d.after))
            .collect();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&l.id),
            csv_escape(l.kind.label()),
            csv_escape(&l.upstream_name),
            csv_escape(&l.downstream_name),
            csv_escape(l.status.label()),
            l.hops,
            csv_escape(
                l.root_cause_id
                    .as_ref()
                    .map(|r| r.short_name())
                    .unwrap_or("")
            ),
            csv_escape(&l.propagation_path.join(" -> ")),
            csv_escape(l.baseline_fingerprint.as_deref().unwrap_or("")),
            csv_escape(&l.current_fingerprint),
            csv_escape(&diff_txt.join("; ")),
            csv_escape(
                l.last_review
                    .as_ref()
                    .map(|r| r.reviewer.as_str())
                    .unwrap_or("")
            ),
        ));
    }
    out
}

/// Formats the Suspect Links report as GitHub-flavored Markdown.
pub fn format_suspect_markdown(report: &SuspectReport) -> String {
    let mut out = format!(
        "### Suspect Links Report\n\n\
         - **Direct Suspect:** {}\n\
         - **Transitive Suspect:** {}\n\
         - **Clean:** {}\n\
         - **Unbaselined:** {}\n\n\
         | Kind | Upstream | Downstream | Status | Hops | Path | Semantic Diff |\n\
         |---|---|---|---|---|---|---|\n",
        report.direct_suspect_count,
        report.transitive_suspect_count,
        report.clean_count,
        report.unbaselined_count,
    );
    for l in &report.links {
        let diffs = if l.diffs.is_empty() {
            "—".to_string()
        } else {
            l.diffs
                .iter()
                .map(|d| format!("{}: `{}` -> `{}`", d.field, d.before, d.after))
                .collect::<Vec<_>>()
                .join("<br>")
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            l.kind.label(),
            l.upstream_name.replace('|', "\\|"),
            l.downstream_name.replace('|', "\\|"),
            l.status.label(),
            l.hops,
            l.propagation_path.join(" -> ").replace('|', "\\|"),
            diffs.replace('|', "\\|"),
        ));
    }
    out
}

fn csv_escape(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_string()
    }
}

/// Returns a deterministic UTC ISO-8601 timestamp string (`YYYY-MM-DDTHH:MM:SSZ`) without extra deps.
pub fn utc_timestamp_now() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        let hh = sod / 3600;
        let mm = (sod % 3600) / 60;
        let ss = sod % 60;
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
    }
    #[cfg(target_arch = "wasm32")]
    {
        "wasm-session".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

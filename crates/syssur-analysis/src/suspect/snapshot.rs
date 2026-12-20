use super::*;

/// Pure-Rust SHA-256 returning `"sha256:<16hex>"` over normalized semantic fields.
pub(crate) fn sha256_short_hex(input: &[u8]) -> String {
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

pub(crate) fn normalize_ws(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn encode_snapshot_summary(fields: &BTreeMap<String, String>) -> String {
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

pub(crate) fn decode_snapshot_summary(raw: &str) -> BTreeMap<String, String> {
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

pub(crate) fn find_part_usage_by_id<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
) -> Option<&'a PartUsage> {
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

pub(crate) fn find_part_in_slice<'a>(
    parts: &'a [PartUsage],
    id: &ElementId,
) -> Option<&'a PartUsage> {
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

pub(crate) fn find_action_by_id<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
) -> Option<&'a ActionNode> {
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

pub(crate) fn find_action_in_slice<'a>(
    nodes: &'a [ActionNode],
    id: &ElementId,
) -> Option<&'a ActionNode> {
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

pub(crate) fn find_state_by_id<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
) -> Option<&'a StateNode> {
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

pub(crate) fn find_state_in_slice<'a>(
    nodes: &'a [StateNode],
    id: &ElementId,
) -> Option<&'a StateNode> {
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

pub(crate) fn resolve_existing_element_id(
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

pub(crate) fn has_known_element(graph: &DefinitionGraph, id: &ElementId) -> bool {
    graph.requirements.contains_key(id)
        || graph.part_defs.contains_key(id)
        || find_part_usage_by_id(graph, id).is_some()
        || find_action_by_id(graph, id).is_some()
        || find_state_by_id(graph, id).is_some()
        || graph.generic_elements.contains_key(id)
}

use super::*;

#[derive(Clone, Debug)]
pub(crate) struct ArchNode {
    pub(super) id: ElementId,
    pub(super) name: String,
    pub(super) type_def: Option<ElementId>,
    pub(super) parent: Option<ElementId>,
    pub(super) children: Vec<ElementId>,
    pub(super) ports: BTreeMap<String, syssur_model::PortUsage>,
    pub(super) asil: Option<AsilLevel>,
}

#[derive(Clone, Debug)]
pub(crate) struct ArchEdge {
    pub(super) from_node: ElementId,
    pub(super) to_node: ElementId,
    pub(super) source_path: String,
    pub(super) target_path: String,
    pub(super) edge_id: ElementId,
}

#[derive(Clone, Debug)]
pub(crate) struct FfiJustification {
    pub(super) target_id: ElementId,
    pub(super) between_a: Option<String>,
    pub(super) between_b: Option<String>,
    pub(super) mechanism: Option<String>,
}

pub(crate) struct ArchIndex {
    pub(super) nodes: BTreeMap<ElementId, ArchNode>,
    pub(super) part_defs: BTreeMap<ElementId, PartDef>,
    pub(super) edges: Vec<ArchEdge>,
    pub(super) ffi_notes: Vec<FfiJustification>,
}

impl ArchIndex {
    pub(super) fn build(graph: &DefinitionGraph) -> Self {
        let mut nodes: BTreeMap<ElementId, ArchNode> = BTreeMap::new();
        let part_defs = graph.part_defs.clone();

        for pdef in part_defs.values() {
            let asil = element_asil(graph, &pdef.id, None, &pdef.attribute_usages);
            let mut ports = BTreeMap::new();
            for p in &pdef.ports {
                ports.insert(p.name.to_ascii_lowercase(), p.clone());
            }
            nodes.insert(
                pdef.id.clone(),
                ArchNode {
                    id: pdef.id.clone(),
                    name: pdef.name.clone(),
                    type_def: None,
                    parent: None,
                    children: pdef.parts.iter().map(|c| c.id.clone()).collect(),
                    ports,
                    asil,
                },
            );
            for child in &pdef.parts {
                insert_part_usage(graph, &part_defs, &mut nodes, child, Some(&pdef.id));
            }
        }

        for top in graph.top_level_parts.values() {
            if !nodes.contains_key(&top.id) {
                insert_part_usage(graph, &part_defs, &mut nodes, top, None);
            }
        }

        let mut index = Self {
            nodes,
            part_defs,
            edges: Vec::new(),
            ffi_notes: Self::collect_ffi_notes(graph),
        };

        for conn in &graph.connections {
            if let Some(edge) = index.build_edge(conn) {
                index.edges.push(edge);
            }
        }

        index
    }

    pub(super) fn has_node(&self, id: &ElementId) -> bool {
        self.nodes.contains_key(id)
    }

    fn collect_ffi_notes(graph: &DefinitionGraph) -> Vec<FfiJustification> {
        let mut notes = Vec::new();
        for ann in &graph.metadata_annotations {
            let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
            if !short.eq_ignore_ascii_case("FreedomFromInterference") {
                continue;
            }
            let between_a = ann
                .properties
                .get("betweenA")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            let between_b = ann
                .properties
                .get("betweenB")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            let mechanism = ann
                .properties
                .get("mechanism")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            notes.push(FfiJustification {
                target_id: ann.target.clone(),
                between_a,
                between_b,
                mechanism,
            });
        }
        notes
    }

    fn build_edge(&self, conn: &ConnectionEdge) -> Option<ArchEdge> {
        let (src_node_id, src_port_name) =
            self.resolve_endpoint(&conn.owner_scope, &conn.source_path)?;
        let (dst_node_id, dst_port_name) =
            self.resolve_endpoint(&conn.owner_scope, &conn.target_path)?;

        let src_inward = src_port_name
            .as_deref()
            .and_then(|p| self.port_is_inward(&src_node_id, p))
            .unwrap_or(false);
        let dst_inward = dst_port_name
            .as_deref()
            .and_then(|p| self.port_is_inward(&dst_node_id, p))
            .unwrap_or(false);

        let (from_node, to_node) = if src_inward && !dst_inward {
            (dst_node_id, src_node_id)
        } else {
            (src_node_id, dst_node_id)
        };

        Some(ArchEdge {
            from_node,
            to_node,
            source_path: conn.source_path.clone(),
            target_path: conn.target_path.clone(),
            edge_id: conn.id.clone(),
        })
    }

    fn port_is_inward(&self, node_id: &ElementId, port_name: &str) -> Option<bool> {
        let node = self.nodes.get(node_id)?;
        let key = port_name.to_ascii_lowercase();
        if let Some(p) = node.ports.get(&key) {
            return Some(p.is_conjugated || p.direction == PortDirection::In);
        }
        if let Some(td) = &node.type_def {
            if let Some(pdef) = self.part_defs.get(td) {
                if let Some(p) = pdef
                    .ports
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(port_name))
                {
                    return Some(p.is_conjugated || p.direction == PortDirection::In);
                }
            }
        }
        None
    }

    fn resolve_endpoint(
        &self,
        owner: &ElementId,
        path: &str,
    ) -> Option<(ElementId, Option<String>)> {
        let segs: Vec<&str> = path
            .split('.')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if segs.is_empty() {
            return None;
        }
        if segs.len() == 1 {
            if let Some(n) = self.resolve_part_ref(segs[0], Some(owner)) {
                return Some((n, None));
            }
            return Some((owner.clone(), Some(segs[0].to_string())));
        }

        let port_name = segs.last().copied().map(ToString::to_string);
        let mut cur = self.resolve_part_ref(segs[0], Some(owner))?;
        for seg in &segs[1..segs.len() - 1] {
            if let Some(child) = self.find_direct_child(&cur, seg) {
                cur = child;
            }
        }
        Some((cur, port_name))
    }

    fn find_direct_child(&self, parent: &ElementId, name: &str) -> Option<ElementId> {
        let node = self.nodes.get(parent)?;
        for cid in &node.children {
            if self
                .nodes
                .get(cid)
                .is_some_and(|c| c.name.eq_ignore_ascii_case(name))
            {
                return Some(cid.clone());
            }
        }
        None
    }

    fn resolve_part_ref(&self, query: &str, scope_hint: Option<&ElementId>) -> Option<ElementId> {
        let cleaned = clean_value_token(query);
        if cleaned.is_empty() {
            return None;
        }
        let direct_id = ElementId::new(&cleaned);
        if self.nodes.contains_key(&direct_id) {
            return Some(direct_id);
        }

        let short = cleaned.rsplit("::").next().unwrap_or(&cleaned);
        let dot_tail = short.rsplit('.').next().unwrap_or(short);

        // 1. Prefer node scoped under hint's parent or matching hint.
        if let Some(hint) = scope_hint {
            let hint_parent = self.nodes.get(hint).and_then(|n| n.parent.as_ref());
            for node in self.nodes.values() {
                if node.type_def.is_some()
                    && (node.name.eq_ignore_ascii_case(dot_tail)
                        || node.name.eq_ignore_ascii_case(short))
                    && (node.parent.as_ref() == Some(hint)
                        || (hint_parent.is_some() && node.parent.as_ref() == hint_parent))
                {
                    return Some(node.id.clone());
                }
            }
        }

        // 2. Match any PartUsage by name.
        if let Some(node) = self.nodes.values().find(|n| {
            n.type_def.is_some()
                && (n.name.eq_ignore_ascii_case(dot_tail) || n.name.eq_ignore_ascii_case(short))
        }) {
            return Some(node.id.clone());
        }

        // 3. Match a PartUsage typed by `PartDef` matching `query` (e.g. "RadarChannel" -> `radar`).
        if let Some(node) = self.nodes.values().find(|n| {
            n.type_def.as_ref().is_some_and(|td| {
                td.as_str() == cleaned || td.short_name().eq_ignore_ascii_case(short)
            })
        }) {
            return Some(node.id.clone());
        }

        // 4. Match a PartDef directly.
        self.nodes
            .values()
            .find(|n| n.name.eq_ignore_ascii_case(short) || n.id.as_str() == cleaned)
            .map(|n| n.id.clone())
    }

    fn collect_subtree(&self, root: &ElementId) -> BTreeSet<ElementId> {
        let mut set = BTreeSet::new();
        let mut stack = vec![root.clone()];
        while let Some(cur) = stack.pop() {
            if !set.insert(cur.clone()) {
                continue;
            }
            if let Some(node) = self.nodes.get(&cur) {
                for cid in &node.children {
                    stack.push(cid.clone());
                }
            }
        }
        set
    }

    fn ancestors_of(&self, node_id: &ElementId) -> BTreeSet<ElementId> {
        let mut set = BTreeSet::new();
        let mut cur = self.nodes.get(node_id).and_then(|n| n.parent.clone());
        while let Some(p) = cur {
            if !set.insert(p.clone()) {
                break;
            }
            cur = self.nodes.get(&p).and_then(|n| n.parent.clone());
        }
        set
    }

    fn has_ffi_for_pair(&self, a: &ElementId, b: &ElementId) -> Option<String> {
        let an = self
            .nodes
            .get(a)
            .map(|n| n.name.as_str())
            .unwrap_or(a.short_name());
        let bn = self
            .nodes
            .get(b)
            .map(|n| n.name.as_str())
            .unwrap_or(b.short_name());
        let matches_endpoint = |spec: &str, id: &ElementId, name: &str| -> bool {
            let s = clean_value_token(spec);
            s == id.as_str()
                || s.eq_ignore_ascii_case(name)
                || s.rsplit("::")
                    .next()
                    .is_some_and(|t| t.eq_ignore_ascii_case(name))
        };
        for note in &self.ffi_notes {
            let mech = note
                .mechanism
                .clone()
                .unwrap_or_else(|| "FFI partition".to_string());
            if let (Some(ba), Some(bb)) = (&note.between_a, &note.between_b) {
                let forward = matches_endpoint(ba, a, an) && matches_endpoint(bb, b, bn);
                let reverse = matches_endpoint(ba, b, bn) && matches_endpoint(bb, a, an);
                if forward || reverse {
                    return Some(mech);
                }
            }
            if note.between_a.is_none()
                && note.between_b.is_none()
                && (note.target_id == *a || note.target_id == *b)
            {
                return Some(mech);
            }
        }
        None
    }

    fn has_ffi_for_resource(&self, res: &ElementId, branches: &[&ElementId]) -> Option<String> {
        for note in &self.ffi_notes {
            let mech = note
                .mechanism
                .clone()
                .unwrap_or_else(|| "FFI partition".to_string());
            if note.target_id == *res && note.between_a.is_none() && note.between_b.is_none() {
                return Some(mech);
            }
        }
        if branches
            .iter()
            .all(|b| self.has_ffi_for_pair(res, b).is_some())
        {
            return self.has_ffi_for_pair(res, branches[0]);
        }
        None
    }

    pub(super) fn check_independence(
        &self,
        graph: &DefinitionGraph,
        original_asil: AsilLevel,
        branches: &[AsilBranchInfo],
        declared_independent: bool,
        scope_hint: Option<&ElementId>,
    ) -> StructuralIndependenceReport {
        let mut findings = Vec::new();
        let mut ffi_justifications = Vec::new();

        if !declared_independent {
            findings.push(
                "Decomposition explicitly declares independent = false (FFI violated)".to_string(),
            );
        }

        let mut resolved_branches: Vec<(usize, Vec<ElementId>, BTreeSet<ElementId>)> = Vec::new();
        let mut elements_resolved = Vec::new();
        let any_elem_specified = branches.iter().any(|b| b.allocated_element.is_some());

        for (idx, br) in branches.iter().enumerate() {
            if let Some(raw) = &br.allocated_element {
                let mut branch_ids = Vec::new();
                let mut branch_sub = BTreeSet::new();
                let mut names = Vec::new();
                for part_tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some(node_id) = self.resolve_part_ref(part_tok, scope_hint) {
                        branch_sub.extend(self.collect_subtree(&node_id));
                        names.push(node_id.short_name().to_string());
                        branch_ids.push(node_id);
                    } else {
                        names.push(format!("{part_tok} (unresolved)"));
                        findings.push(format!(
                            "Branch `{}` references unknown architectural element `{part_tok}`",
                            br.label
                        ));
                    }
                }
                if !names.is_empty() {
                    elements_resolved.push(format!("{}: {}", br.label, names.join(", ")));
                }
                if !branch_ids.is_empty() {
                    resolved_branches.push((idx, branch_ids, branch_sub));
                }
            }
        }

        if any_elem_specified && resolved_branches.len() < branches.len() && findings.is_empty() {
            findings.push(
                "Not all branches specify an allocated element for FFI verification".to_string(),
            );
        }

        if !any_elem_specified && declared_independent {
            ffi_justifications.push(
                "No architectural elements allocated (elementA/elementB omitted); FFI accepted as declared".to_string(),
            );
        }

        // Pairwise separation + direct edge checks.
        for i in 0..resolved_branches.len() {
            for j in (i + 1)..resolved_branches.len() {
                let (idx_a, ref ids_a, ref sub_a) = resolved_branches[i];
                let (idx_b, ref ids_b, ref sub_b) = resolved_branches[j];
                let lbl_a = &branches[idx_a].label;
                let lbl_b = &branches[idx_b].label;

                let mut separated = true;
                for id_a in ids_a {
                    for id_b in ids_b {
                        if id_a == id_b || sub_a.contains(id_b) || sub_b.contains(id_a) {
                            findings.push(format!(
                                "Branch `{lbl_a}` (`{}`) and branch `{lbl_b}` (`{}`) are not structurally separated (same or nested element)",
                                id_a.short_name(),
                                id_b.short_name()
                            ));
                            separated = false;
                        }
                    }
                }
                if !separated {
                    continue;
                }

                for edge in &self.edges {
                    let a_to_b = sub_a.contains(&edge.from_node) && sub_b.contains(&edge.to_node);
                    let b_to_a = sub_b.contains(&edge.from_node) && sub_a.contains(&edge.to_node);
                    if a_to_b || b_to_a {
                        let edge_justified = self
                            .ffi_notes
                            .iter()
                            .find(|n| n.target_id == edge.edge_id)
                            .and_then(|n| n.mechanism.clone())
                            .or_else(|| {
                                ids_a.iter().find_map(|id_a| {
                                    ids_b
                                        .iter()
                                        .find_map(|id_b| self.has_ffi_for_pair(id_a, id_b))
                                })
                            });
                        if let Some(mech) = edge_justified {
                            ffi_justifications.push(format!(
                                "Direct connection `{} -> {}` justified by @FreedomFromInterference ({mech})",
                                edge.source_path, edge.target_path
                            ));
                        } else {
                            findings.push(format!(
                                "Unisolated direct connection `{} -> {}` couples `{}` and `{}`",
                                edge.source_path,
                                edge.target_path,
                                edge.from_node.short_name(),
                                edge.to_node.short_name()
                            ));
                        }
                    }
                }
            }
        }

        // Shared upstream resource (CCF) vs qualified downstream voter check.
        if resolved_branches.len() >= 2 {
            let mut common_ancestors = self.ancestors_of(&resolved_branches[0].1[0]);
            for (_, ids, _) in &resolved_branches {
                for id in ids {
                    let anc = self.ancestors_of(id);
                    common_ancestors.retain(|a| anc.contains(a));
                }
            }
            let branch_union: BTreeSet<ElementId> = resolved_branches
                .iter()
                .flat_map(|(_, _, sub)| sub.iter().cloned())
                .collect();

            let mut external_nodes: BTreeSet<ElementId> = BTreeSet::new();
            for edge in &self.edges {
                if branch_union.contains(&edge.from_node) && !branch_union.contains(&edge.to_node) {
                    external_nodes.insert(edge.to_node.clone());
                }
                if branch_union.contains(&edge.to_node) && !branch_union.contains(&edge.from_node) {
                    external_nodes.insert(edge.from_node.clone());
                }
            }

            for ext_id in external_nodes {
                if common_ancestors.contains(&ext_id) {
                    continue;
                }
                let mut upstream_to: Vec<usize> = Vec::new();
                let mut downstream_from: Vec<usize> = Vec::new();
                for (b_pos, (_, _, sub)) in resolved_branches.iter().enumerate() {
                    if self
                        .edges
                        .iter()
                        .any(|e| e.from_node == ext_id && sub.contains(&e.to_node))
                    {
                        upstream_to.push(b_pos);
                    }
                    if self
                        .edges
                        .iter()
                        .any(|e| e.to_node == ext_id && sub.contains(&e.from_node))
                    {
                        downstream_from.push(b_pos);
                    }
                }

                let ext_name = self
                    .nodes
                    .get(&ext_id)
                    .map(|n| n.name.as_str())
                    .unwrap_or(ext_id.short_name());
                let touched_ids: Vec<&ElementId> = resolved_branches
                    .iter()
                    .flat_map(|(_, ids, _)| ids.iter())
                    .collect();
                let ext_asil = self
                    .nodes
                    .get(&ext_id)
                    .and_then(|n| n.asil)
                    .or_else(|| asil_from_annotations(graph, &ext_id));

                if upstream_to.len() >= 2 {
                    if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Shared upstream `{ext_name}` justified by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        findings.push(format!(
                            "Common Cause Failure (CCF): shared upstream `{ext_name}` feeds {} independent branches without @FreedomFromInterference",
                            upstream_to.len()
                        ));
                    }
                } else if downstream_from.len() >= 2 {
                    if ext_asil.is_some_and(|a| a.rank() >= original_asil.rank()) {
                        ffi_justifications.push(format!(
                            "Downstream `{ext_name}` qualified at {} >= {}",
                            ext_asil.unwrap().short_label(),
                            original_asil.short_label()
                        ));
                    } else if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Downstream `{ext_name}` isolated by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        let got = ext_asil
                            .map(AsilLevel::short_label)
                            .unwrap_or("unassigned ASIL");
                        findings.push(format!(
                            "Downstream merging element `{ext_name}` ({got}) is below required {}",
                            original_asil.short_label()
                        ));
                    }
                } else if upstream_to.len() + downstream_from.len() >= 2 {
                    if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Shared interface `{ext_name}` justified by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        findings.push(format!(
                            "Shared element `{ext_name}` couples multiple decomposed branches without @FreedomFromInterference"
                        ));
                    }
                }
            }
        }

        let verified = findings.is_empty();
        StructuralIndependenceReport {
            declared_independent,
            verified,
            elements_resolved,
            findings,
            ffi_justifications,
        }
    }
}

pub(crate) fn resolve_part_def<'a>(
    part_defs: &'a BTreeMap<ElementId, PartDef>,
    td: &ElementId,
) -> Option<&'a PartDef> {
    part_defs.get(td).or_else(|| {
        let short = td.short_name();
        part_defs
            .values()
            .find(|d| d.id.as_str() == td.as_str() || d.name.eq_ignore_ascii_case(short))
    })
}

pub(crate) fn insert_part_usage(
    graph: &DefinitionGraph,
    part_defs: &BTreeMap<ElementId, PartDef>,
    nodes: &mut BTreeMap<ElementId, ArchNode>,
    usage: &PartUsage,
    parent: Option<&ElementId>,
) {
    let resolved_def = usage
        .type_def
        .as_ref()
        .and_then(|td| resolve_part_def(part_defs, td));
    let resolved_def_id = resolved_def.map(|d| &d.id).or(usage.type_def.as_ref());
    let type_attrs = resolved_def.map(|d| d.attribute_usages.as_slice());
    let asil = element_asil(graph, &usage.id, resolved_def_id, &usage.attributes).or_else(|| {
        type_attrs
            .and_then(|attrs| resolved_def_id.and_then(|td| element_asil(graph, td, None, attrs)))
    });

    let mut ports = BTreeMap::new();
    for p in &usage.ports {
        ports.insert(p.name.to_ascii_lowercase(), p.clone());
    }
    if let Some(pdef) = resolved_def {
        for p in &pdef.ports {
            ports
                .entry(p.name.to_ascii_lowercase())
                .or_insert_with(|| p.clone());
        }
    }

    let mut children: Vec<ElementId> = usage.nested_parts.iter().map(|c| c.id.clone()).collect();
    if children.is_empty() {
        if let Some(pdef) = resolved_def {
            children = pdef.parts.iter().map(|c| c.id.clone()).collect();
        }
    }

    nodes.insert(
        usage.id.clone(),
        ArchNode {
            id: usage.id.clone(),
            name: usage.name.clone(),
            type_def: resolved_def_id.cloned(),
            parent: parent.cloned(),
            children,
            ports,
            asil,
        },
    );

    for child in &usage.nested_parts {
        insert_part_usage(graph, part_defs, nodes, child, Some(&usage.id));
    }
}

pub(crate) fn element_asil(
    graph: &DefinitionGraph,
    elem_id: &ElementId,
    type_def: Option<&ElementId>,
    attrs: &[syssur_model::AttributeUsage],
) -> Option<AsilLevel> {
    if let Some(lvl) = asil_from_annotations(graph, elem_id) {
        return Some(lvl);
    }
    for attr in attrs {
        let key = attr.name.trim().trim_start_matches(":>>").trim();
        if key.eq_ignore_ascii_case("asil") {
            if let Some(val) = attr.value_expr.as_deref() {
                if let Some(lvl) = AsilLevel::parse_str(val) {
                    return Some(lvl);
                }
            }
        }
    }
    type_def.and_then(|td| asil_from_annotations(graph, td))
}

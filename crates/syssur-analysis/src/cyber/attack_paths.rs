use super::*;

/// Derives MITRE CWE Attack Trees and discovers multi-hop architectural attack paths.
pub fn generate_attack_paths(graph: &DefinitionGraph) -> AttackPathReport {
    let tara = generate_tara(graph);
    let controls = collect_controls(graph);
    let mut trees = Vec::new();
    let mut seq = 0usize;

    // 1. Collect `@AttackVector` annotations keyed by parent element.
    let mut vectors_by_parent: BTreeMap<String, Vec<AttackTreeNode>> = BTreeMap::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AttackVector") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let cwe = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());
        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feas = ap.map(FeasibilityLevel::from_potential);
        let mitigated_by = kv
            .get("mitigatedby")
            .cloned()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                cwe.as_deref().and_then(|cw| {
                    controls
                        .iter()
                        .find(|c| c.mitigated_cwe.as_deref() == Some(cw))
                        .map(|c| c.mechanism.clone())
                })
            });
        let desc = kv
            .get("description")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());

        seq += 1;
        let step_node = AttackTreeNode {
            id: format!("STEP_{seq}"),
            label: desc,
            kind: AttackTreeNodeKind::Step,
            element_id: Some(ann.target.clone()),
            cwe_id: cwe,
            attack_potential: ap,
            feasibility: feas,
            mitigated_by,
            children: Vec::new(),
        };
        let parent_key = ann.target.short_name().to_ascii_lowercase();
        vectors_by_parent
            .entry(parent_key)
            .or_default()
            .push(step_node);
    }

    // 2. Discover multi-hop paths across `ConnectionEdge`s from entry points to critical assets.
    let multi_hop_paths = discover_multi_hop_paths(graph, &tara, &controls, &vectors_by_parent);

    // 3. Build an `AttackTree` per non-inferred (or critical) threat scenario.
    for th in &tara.threats {
        let mut children = Vec::new();

        // Include explicit `#attackPath` elements referencing this threat.
        for elem in graph.generic_elements.values() {
            let is_ap = elem
                .type_ref
                .as_ref()
                .is_some_and(|t| t.short_name().eq_ignore_ascii_case("AttackPath"))
                || has_ann(graph, &elem.id, "attackPath")
                || elem
                    .custom_keywords
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case("attackPath"));
            if !is_ap {
                continue;
            }
            let kv = elem_member_kv(elem);
            let matches_th = kv.get("targetthreat").is_some_and(|tt| {
                let c = tt.rsplit("::").next().unwrap_or(tt);
                th.name.eq_ignore_ascii_case(c)
                    || th.name.contains(c)
                    || th.id.eq_ignore_ascii_case(c)
            });
            if !matches_th {
                continue;
            }
            let gate = if kv.get("gate").is_some_and(|g| {
                g.rsplit("::")
                    .next()
                    .unwrap_or(g)
                    .eq_ignore_ascii_case("AND")
            }) {
                AttackTreeGateKind::And
            } else {
                AttackTreeGateKind::Or
            };
            let cwe = kv
                .get("cweid")
                .map(|s| format_cwe(s))
                .or_else(|| th.cwe_id.clone());
            let mit = kv.get("mitigatedby").cloned();
            let mut ap_steps = vectors_by_parent
                .get(&elem.name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            if ap_steps.is_empty() {
                seq += 1;
                ap_steps.push(AttackTreeNode {
                    id: format!("STEP_{seq}"),
                    label: kv
                        .get("stepssummary")
                        .cloned()
                        .unwrap_or_else(|| elem.name.clone()),
                    kind: AttackTreeNodeKind::Step,
                    element_id: Some(elem.id.clone()),
                    cwe_id: cwe.clone(),
                    attack_potential: th.attack_potential,
                    feasibility: Some(th.feasibility),
                    mitigated_by: mit.clone().or_else(|| th.controls.first().cloned()),
                    children: Vec::new(),
                });
            }
            if ap_steps.len() == 1 {
                children.push(ap_steps.remove(0));
            } else {
                seq += 1;
                children.push(AttackTreeNode {
                    id: format!("AGATE_{seq}"),
                    label: format!("{} ({})", elem.name, gate.label()),
                    kind: AttackTreeNodeKind::Gate(gate),
                    element_id: Some(elem.id.clone()),
                    cwe_id: cwe,
                    attack_potential: None,
                    feasibility: None,
                    mitigated_by: mit,
                    children: ap_steps,
                });
            }
        }

        // Attach multi-hop architectural paths targeting this asset as `AND` chains.
        for path in &multi_hop_paths {
            if !path.target_asset.eq_ignore_ascii_case(&th.target_asset) {
                continue;
            }
            seq += 1;
            let hop_nodes: Vec<AttackTreeNode> = path
                .hops
                .iter()
                .enumerate()
                .map(|(hi, hop)| {
                    seq += 1;
                    let cwe = path
                        .cwe_hints
                        .get(hi)
                        .cloned()
                        .or_else(|| th.cwe_id.clone());
                    let mit = controls
                        .iter()
                        .find(|c| {
                            c.target_elem
                                .as_ref()
                                .is_some_and(|e| e.short_name().eq_ignore_ascii_case(hop))
                        })
                        .map(|c| c.mechanism.clone());
                    AttackTreeNode {
                        id: format!("HOP_{seq}"),
                        label: format!("Compromise {hop}"),
                        kind: AttackTreeNodeKind::Step,
                        element_id: Some(ElementId::new(hop)),
                        cwe_id: cwe,
                        attack_potential: Some(
                            path.estimated_feasibility.default_potential()
                                / (path.hops.len().max(1) as u8),
                        ),
                        feasibility: Some(path.estimated_feasibility),
                        mitigated_by: mit,
                        children: Vec::new(),
                    }
                })
                .collect();
            children.push(AttackTreeNode {
                id: format!("PATH_{seq}"),
                label: format!("{} -> {} (AND)", path.entry_asset, path.target_asset),
                kind: AttackTreeNodeKind::Gate(AttackTreeGateKind::And),
                element_id: None,
                cwe_id: path.cwe_hints.first().cloned(),
                attack_potential: None,
                feasibility: Some(path.estimated_feasibility),
                mitigated_by: (!path.mitigated_by.is_empty()).then(|| path.mitigated_by.join(", ")),
                children: hop_nodes,
            });
        }

        // Attach `@AttackVector` annotations targeting this threat's asset directly.
        if let Some(asset_steps) = vectors_by_parent.get(&th.target_asset.to_ascii_lowercase()) {
            children.extend(asset_steps.clone());
        }

        if children.is_empty() {
            seq += 1;
            children.push(AttackTreeNode {
                id: format!("STEP_{seq}"),
                label: format!("Exploit {} on {}", th.stride.label(), th.target_asset),
                kind: AttackTreeNodeKind::Step,
                element_id: Some(th.element_id.clone()),
                cwe_id: th
                    .cwe_id
                    .clone()
                    .or_else(|| Some(th.stride.default_cwe().to_string())),
                attack_potential: th.attack_potential,
                feasibility: Some(th.feasibility),
                mitigated_by: th.controls.first().cloned(),
                children: Vec::new(),
            });
        }

        seq += 1;
        let top_gate =
            if children.len() == 1 && matches!(children[0].kind, AttackTreeNodeKind::Gate(_)) {
                let mut single = children.remove(0);
                single.kind = AttackTreeNodeKind::Goal;
                single.label = th.name.clone();
                single.element_id = Some(th.element_id.clone());
                single
            } else {
                seq += 1;
                let or_gate = AttackTreeNode {
                    id: format!("AGATE_{seq}"),
                    label: "OR".to_string(),
                    kind: AttackTreeNodeKind::Gate(AttackTreeGateKind::Or),
                    element_id: Some(th.element_id.clone()),
                    cwe_id: th.cwe_id.clone(),
                    attack_potential: None,
                    feasibility: None,
                    mitigated_by: None,
                    children,
                };
                AttackTreeNode {
                    id: format!("GOAL_{seq}"),
                    label: th.name.clone(),
                    kind: AttackTreeNodeKind::Goal,
                    element_id: Some(th.element_id.clone()),
                    cwe_id: th.cwe_id.clone(),
                    attack_potential: th.attack_potential,
                    feasibility: Some(th.feasibility),
                    mitigated_by: (!th.controls.is_empty()).then(|| th.controls.join(", ")),
                    children: vec![or_gate],
                }
            };

        let mut root = top_gate;
        let best_ap = propagate_attack_potential(&mut root).or(th.attack_potential);
        let overall_feas = best_ap
            .map(FeasibilityLevel::from_potential)
            .unwrap_or(th.feasibility);
        let (step_count, unmitigated_steps) = count_steps(&root);

        trees.push(AttackTree {
            id: th.element_id.clone(),
            title: th.name.clone(),
            target_asset: th.target_asset.clone(),
            root,
            best_attack_potential: best_ap,
            overall_feasibility: overall_feas,
            step_count,
            unmitigated_steps,
        });
    }

    AttackPathReport {
        trees,
        multi_hop_paths,
    }
}

pub(crate) fn discover_multi_hop_paths(
    graph: &DefinitionGraph,
    tara: &TaraReport,
    controls: &[ControlRecord],
    vectors: &BTreeMap<String, Vec<AttackTreeNode>>,
) -> Vec<DiscoveredMultiHopPath> {
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut display_names: BTreeMap<String, String> = BTreeMap::new();

    for a in &tara.assets {
        display_names.insert(a.name.to_ascii_lowercase(), a.name.clone());
    }

    for conn in &graph.connections {
        let src = conn
            .source_path
            .split('.')
            .next()
            .map(str::trim)
            .unwrap_or("");
        let dst = conn
            .target_path
            .split('.')
            .next()
            .map(str::trim)
            .unwrap_or("");
        if src.is_empty() || dst.is_empty() || src.eq_ignore_ascii_case(dst) {
            continue;
        }
        let s_low = src.to_ascii_lowercase();
        let d_low = dst.to_ascii_lowercase();
        display_names
            .entry(s_low.clone())
            .or_insert_with(|| src.to_string());
        display_names
            .entry(d_low.clone())
            .or_insert_with(|| dst.to_string());
        adj.entry(s_low.clone()).or_default().push(d_low.clone());
        adj.entry(d_low).or_default().push(s_low);
    }

    let entries: Vec<String> = tara
        .assets
        .iter()
        .filter(|a| a.entry_point)
        .map(|a| a.name.to_ascii_lowercase())
        .collect();
    let targets: Vec<String> = tara
        .assets
        .iter()
        .filter(|a| !a.entry_point && (a.linked_safety_asil.is_some() || !a.inferred))
        .map(|a| a.name.to_ascii_lowercase())
        .collect();

    let mut out = Vec::new();
    for entry in &entries {
        for tgt in &targets {
            if entry == tgt {
                continue;
            }
            if let Some(raw_path) = bfs_shortest_path(&adj, entry, tgt, 6) {
                let hops: Vec<String> = raw_path
                    .iter()
                    .map(|k| display_names.get(k).cloned().unwrap_or_else(|| k.clone()))
                    .collect();
                let mut cwe_hints = Vec::new();
                let mut mit = Vec::new();
                for k in &raw_path {
                    if let Some(vs) = vectors.get(k) {
                        for v in vs {
                            if let Some(ref c) = v.cwe_id {
                                cwe_hints.push(c.clone());
                            }
                        }
                    }
                    for c in controls {
                        if c.target_elem
                            .as_ref()
                            .is_some_and(|e| e.short_name().eq_ignore_ascii_case(k))
                            && !mit.contains(&c.mechanism)
                        {
                            mit.push(c.mechanism.clone());
                        }
                    }
                }
                let base_ap = (raw_path.len() as u8) * 5 + if mit.is_empty() { 0 } else { 10 };
                out.push(DiscoveredMultiHopPath {
                    id: format!("PATH-{:02}", out.len() + 1),
                    entry_asset: hops.first().cloned().unwrap_or_default(),
                    target_asset: hops.last().cloned().unwrap_or_default(),
                    hops,
                    cwe_hints,
                    estimated_feasibility: FeasibilityLevel::from_potential(base_ap),
                    mitigated_by: mit,
                });
            }
        }
    }
    out
}

pub(crate) fn bfs_shortest_path(
    adj: &BTreeMap<String, Vec<String>>,
    start: &str,
    goal: &str,
    max_hops: usize,
) -> Option<Vec<String>> {
    let mut queue = VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back(vec![start.to_string()]);
    visited.insert(start.to_string());

    while let Some(path) = queue.pop_front() {
        let cur = path.last()?;
        if cur == goal {
            return Some(path);
        }
        if path.len() >= max_hops {
            continue;
        }
        if let Some(nexts) = adj.get(cur) {
            for nx in nexts {
                if visited.insert(nx.clone()) {
                    let mut np = path.clone();
                    np.push(nx.clone());
                    queue.push_back(np);
                }
            }
        }
    }
    None
}

pub(crate) fn propagate_attack_potential(node: &mut AttackTreeNode) -> Option<u8> {
    match node.kind {
        AttackTreeNodeKind::Step => node
            .attack_potential
            .or_else(|| node.feasibility.map(FeasibilityLevel::default_potential)),
        AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) | AttackTreeNodeKind::Goal => {
            let child_aps: Vec<u8> = node
                .children
                .iter_mut()
                .filter_map(propagate_attack_potential)
                .collect();
            let best = child_aps.into_iter().min();
            if let Some(b) = best {
                node.attack_potential = Some(b);
                node.feasibility = Some(FeasibilityLevel::from_potential(b));
            }
            best
        }
        AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => {
            let child_aps: Vec<Option<u8>> = node
                .children
                .iter_mut()
                .map(propagate_attack_potential)
                .collect();
            if child_aps.is_empty() || child_aps.iter().any(Option::is_none) {
                return None;
            }
            let sum: u8 = child_aps
                .into_iter()
                .flatten()
                .fold(0u8, u8::saturating_add);
            node.attack_potential = Some(sum);
            node.feasibility = Some(FeasibilityLevel::from_potential(sum));
            Some(sum)
        }
    }
}

pub(crate) fn count_steps(node: &AttackTreeNode) -> (usize, usize) {
    match node.kind {
        AttackTreeNodeKind::Step => {
            let unmit = usize::from(node.mitigated_by.is_none());
            (1, unmit)
        }
        _ => node.children.iter().fold((0, 0), |(t, u), ch| {
            let (ct, cu) = count_steps(ch);
            (t + ct, u + cu)
        }),
    }
}

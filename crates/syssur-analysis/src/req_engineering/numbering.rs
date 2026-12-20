use super::*;

// ---------------------------------------------------------------------------
// Numbering Scheme & Uniqueness Control
// ---------------------------------------------------------------------------

/// Resolves the active `@IdScheme` for a package (or infers `SAF` / `CYB` / `REQ`).
pub fn resolve_id_scheme(graph: &DefinitionGraph, pkg_id: Option<&ElementId>) -> IdSchemeConfig {
    let mut cfg = IdSchemeConfig::default();

    // 1. Check explicit `@IdScheme` on pkg_id, ancestors, or workspace root.
    if let Some(pid) = pkg_id {
        let mut cur = Some(pid.as_str());
        while let Some(prefix_str) = cur {
            if let Some(found) = find_id_scheme_annotation(graph, prefix_str) {
                return found;
            }
            cur = prefix_str.rsplit_once("::").map(|(p, _)| p);
        }
    }
    if let Some(any_scheme) = graph
        .metadata_annotations
        .iter()
        .find(|a| a.metaclass.rsplit("::").next() == Some("IdScheme"))
    {
        return parse_id_scheme(any_scheme);
    }

    // 2. Domain-aware prefix inference when no explicit `@IdScheme` is declared.
    if let Some(pid) = pkg_id {
        if let Some(pkg) = graph.packages.get(pid) {
            let has_safety = pkg
                .imports
                .iter()
                .any(|i| i.contains("ISO26262") || i.contains("AutomotiveSafety"))
                || pkg.name.to_ascii_lowercase().contains("safety")
                || pkg.name.to_ascii_lowercase().contains("hara");
            let has_cyber = pkg
                .imports
                .iter()
                .any(|i| i.contains("ISO21434") || i.contains("AutomotiveCybersecurity"))
                || pkg.name.to_ascii_lowercase().contains("cyber")
                || pkg.name.to_ascii_lowercase().contains("tara");
            if has_cyber && !has_safety {
                cfg.prefix = "CYB".to_string();
            } else if has_safety {
                cfg.prefix = "SAF".to_string();
            }
        }
    }
    cfg
}

pub(crate) fn find_id_scheme_annotation(
    graph: &DefinitionGraph,
    pkg_qn: &str,
) -> Option<IdSchemeConfig> {
    let pkg_short = pkg_qn.rsplit("::").next().unwrap_or(pkg_qn);
    let ann = graph.metadata_annotations.iter().find(|a| {
        a.metaclass.rsplit("::").next() == Some("IdScheme")
            && (a.target.as_str() == pkg_qn || a.target.short_name() == pkg_short)
    })?;
    Some(parse_id_scheme(ann))
}

pub(crate) fn parse_id_scheme(ann: &syssur_model::MetadataAnnotation) -> IdSchemeConfig {
    let mut cfg = IdSchemeConfig::default();
    if let Some(p) = ann
        .properties
        .get("prefix")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())
    {
        cfg.prefix = p;
    }
    if let Some(w) = ann
        .properties
        .get("padWidth")
        .and_then(|s| clean_value_token(s).parse::<usize>().ok())
    {
        cfg.pad_width = w.clamp(1, 8);
    }
    if let Some(sep) = ann
        .properties
        .get("separator")
        .map(|s| clean_value_token(s))
    {
        cfg.separator = sep;
    }
    if let Some(h) = ann.properties.get("hierarchical") {
        let low = clean_value_token(h).to_ascii_lowercase();
        if low == "false" {
            cfg.hierarchical = false;
        } else if low == "true" {
            cfg.hierarchical = true;
        }
    }
    cfg
}

pub(crate) fn owning_package_of(graph: &DefinitionGraph, id: &ElementId) -> Option<ElementId> {
    let mut cur = id.as_str().rsplit_once("::").map(|(p, _)| p);
    while let Some(prefix) = cur {
        let cand = ElementId::new(prefix);
        if graph.packages.contains_key(&cand) {
            return Some(cand);
        }
        cur = prefix.rsplit_once("::").map(|(p, _)| p);
    }
    None
}

pub(crate) fn parent_requirement_of<'a>(
    graph: &'a DefinitionGraph,
    req_id: &ElementId,
) -> Option<&'a RequirementNode> {
    let parent_str = req_id.as_str().rsplit_once("::").map(|(p, _)| p)?;
    let parent_id = ElementId::new(parent_str);
    graph.requirements.get(&parent_id)
}

pub(crate) fn collect_used_ids_upper(graph: &DefinitionGraph) -> BTreeSet<String> {
    graph
        .requirements
        .values()
        .filter_map(|r| r.short_id.as_deref())
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Computes the next free unique requirement ID (preserving all existing IDs).
pub fn next_requirement_id(
    graph: &DefinitionGraph,
    pkg_id: Option<&ElementId>,
    parent_req_id: Option<&ElementId>,
) -> String {
    let mut used = collect_used_ids_upper(graph);
    next_requirement_id_with_reserved(graph, pkg_id, parent_req_id, &mut used)
}

pub(crate) fn next_requirement_id_with_reserved(
    graph: &DefinitionGraph,
    pkg_id: Option<&ElementId>,
    parent_req_id: Option<&ElementId>,
    used_upper: &mut BTreeSet<String>,
) -> String {
    let scheme = resolve_id_scheme(graph, pkg_id);

    if scheme.hierarchical {
        if let Some(parent_id) = parent_req_id {
            if let Some(parent_sid) = graph
                .requirements
                .get(parent_id)
                .and_then(|r| r.short_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let child_prefix = format!("{}.", parent_sid.to_ascii_uppercase());
                let mut max_child = 0usize;
                for existing in used_upper.iter() {
                    if let Some(rest) = existing.strip_prefix(&child_prefix) {
                        if let Some(first_seg) = rest.split('.').next() {
                            if let Ok(n) = first_seg.parse::<usize>() {
                                max_child = max_child.max(n);
                            }
                        }
                    }
                }
                let mut n = max_child + 1;
                loop {
                    let cand = format!("{parent_sid}.{n}");
                    if used_upper.insert(cand.to_ascii_uppercase()) {
                        return cand;
                    }
                    n += 1;
                }
            }
        }
    }

    let head = format!("{}{}", scheme.prefix, scheme.separator);
    let head_upper = head.to_ascii_uppercase();
    let mut max_num = 0usize;
    for existing in used_upper.iter() {
        if let Some(rest) = existing.strip_prefix(&head_upper) {
            let leading: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = leading.parse::<usize>() {
                max_num = max_num.max(n);
            }
        }
    }
    let mut n = max_num + 1;
    loop {
        let cand = format!("{head}{n:0>width$}", width = scheme.pad_width);
        if used_upper.insert(cand.to_ascii_uppercase()) {
            return cand;
        }
        n += 1;
    }
}

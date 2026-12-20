use super::*;

pub(crate) fn has_annotation(graph: &DefinitionGraph, id: &ElementId, expected: &str) -> bool {
    graph.metadata_annotations.iter().any(|a| {
        a.target == *id
            && a.metaclass
                .rsplit("::")
                .next()
                .unwrap_or(&a.metaclass)
                .eq_ignore_ascii_case(expected)
    })
}

pub(crate) fn is_hazardous_event(graph: &DefinitionGraph, elem: &SysmlElement) -> bool {
    !elem.is_def
        && (elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("HazardousEvent"))
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("hazardousEvent"))
            || has_annotation(graph, &elem.id, "hazardousEvent"))
}

pub(crate) fn is_safety_goal(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("SafetyGoal"))
            || has_annotation(graph, &req.id, "safetyGoal"))
}

pub(crate) fn is_fsr(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req.type_def.as_ref().is_some_and(|t| {
            t.short_name()
                .eq_ignore_ascii_case("FunctionalSafetyRequirement")
        }) || has_annotation(graph, &req.id, "fsr"))
}

pub(crate) fn is_tsr(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req.type_def.as_ref().is_some_and(|t| {
            t.short_name()
                .eq_ignore_ascii_case("TechnicalSafetyRequirement")
        }) || has_annotation(graph, &req.id, "tsr"))
}

pub(crate) fn clean_value_token(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(';')
        .trim()
        .trim_matches('"')
        .to_string()
}

pub(crate) fn parse_elem_members_kv(members: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in members {
        let trimmed = line.trim();
        if let Some((lhs, rhs)) = trimmed.split_once('=') {
            let lhs_after_spec = lhs
                .trim()
                .trim_start_matches(":>>")
                .trim_start_matches(":>")
                .trim();
            let lhs_clean = lhs_after_spec
                .split(':')
                .next()
                .unwrap_or(lhs_after_spec)
                .trim();
            let key = lhs_clean
                .split_whitespace()
                .last()
                .unwrap_or(lhs_clean)
                .trim()
                .to_ascii_lowercase();
            let val = clean_value_token(rhs);
            if !key.is_empty() && !val.is_empty() {
                out.insert(key, val);
            }
        }
    }
    out
}

pub(crate) fn req_attr_value(req: &RequirementNode, key: &str) -> Option<String> {
    let target = key.to_ascii_lowercase();
    req.attributes.iter().find_map(|a| {
        let name = a.name.trim().trim_start_matches(":>>").trim();
        if name.to_ascii_lowercase() == target {
            a.value_expr
                .as_deref()
                .map(clean_value_token)
                .filter(|s| !s.is_empty())
        } else {
            None
        }
    })
}

pub(crate) fn asil_from_annotations(graph: &DefinitionGraph, id: &ElementId) -> Option<AsilLevel> {
    for a in &graph.metadata_annotations {
        if a.target != *id {
            continue;
        }
        let short = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        if short.eq_ignore_ascii_case("Asil") {
            if let Some(level) = a.properties.get("level") {
                if let Some(parsed) = AsilLevel::parse_str(level) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

pub(crate) fn find_safety_goal_for_event<'a>(
    graph: &'a DefinitionGraph,
    ev: &SysmlElement,
) -> Option<&'a RequirementNode> {
    let ev_short = ev.name.as_str();
    let ev_id = ev.id.as_str();
    let ev_sid = ev.short_id.as_deref();

    let matches_ev = |candidate: &str| -> bool {
        let c = clean_value_token(candidate);
        let c_short = c.rsplit("::").next().unwrap_or(&c);
        c == ev_id
            || c == ev_short
            || c_short == ev_short
            || ev_sid.is_some_and(|s| c == s || c_short == s)
    };

    // 1. Direct `mitigatedHazard` attribute on a SafetyGoal requirement
    for req in graph.requirements.values() {
        if !is_safety_goal(graph, req) {
            continue;
        }
        if let Some(mh) = req_attr_value(req, "mitigatedHazard") {
            if matches_ev(&mh) {
                return Some(req);
            }
        }
    }

    // 2. Trace links or connections associating event <-> safety goal
    for link in &graph.trace_links {
        if matches_ev(&link.target) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id == link.requirement
                        || r.name == link.requirement.short_name()
                        || r.short_id.as_deref() == Some(link.requirement.short_name()))
            }) {
                return Some(req);
            }
        }
    }
    for conn in &graph.connections {
        if matches_ev(&conn.source_path) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id.as_str() == conn.target_path
                        || r.name
                            == conn
                                .target_path
                                .rsplit('.')
                                .next()
                                .unwrap_or(&conn.target_path))
            }) {
                return Some(req);
            }
        }
        if matches_ev(&conn.target_path) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id.as_str() == conn.source_path
                        || r.name
                            == conn
                                .source_path
                                .rsplit('.')
                                .next()
                                .unwrap_or(&conn.source_path))
            }) {
                return Some(req);
            }
        }
    }

    None
}

pub(crate) fn collect_derived_requirements(
    graph: &DefinitionGraph,
    goal: &RequirementNode,
) -> (Vec<String>, Vec<String>) {
    let mut fsrs = Vec::new();
    let mut tsrs = Vec::new();
    let mut fsr_ids = BTreeSet::new();

    let matches_goal = |val: &str| -> bool {
        let c = clean_value_token(val);
        let c_short = c.rsplit("::").next().unwrap_or(&c);
        c == goal.id.as_str()
            || c == goal.name
            || c_short == goal.name
            || goal
                .short_id
                .as_deref()
                .is_some_and(|sid| c == sid || c_short == sid)
    };

    for req in graph.requirements.values() {
        if !is_fsr(graph, req) {
            continue;
        }
        let is_child = goal.children.contains(&req.id)
            || req_attr_value(req, "parentGoal").is_some_and(|v| matches_goal(&v))
            || req_attr_value(req, "allocatedFrom").is_some_and(|v| matches_goal(&v))
            || graph.trace_links.iter().any(|l| {
                (l.requirement == goal.id
                    || l.requirement.short_name() == goal.name
                    || goal
                        .short_id
                        .as_deref()
                        .is_some_and(|s| l.requirement.short_name() == s))
                    && (l.target == req.name || l.target == req.id.as_str())
            })
            || graph.trace_links.iter().any(|l| {
                (l.requirement == req.id || l.requirement.short_name() == req.name)
                    && matches_goal(&l.target)
            });
        if is_child {
            let lbl = match &req.short_id {
                Some(sid) => format!("[{sid}] {}", req.name),
                None => req.name.clone(),
            };
            fsrs.push(lbl);
            fsr_ids.insert(req.id.clone());
        }
    }

    for req in graph.requirements.values() {
        if !is_tsr(graph, req) {
            continue;
        }
        let matches_fsr = |val: &str| -> bool {
            let c = clean_value_token(val);
            let c_short = c.rsplit("::").next().unwrap_or(&c);
            fsr_ids.iter().any(|fid| {
                fid.as_str() == c
                    || fid.short_name() == c_short
                    || graph
                        .requirements
                        .get(fid)
                        .and_then(|r| r.short_id.as_deref())
                        .is_some_and(|s| s == c_short)
            })
        };
        let is_child = fsr_ids.iter().any(|fid| {
            graph
                .requirements
                .get(fid)
                .is_some_and(|f| f.children.contains(&req.id))
        }) || req_attr_value(req, "parentFsr").is_some_and(|v| matches_fsr(&v))
            || req_attr_value(req, "allocatedFrom")
                .is_some_and(|v| matches_fsr(&v) || matches_goal(&v))
            || graph.trace_links.iter().any(|l| {
                fsr_ids.contains(&l.requirement)
                    && (l.target == req.name || l.target == req.id.as_str())
            })
            || graph.trace_links.iter().any(|l| {
                (l.requirement == req.id || l.requirement.short_name() == req.name)
                    && (matches_fsr(&l.target) || matches_goal(&l.target))
            });
        if is_child {
            let lbl = match &req.short_id {
                Some(sid) => format!("[{sid}] {}", req.name),
                None => req.name.clone(),
            };
            tsrs.push(lbl);
        }
    }

    (fsrs, tsrs)
}

/// Extracts structured HARA rows (ISO 26262-3/4) from the parsed workspace graph.
pub fn extract_hara_rows(graph: &DefinitionGraph) -> Vec<HaraRow> {
    let mut rows = Vec::new();
    for elem in graph.generic_elements.values() {
        if !is_hazardous_event(graph, elem) {
            continue;
        }
        let kv = parse_elem_members_kv(&elem.members);
        let severity = kv.get("severity").and_then(|v| Severity::parse_str(v));
        let exposure = kv.get("exposure").and_then(|v| Exposure::parse_str(v));
        let controllability = kv
            .get("controllability")
            .and_then(|v| Controllability::parse_str(v));
        let declared_asil = kv
            .get("asil")
            .and_then(|v| AsilLevel::parse_str(v))
            .or_else(|| asil_from_annotations(graph, &elem.id));
        let computed_asil = match (severity, exposure, controllability) {
            (Some(s), Some(e), Some(c)) => Some(compute_asil(s, e, c)),
            _ => None,
        };
        let malfunction = kv
            .get("malfunction")
            .map(|s| s.rsplit("::").next().unwrap_or(s).to_string());
        let situation = kv
            .get("situation")
            .map(|s| s.rsplit("::").next().unwrap_or(s).to_string());

        let goal = find_safety_goal_for_event(graph, elem);
        let (safety_goal_id, safety_goal_name, ftti, safe_state, derived_fsrs, derived_tsrs) =
            if let Some(g) = goal {
                let lbl = match &g.short_id {
                    Some(sid) => format!("[{sid}] {}", g.name),
                    None => g.name.clone(),
                };
                let (fsrs, tsrs) = collect_derived_requirements(graph, g);
                (
                    Some(g.id.clone()),
                    Some(lbl),
                    req_attr_value(g, "ftti"),
                    req_attr_value(g, "safeState"),
                    fsrs,
                    tsrs,
                )
            } else {
                (None, None, None, None, Vec::new(), Vec::new())
            };

        rows.push(HaraRow {
            event_id: elem.id.clone(),
            event_name: elem.name.clone(),
            event_short_id: elem.short_id.clone(),
            malfunction,
            situation,
            severity,
            exposure,
            controllability,
            declared_asil,
            computed_asil,
            safety_goal_id,
            safety_goal_name,
            ftti,
            safe_state,
            derived_fsrs,
            derived_tsrs,
            span: elem.span.clone(),
        });
    }
    rows.sort_by(|a, b| {
        b.effective_asil()
            .map(AsilLevel::rank)
            .cmp(&a.effective_asil().map(AsilLevel::rank))
            .then_with(|| a.event_name.cmp(&b.event_name))
    });
    rows
}

use super::*;

/// Runs complete ID uniqueness, glossary extraction, INCOSE quality scoring,
/// and quantitative constraint formalization across the workspace.
pub fn analyze_requirements(graph: &DefinitionGraph) -> RequirementsEngineeringReport {
    let glossary = extract_glossary(graph);
    let mut reqs: Vec<&RequirementNode> = graph
        .requirements
        .values()
        .filter(|r| !r.span.file.is_empty())
        .collect();
    reqs.sort_by(|a, b| {
        a.span
            .file
            .cmp(&b.span.file)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    // Count occurrences of each normalized short_id
    let mut id_occurrences: BTreeMap<String, Vec<ElementId>> = BTreeMap::new();
    for r in &reqs {
        if let Some(sid) = r
            .short_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            id_occurrences
                .entry(sid.to_ascii_uppercase())
                .or_default()
                .push(r.id.clone());
        }
    }

    let mut duplicates = Vec::new();
    let mut dup_keys = BTreeSet::new();
    for (upper, ids) in &id_occurrences {
        if ids.len() > 1 {
            dup_keys.insert(upper.clone());
            let display_sid = reqs
                .iter()
                .find(|r| r.id == ids[0])
                .and_then(|r| r.short_id.clone())
                .unwrap_or_else(|| upper.clone());
            duplicates.push(DuplicateIdGroup {
                short_id: display_sid,
                requirement_ids: ids.clone(),
            });
        }
    }

    let mut reserved = collect_used_ids_upper(graph);
    let mut items = Vec::with_capacity(reqs.len());
    let mut missing_id_count = 0usize;
    let mut duplicate_id_count = 0usize;
    let mut formalizable_count = 0usize;
    let mut score_sum = 0usize;

    for r in reqs {
        let pkg_id = owning_package_of(graph, &r.id);
        let parent_req = parent_requirement_of(graph, &r.id).map(|p| p.id.clone());

        let (id_status, suggested_id) = match r
            .short_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => {
                missing_id_count += 1;
                let sug = next_requirement_id_with_reserved(
                    graph,
                    pkg_id.as_ref(),
                    parent_req.as_ref(),
                    &mut reserved,
                );
                (IdUniquenessStatus::Missing, Some(sug))
            }
            Some(sid) => {
                let upper = sid.to_ascii_uppercase();
                if dup_keys.contains(&upper) {
                    let is_first = id_occurrences
                        .get(&upper)
                        .and_then(|v| v.first())
                        .is_some_and(|first_id| first_id == &r.id);
                    if is_first {
                        (IdUniquenessStatus::Duplicate, None)
                    } else {
                        duplicate_id_count += 1;
                        let sug = next_requirement_id_with_reserved(
                            graph,
                            pkg_id.as_ref(),
                            parent_req.as_ref(),
                            &mut reserved,
                        );
                        (IdUniquenessStatus::Duplicate, Some(sug))
                    }
                } else {
                    (IdUniquenessStatus::Unique, None)
                }
            }
        };

        let (mut quality_score, mut findings, matched_terms, suggestions) =
            analyze_single_requirement_text(graph, r, &glossary);

        let has_formal_constraint = !r.require_constraints.is_empty();
        if !has_formal_constraint && !suggestions.is_empty() {
            formalizable_count += 1;
            findings.push(QualityFinding {
                kind: QualityFindingKind::UnformalizedThreshold,
                message: format!(
                    "{} quantitative threshold(s) detected in text without `require constraint`",
                    suggestions.len()
                ),
                matched_text: suggestions.first().map(|s| s.summary.clone()),
            });
            quality_score = quality_score.saturating_sub(5);
        }

        score_sum += usize::from(quality_score);
        items.push(RequirementAnalysisItem {
            id: r.id.clone(),
            name: r.name.clone(),
            short_id: r.short_id.clone(),
            id_status,
            suggested_id,
            quality_score,
            findings,
            matched_glossary_terms: matched_terms,
            suggestions,
            has_formal_constraint,
            doc: r.doc.clone(),
            file: r.span.file.clone(),
            span: r.span.clone(),
        });
    }

    let avg_quality_score = if items.is_empty() {
        100
    } else {
        (score_sum / items.len()).min(100) as u8
    };

    RequirementsEngineeringReport {
        items,
        duplicates,
        missing_id_count,
        duplicate_id_count,
        avg_quality_score,
        formalizable_count,
        glossary,
    }
}

pub(crate) fn analyze_single_requirement_text(
    graph: &DefinitionGraph,
    req: &RequirementNode,
    glossary: &[GlossaryEntry],
) -> (
    u8,
    Vec<QualityFinding>,
    Vec<String>,
    Vec<FormalizationSuggestion>,
) {
    let Some(doc) = req.doc.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return (
            60,
            vec![QualityFinding {
                kind: QualityFindingKind::MissingDoc,
                message: "Requirement has no textual `doc /* ... */` specification.".to_string(),
                matched_text: None,
            }],
            Vec::new(),
            Vec::new(),
        );
    };

    let doc_lower = doc.to_ascii_lowercase();
    let mut score: i32 = 100;
    let mut findings = Vec::new();

    // 1. Modal verb check
    let modal_count = count_modal_verbs(&doc_lower);
    if modal_count == 0 {
        score -= 20;
        findings.push(QualityFinding {
            kind: QualityFindingKind::MissingModalVerb,
            message: "Missing mandatory modal verb (`shall` / `must` / `doit` / `devra`)."
                .to_string(),
            matched_text: None,
        });
    }

    // 2. Ambiguous / weak INCOSE terms
    let mut amb_hits = 0usize;
    for &(term, advice) in AMBIGUOUS_TERMS {
        if contains_phrase(&doc_lower, term) {
            amb_hits += 1;
            findings.push(QualityFinding {
                kind: QualityFindingKind::AmbiguousTerm,
                message: advice.to_string(),
                matched_text: Some(term.to_string()),
            });
        }
    }
    score -= ((amb_hits as i32) * 12).min(48);

    // 3. Atomicity check
    let word_count = doc.split_whitespace().count();
    if word_count > 45 || modal_count >= 2 {
        score -= 15;
        findings.push(QualityFinding {
            kind: QualityFindingKind::NonAtomic,
            message: format!(
                "Requirement may not be atomic ({word_count} words, {modal_count} modal verb(s))."
            ),
            matched_text: None,
        });
    }

    // 4. Glossary matching
    let mut matched_entries: Vec<&GlossaryEntry> = Vec::new();
    let mut matched_terms = Vec::new();
    for entry in glossary {
        if entry_matches_text(entry, &doc_lower) {
            matched_entries.push(entry);
            if !matched_terms.contains(&entry.term) {
                matched_terms.push(entry.term.clone());
            }
        }
    }

    // 5. Quantitative extraction + SysML v2 constraint formalization
    let suggestions = extract_formalization_suggestions(graph, req, doc, &matched_entries);

    (
        score.clamp(0, 100) as u8,
        findings,
        matched_terms,
        suggestions,
    )
}

pub(crate) fn count_modal_verbs(doc_lower: &str) -> usize {
    doc_lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| MODAL_VERBS.contains(w))
        .count()
}

pub(crate) fn contains_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut start = 0usize;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let end = abs + needle.len();
        let left_ok = abs == 0
            || !haystack[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let right_ok = end == haystack.len()
            || needle.ends_with('.')
            || !haystack[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if left_ok && right_ok {
            return true;
        }
        start = abs + needle.len().min(1);
    }
    false
}

pub(crate) fn entry_matches_text(entry: &GlossaryEntry, doc_lower: &str) -> bool {
    let term_low = entry.term.to_ascii_lowercase();
    if term_low.len() >= 3 && contains_phrase(doc_lower, &term_low) {
        return true;
    }
    entry.aliases.iter().any(|a| {
        let al = a.to_ascii_lowercase();
        al.len() >= 3 && contains_phrase(doc_lower, &al)
    })
}

pub(crate) fn extract_formalization_suggestions(
    graph: &DefinitionGraph,
    req: &RequirementNode,
    doc: &str,
    matched_entries: &[&GlossaryEntry],
) -> Vec<FormalizationSuggestion> {
    let mut suggestions = Vec::new();
    let lower = doc.to_ascii_lowercase();

    // 1. Check range expressions: `between X [u] and Y [u]` / `entre X [u] et Y [u]`
    for (kw_start, kw_mid) in [("between ", " and "), ("entre ", " et ")] {
        if let Some(pos) = lower.find(kw_start) {
            let after = &doc[pos + kw_start.len()..];
            let after_low = after.to_ascii_lowercase();
            if let Some(mid_pos) = after_low.find(kw_mid) {
                let left_part = after[..mid_pos].trim();
                let right_part = after[mid_pos + kw_mid.len()..].trim();
                if let (Some((v1, u1)), Some((v2, u2))) = (
                    parse_leading_number_and_unit(left_part),
                    parse_leading_number_and_unit(right_part),
                ) {
                    let unit = u2.or(u1);
                    let (lhs, matched_term, needs_attr, conf) =
                        resolve_constraint_lhs(graph, req, matched_entries, unit.as_deref());
                    let expr = format!("{lhs} >= {v1} and {lhs} <= {v2}");
                    let snippet = if needs_attr {
                        format!("attribute {lhs} : Real;\nrequire constraint {{ {expr} }}")
                    } else {
                        format!("require constraint {{ {expr} }}")
                    };
                    suggestions.push(FormalizationSuggestion {
                        summary: format!("{lhs} in [{v1}, {v2}] {}", unit.as_deref().unwrap_or(""))
                            .trim()
                            .to_string(),
                        lhs,
                        operator: "range".to_string(),
                        value_expr: format!("{v1}..{v2}"),
                        unit,
                        sysml_snippet: snippet,
                        matched_term,
                        confidence_pct: conf,
                    });
                    return suggestions;
                }
            }
        }
    }

    // 2. Inequality / equality triggers (ordered longest-first so `at least` matches before `<=`)
    let triggers: &[(&str, &str)] = &[
        ("supérieur ou égal à", ">="),
        ("inférieur ou égal à", "<="),
        ("ne doit pas dépasser", "<="),
        ("strictly less than", "<"),
        ("not less than", ">="),
        ("no less than", ">="),
        ("not more than", "<="),
        ("no more than", "<="),
        ("not exceed", "<="),
        ("greater than", ">"),
        ("minimum of", ">="),
        ("maximum of", "<="),
        ("au minimum", ">="),
        ("au maximum", "<="),
        ("inférieur à", "<"),
        ("supérieur à", ">"),
        ("more than", ">"),
        ("less than", "<"),
        ("at least", ">="),
        ("au moins", ">="),
        ("moins de", "<"),
        ("equal to", "=="),
        ("at most", "<="),
        ("au plus", "<="),
        ("plus de", ">"),
        ("égal à", "=="),
        ("égale à", "=="),
        ("exactly", "=="),
        ("within", "<="),
        ("under", "<="),
        ("below", "<="),
        ("above", ">"),
        ("minimum", ">="),
        ("maximum", "<="),
        (">=", ">="),
        ("<=", "<="),
        ("==", "=="),
        ("≥", ">="),
        ("≤", "<="),
        ("sous", "<="),
        ("min", ">="),
        ("max", "<="),
    ];

    let mut seen_exprs = BTreeSet::new();
    for &(phrase, op) in triggers {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(phrase) {
            let abs = search_from + rel;
            let after_idx = abs + phrase.len();
            search_from = after_idx;
            // Ensure word boundary for alphabetic phrases
            if phrase.chars().next().is_some_and(char::is_alphabetic) && abs > 0 {
                let prev = lower[..abs].chars().next_back();
                if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
            }
            let tail = doc[after_idx..].trim_start_matches([' ', ':', '=']);
            if let Some((num_str, unit)) = parse_leading_number_and_unit(tail) {
                let (lhs, matched_term, needs_attr, conf) =
                    resolve_constraint_lhs(graph, req, matched_entries, unit.as_deref());
                let expr = format!("{lhs} {op} {num_str}");
                if !seen_exprs.insert(expr.clone()) {
                    continue;
                }
                let snippet = if needs_attr {
                    format!("attribute {lhs} : Real;\nrequire constraint {{ {expr} }}")
                } else {
                    format!("require constraint {{ {expr} }}")
                };
                suggestions.push(FormalizationSuggestion {
                    summary: format!("{expr} {}", unit.as_deref().unwrap_or(""))
                        .trim()
                        .to_string(),
                    lhs,
                    operator: op.to_string(),
                    value_expr: num_str,
                    unit,
                    sysml_snippet: snippet,
                    matched_term,
                    confidence_pct: conf,
                });
                break;
            }
        }
    }

    suggestions
}

pub(crate) fn parse_leading_number_and_unit(raw: &str) -> Option<(String, Option<String>)> {
    let s = raw.trim_start();
    let mut end = 0usize;
    let mut has_digit = false;
    let mut has_dot = false;
    for (idx, c) in s.char_indices() {
        if c == '-' && idx == 0 {
            end = idx + c.len_utf8();
        } else if c.is_ascii_digit() {
            has_digit = true;
            end = idx + c.len_utf8();
        } else if (c == '.' || c == ',') && !has_dot && has_digit {
            // Only treat dot/comma as decimal if followed by a digit
            let next_char = s[idx + c.len_utf8()..].chars().next();
            if next_char.is_some_and(|nc| nc.is_ascii_digit()) {
                has_dot = true;
                end = idx + c.len_utf8();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if !has_digit {
        return None;
    }
    let mut num = s[..end].replace(',', ".");
    if !num.contains('.') {
        num.push_str(".0");
    }
    let rest = s[end..].trim_start();
    let mut unit = None;
    for &u in KNOWN_UNITS {
        if let Some(prefix) = rest.get(..u.len()) {
            if prefix.eq_ignore_ascii_case(u) {
                let after_u = &rest[u.len()..];
                let boundary_ok = after_u.is_empty()
                    || !after_u
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_');
                if boundary_ok {
                    unit = Some(u.to_string());
                    break;
                }
            }
        }
    }
    Some((num, unit))
}

pub(crate) fn resolve_constraint_lhs(
    graph: &DefinitionGraph,
    req: &RequirementNode,
    matched_entries: &[&GlossaryEntry],
    unit: Option<&str>,
) -> (String, Option<String>, bool, u8) {
    // 1. Explicit `@GlossaryTerm` matching unit or first matched with `binds_to`
    if let Some(entry) = matched_entries
        .iter()
        .find(|e| {
            e.source == GlossarySource::Metadata
                && !e.binds_to.is_empty()
                && unit.is_some_and(|u| e.unit.eq_ignore_ascii_case(u))
        })
        .or_else(|| {
            matched_entries
                .iter()
                .find(|e| e.source == GlossarySource::Metadata && !e.binds_to.is_empty())
        })
    {
        let needs_attr = !lhs_exists_in_req_scope(graph, req, &entry.binds_to);
        return (
            entry.binds_to.clone(),
            Some(entry.term.clone()),
            needs_attr,
            95,
        );
    }

    // 2. Subject attribute path (e.g., `pt.motor.maxPowerKW` when `subject pt : Powertrain`)
    if let Some(ref subj) = req.subject {
        if let Some(ref td) = subj.type_def {
            if let Some(path) = find_subject_attr_path(graph, &subj.name, td, matched_entries, unit)
            {
                let term = matched_entries.first().map(|e| e.term.clone());
                return (path, term, false, 90);
            }
        }
    }

    // 3. Existing attribute on the requirement itself
    if let Some(attr) = req.attributes.iter().find(|a| {
        unit.is_some_and(|u| {
            infer_unit_from_ident(&a.name).is_some_and(|iu| iu.eq_ignore_ascii_case(u))
        }) || matched_entries
            .iter()
            .any(|e| e.binds_to.eq_ignore_ascii_case(&a.name))
    }) {
        return (attr.name.clone(), Some(attr.name.clone()), false, 88);
    }

    // 4. Auto-indexed ModelElement glossary entry
    if let Some(entry) = matched_entries
        .iter()
        .find(|e| !e.binds_to.is_empty() && unit.is_some_and(|u| e.unit.eq_ignore_ascii_case(u)))
        .or_else(|| matched_entries.iter().find(|e| !e.binds_to.is_empty()))
    {
        let needs_attr = !lhs_exists_in_req_scope(graph, req, &entry.binds_to);
        return (
            entry.binds_to.clone(),
            Some(entry.term.clone()),
            needs_attr,
            80,
        );
    }

    // 5. Fallback synthesized attribute name
    let fallback = match unit {
        Some("kW" | "W") => "powerValue".to_string(),
        Some("ms" | "s") => "responseTime".to_string(),
        Some("m" | "km") => "distanceValue".to_string(),
        Some("kg" | "g") => "massValue".to_string(),
        Some("°C" | "C" | "K") => "temperatureValue".to_string(),
        Some("Hz" | "kHz") => "frequencyValue".to_string(),
        _ => "measuredValue".to_string(),
    };
    let needs_attr = !lhs_exists_in_req_scope(graph, req, &fallback);
    (fallback, None, needs_attr, 65)
}

pub(crate) fn find_subject_attr_path(
    graph: &DefinitionGraph,
    subj_name: &str,
    type_def: &ElementId,
    matched_entries: &[&GlossaryEntry],
    unit: Option<&str>,
) -> Option<String> {
    let def = graph.resolve_part_def(type_def)?;
    let matches_attr = |attr_name: &str| -> bool {
        matched_entries
            .iter()
            .any(|e| e.binds_to.eq_ignore_ascii_case(attr_name))
            || unit.is_some_and(|u| {
                infer_unit_from_ident(attr_name).is_some_and(|iu| iu.eq_ignore_ascii_case(u))
            })
    };
    for a in &def.attribute_usages {
        if matches_attr(&a.name) {
            return Some(format!("{subj_name}.{}", a.name));
        }
    }
    for part in &def.parts {
        for a in &part.attributes {
            if matches_attr(&a.name) {
                return Some(format!("{subj_name}.{}.{}", part.name, a.name));
            }
        }
        if let Some(ref ptd) = part.type_def {
            if let Some(pdef) = graph.resolve_part_def(ptd) {
                for a in &pdef.attribute_usages {
                    if matches_attr(&a.name) {
                        return Some(format!("{subj_name}.{}.{}", part.name, a.name));
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn lhs_exists_in_req_scope(
    graph: &DefinitionGraph,
    req: &RequirementNode,
    lhs: &str,
) -> bool {
    if lhs.contains('.') {
        let root = lhs.split('.').next().unwrap_or("");
        if req.subject.as_ref().is_some_and(|s| s.name == root) {
            return true;
        }
        return graph.top_level_parts.values().any(|p| p.name == root);
    }
    req.attributes.iter().any(|a| a.name == lhs)
}

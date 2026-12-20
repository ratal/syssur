use super::*;

/// Returns `true` when the workspace imports `AutomotiveCybersecurity::ISO21434` or uses its stereotypes.
pub fn workspace_uses_iso21434(graph: &DefinitionGraph) -> bool {
    for pkg in graph.packages.values() {
        if pkg
            .imports
            .iter()
            .any(|imp| imp.contains("AutomotiveCybersecurity") || imp.contains("ISO21434"))
        {
            return true;
        }
    }
    graph.metadata_annotations.iter().any(|a| {
        let s = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        matches!(
            s.to_ascii_lowercase().as_str(),
            "asset" | "threat" | "attackvector" | "cybercontrol" | "cal"
        )
    })
}

pub(crate) fn has_ann(graph: &DefinitionGraph, id: &ElementId, short_name: &str) -> bool {
    graph.metadata_annotations.iter().any(|a| {
        a.target == *id
            && a.metaclass
                .rsplit("::")
                .next()
                .unwrap_or(&a.metaclass)
                .eq_ignore_ascii_case(short_name)
    })
}

pub(crate) fn elem_member_kv(elem: &SysmlElement) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in &elem.members {
        if let Some((lhs, rhs)) = line.trim().split_once('=') {
            let lhs_clean = lhs
                .trim()
                .trim_start_matches(":>>")
                .trim_start_matches(":>")
                .split(':')
                .next()
                .unwrap_or(lhs)
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_ascii_lowercase();
            let val = clean_value_token(rhs);
            if !lhs_clean.is_empty() && !val.is_empty() {
                map.insert(lhs_clean, val);
            }
        }
    }
    map
}

pub(crate) fn parse_attack_potential_props(
    props: &BTreeMap<String, String>,
) -> Option<AttackPotential> {
    let et = props
        .get("elapsedtime")
        .and_then(|s| parse_elapsed_time_score(s));
    let se = props
        .get("expertise")
        .and_then(|s| parse_expertise_score(s));
    let ko = props
        .get("knowledge")
        .and_then(|s| parse_knowledge_score(s));
    let wo = props
        .get("windowofopportunity")
        .or_else(|| props.get("window"))
        .and_then(|s| parse_window_score(s));
    let eq = props
        .get("equipment")
        .and_then(|s| parse_equipment_score(s));

    if et.is_none() && se.is_none() && ko.is_none() && wo.is_none() && eq.is_none() {
        return None;
    }
    Some(AttackPotential {
        elapsed_time: et.unwrap_or(1),
        expertise: se.unwrap_or(3),
        knowledge: ko.unwrap_or(3),
        window: wo.unwrap_or(1),
        equipment: eq.unwrap_or(0),
    })
}

pub(crate) fn lower_keys(props: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    props
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), clean_value_token(v)))
        .collect()
}

pub(crate) fn format_cwe(raw: &str) -> String {
    let up = raw.trim().to_ascii_uppercase();
    if up.starts_with("CWE-") {
        up
    } else if up.chars().all(|c| c.is_ascii_digit()) {
        format!("CWE-{up}")
    } else {
        up
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ControlRecord {
    pub(super) target_elem: Option<ElementId>,
    pub(super) mechanism: String,
    pub(super) mitigated_threat: Option<String>,
    pub(super) mitigated_cwe: Option<String>,
    pub(super) unece: Option<UneceR155Category>,
    pub(super) risk_reduction: u8,
}

pub(crate) fn collect_controls(graph: &DefinitionGraph) -> Vec<ControlRecord> {
    let mut out = Vec::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("CyberControl") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let mech = kv
            .get("mechanism")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        out.push(ControlRecord {
            target_elem: Some(ann.target.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned().filter(|s| !s.is_empty()),
            mitigated_cwe: kv
                .get("mitigatedcwe")
                .map(|s| format_cwe(s))
                .filter(|s| !s.is_empty()),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    for elem in graph.generic_elements.values() {
        let is_ctrl = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityControl"))
            || has_ann(graph, &elem.id, "cyberControl")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("cyberControl"));
        if !is_ctrl {
            continue;
        }
        let kv = elem_member_kv(elem);
        let mech = kv
            .get("mechanism")
            .cloned()
            .unwrap_or_else(|| elem.name.clone());
        out.push(ControlRecord {
            target_elem: Some(elem.id.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned(),
            mitigated_cwe: kv.get("mitigatedcwe").map(|s| format_cwe(s)),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    for p in graph.top_level_parts.values() {
        let is_ctrl = p
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityControl"))
            || has_ann(graph, &p.id, "cyberControl");
        if !is_ctrl {
            continue;
        }
        let kv: BTreeMap<String, String> = p
            .attributes
            .iter()
            .filter_map(|a| {
                let k = a
                    .name
                    .trim()
                    .trim_start_matches(":>>")
                    .trim()
                    .to_ascii_lowercase();
                a.value_expr
                    .as_deref()
                    .map(clean_value_token)
                    .map(|v| (k, v))
            })
            .collect();
        let mech = kv
            .get("mechanism")
            .cloned()
            .unwrap_or_else(|| p.name.clone());
        out.push(ControlRecord {
            target_elem: Some(p.id.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned(),
            mitigated_cwe: kv.get("mitigatedcwe").map(|s| format_cwe(s)),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    out
}

#[derive(Clone, Debug)]
pub(crate) struct DamageRecord {
    pub(super) name: String,
    pub(super) short_id: Option<String>,
    pub(super) target_asset: Option<String>,
    pub(super) impact: ImpactRating,
    pub(super) linked_hazard: Option<String>,
    pub(super) safety_asil: Option<AsilLevel>,
}

pub(crate) fn collect_damage_scenarios(
    graph: &DefinitionGraph,
    hara_rows: &[HaraRow],
) -> Vec<DamageRecord> {
    let mut out = Vec::new();
    for elem in graph.generic_elements.values() {
        let is_dmg = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("DamageScenario"))
            || has_ann(graph, &elem.id, "damageScenario")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("damageScenario"));
        if !is_dmg {
            continue;
        }
        let kv = elem_member_kv(elem);
        let linked_hazard = kv.get("linkedhazard").cloned();
        let linked_asil = linked_hazard.as_deref().and_then(|lh| {
            hara_rows
                .iter()
                .find(|h| {
                    h.event_name.eq_ignore_ascii_case(lh)
                        || h.event_short_id
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                })
                .and_then(HaraRow::effective_asil)
        });
        let mut safety = kv
            .get("safetyimpact")
            .and_then(|s| ImpactLevel::parse_str(s))
            .unwrap_or(ImpactLevel::Negligible);
        if let Some(a) = linked_asil {
            safety = safety.max(ImpactLevel::from_asil(a));
        }
        let impact = ImpactRating {
            safety,
            financial: kv
                .get("financialimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            operational: kv
                .get("operationalimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            privacy: kv
                .get("privacyimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
        };
        out.push(DamageRecord {
            name: elem.name.clone(),
            short_id: elem.short_id.clone(),
            target_asset: kv.get("targetasset").cloned(),
            impact,
            linked_hazard,
            safety_asil: linked_asil,
        });
    }
    out
}

pub(crate) fn collect_cyber_goals(
    graph: &DefinitionGraph,
) -> Vec<(String, Option<String>, Option<CalLevel>)> {
    let mut out = Vec::new();
    for req in graph.requirements.values() {
        let is_cg = req
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityGoal"))
            || has_ann(graph, &req.id, "cyberGoal");
        if !is_cg {
            continue;
        }
        let mitigated_threat = req_attr_value(req, "mitigatedThreat");
        let cal = req_attr_value(req, "cal").and_then(|c| CalLevel::parse_str(&c));
        let lbl = match &req.short_id {
            Some(s) => format!("[{s}] {}", req.name),
            None => req.name.clone(),
        };
        out.push((lbl, mitigated_threat, cal));
    }
    out
}

pub(crate) fn extract_assets(graph: &DefinitionGraph) -> Vec<CyberAssetEntry> {
    let mut assets: BTreeMap<ElementId, CyberAssetEntry> = BTreeMap::new();

    // 1. Explicit `@Asset` annotations
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("Asset") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let name = kv
            .get("assetname")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        let entry_point = kv
            .get("entrypoint")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let props: Vec<String> = kv
            .get("properties")
            .map(|p| {
                p.split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["Integrity".to_string(), "Authenticity".to_string()]);
        let asil = asil_from_annotations(graph, &ann.target);
        assets.insert(
            ann.target.clone(),
            CyberAssetEntry {
                id: format!("ASSET-{}", assets.len() + 1),
                element_id: ann.target.clone(),
                name,
                asset_type: None,
                properties: props,
                entry_point,
                linked_safety_asil: asil,
                inferred: false,
            },
        );
    }

    // 2. `#asset` / `CyberAsset` parts or usages + auto-detected safety/boundary parts
    let mut consider_part = |id: &ElementId,
                             name: &str,
                             type_def: Option<&ElementId>,
                             is_explicit_asset: bool,
                             attrs: &[syssur_model::AttributeUsage]| {
        if assets.contains_key(id) {
            return;
        }
        let asil = asil_from_annotations(graph, id)
            .or_else(|| type_def.and_then(|td| asil_from_annotations(graph, td)));
        if !is_explicit_asset && asil.is_none_or(|a| a == AsilLevel::Qm) {
            return;
        }
        let entry_point = attrs.iter().any(|a| {
            a.name
                .trim()
                .trim_start_matches(":>>")
                .trim()
                .eq_ignore_ascii_case("entryPoint")
                && a.value_expr
                    .as_deref()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        });
        let props = attrs
            .iter()
            .find(|a| {
                a.name
                    .trim()
                    .trim_start_matches(":>>")
                    .trim()
                    .eq_ignore_ascii_case("protectedProperties")
            })
            .and_then(|a| a.value_expr.as_deref())
            .map(|v| {
                clean_value_token(v)
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["Integrity".to_string(), "Availability".to_string()]);

        assets.insert(
            id.clone(),
            CyberAssetEntry {
                id: format!("ASSET-{}", assets.len() + 1),
                element_id: id.clone(),
                name: name.to_string(),
                asset_type: type_def.map(|t| t.short_name().to_string()),
                properties: props,
                entry_point,
                linked_safety_asil: asil,
                inferred: !is_explicit_asset,
            },
        );
    };

    for pd in graph.part_defs.values() {
        for ch in &pd.parts {
            let is_exp = ch
                .type_def
                .as_ref()
                .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CyberAsset"))
                || has_ann(graph, &ch.id, "asset")
                || has_ann(graph, &ch.id, "Asset");
            consider_part(
                &ch.id,
                &ch.name,
                ch.type_def.as_ref(),
                is_exp,
                &ch.attributes,
            );
        }
    }
    for top in graph.top_level_parts.values() {
        let is_exp = top
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CyberAsset"))
            || has_ann(graph, &top.id, "asset")
            || has_ann(graph, &top.id, "Asset");
        consider_part(
            &top.id,
            &top.name,
            top.type_def.as_ref(),
            is_exp,
            &top.attributes,
        );
    }

    assets.into_values().collect()
}

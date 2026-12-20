use super::*;

/// Derives the complete ISO/SAE 21434 TARA report (assets, threats, Risk Value 1..5, CAL, Safety bridge).
pub fn generate_tara(graph: &DefinitionGraph) -> TaraReport {
    let hara_rows = extract_hara_rows(graph);
    let assets = extract_assets(graph);
    let controls = collect_controls(graph);
    let damages = collect_damage_scenarios(graph, &hara_rows);
    let goals = collect_cyber_goals(graph);

    let find_asset_asil = |asset_name: &str| -> Option<AsilLevel> {
        let q = asset_name.trim().rsplit("::").next().unwrap_or(asset_name);
        assets
            .iter()
            .find(|a| {
                a.name.eq_ignore_ascii_case(q)
                    || a.element_id.as_str() == asset_name
                    || a.asset_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case(q))
            })
            .and_then(|a| a.linked_safety_asil)
    };

    let mut threats = Vec::new();
    let mut covered_assets: BTreeSet<String> = BTreeSet::new();

    // 1. Explicit `#threatScenario` occurrence elements.
    let mut elem_ids: Vec<ElementId> = graph.generic_elements.keys().cloned().collect();
    elem_ids.sort();
    for eid in elem_ids {
        let Some(elem) = graph.generic_elements.get(&eid) else {
            continue;
        };
        let is_threat = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("ThreatScenario"))
            || has_ann(graph, &elem.id, "threatScenario")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("threatScenario"));
        if !is_threat {
            continue;
        }
        let kv = elem_member_kv(elem);
        let stride = kv
            .get("stride")
            .and_then(|s| StrideCategory::parse_str(s))
            .unwrap_or(StrideCategory::Tampering);
        let target_asset = kv
            .get("targetasset")
            .cloned()
            .unwrap_or_else(|| "VehicleSystem".to_string());
        let damage_ref = kv.get("targetdamage").cloned();
        let dmg_match = damage_ref
            .as_deref()
            .and_then(|dr| {
                damages.iter().find(|d| {
                    d.name.eq_ignore_ascii_case(dr)
                        || d.short_id
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(dr))
                })
            })
            .or_else(|| {
                damages.iter().find(|d| {
                    d.target_asset
                        .as_deref()
                        .is_some_and(|ta| ta.eq_ignore_ascii_case(&target_asset))
                })
            });

        let linked_hazard = kv
            .get("linkedhazard")
            .cloned()
            .or_else(|| dmg_match.and_then(|d| d.linked_hazard.clone()));
        let safety_asil = find_asset_asil(&target_asset)
            .or_else(|| dmg_match.and_then(|d| d.safety_asil))
            .or_else(|| {
                linked_hazard.as_deref().and_then(|lh| {
                    hara_rows
                        .iter()
                        .find(|h| {
                            h.event_name.eq_ignore_ascii_case(lh)
                                || h.event_short_id
                                    .as_deref()
                                    .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                        })
                        .and_then(HaraRow::effective_asil)
                })
            });

        let mut impact = dmg_match.map(|d| d.impact).unwrap_or_default();
        if let Some(a) = safety_asil {
            impact.safety = impact.safety.max(ImpactLevel::from_asil(a));
        }
        if let Some(s) = kv
            .get("safetyimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.safety = impact.safety.max(s);
        }
        if let Some(f) = kv
            .get("financialimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.financial = impact.financial.max(f);
        }
        if let Some(o) = kv
            .get("operationalimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.operational = impact.operational.max(o);
        }
        if let Some(p) = kv
            .get("privacyimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.privacy = impact.privacy.max(p);
        }
        let overall_impact = impact.overall();

        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feasibility = ap
            .map(FeasibilityLevel::from_potential)
            .or_else(|| {
                kv.get("feasibility")
                    .and_then(|s| FeasibilityLevel::parse_str(s))
            })
            .unwrap_or(FeasibilityLevel::Medium);
        let risk_value = compute_risk_value(overall_impact, feasibility);
        let cal = kv
            .get("cal")
            .and_then(|s| CalLevel::parse_str(s))
            .unwrap_or_else(|| compute_cal(overall_impact, feasibility));
        let treatment = kv
            .get("treatment")
            .and_then(|s| RiskTreatment::parse_str(s));
        let unece_r155 = kv
            .get("unecer155")
            .and_then(|s| UneceR155Category::parse_str(s));
        let cwe_id = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());

        let (matched_controls, matched_goal, reduction) = match_controls_and_goals(
            &ThreatControlQuery {
                threat_name: &elem.name,
                threat_short: elem.short_id.as_deref(),
                target_asset: &target_asset,
                cwe: cwe_id.as_deref(),
                unece: unece_r155,
                explicit_ctrl: kv.get("controlname").map(String::as_str),
            },
            &controls,
            &goals,
        );
        let residual_risk = if !matched_controls.is_empty() || matched_goal.is_some() {
            risk_value.saturating_sub(reduction.max(1)).max(1)
        } else {
            risk_value
        };

        let label = match &elem.short_id {
            Some(s) => format!("[{s}] {}", elem.name),
            None => elem.name.clone(),
        };
        covered_assets.insert(target_asset.to_ascii_lowercase());
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: elem.id.clone(),
            name: label,
            target_asset,
            stride,
            unece_r155,
            cwe_id,
            impact,
            overall_impact,
            attack_potential: ap,
            feasibility,
            risk_value,
            residual_risk,
            cal,
            treatment,
            controls: matched_controls,
            cyber_goal: matched_goal,
            linked_hazard,
            safety_asil,
            inferred: false,
            span: elem.span.clone(),
        });
    }

    // 2. `@Threat` metadata annotations on parts, ports, or actions.
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("Threat") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let stride = kv
            .get("stride")
            .and_then(|s| StrideCategory::parse_str(s))
            .unwrap_or(StrideCategory::Tampering);
        let target_asset = kv
            .get("targetasset")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        let linked_hazard = kv.get("linkedhazard").cloned().filter(|s| !s.is_empty());
        let safety_asil = find_asset_asil(&target_asset).or_else(|| {
            linked_hazard.as_deref().and_then(|lh| {
                hara_rows
                    .iter()
                    .find(|h| {
                        h.event_name.eq_ignore_ascii_case(lh)
                            || h.event_short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                    })
                    .and_then(HaraRow::effective_asil)
            })
        });
        let mut safety = kv
            .get("safetyimpact")
            .and_then(|s| ImpactLevel::parse_str(s))
            .unwrap_or(ImpactLevel::Negligible);
        if let Some(a) = safety_asil {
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
        let overall_impact = impact.overall();
        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feasibility = ap
            .map(FeasibilityLevel::from_potential)
            .or_else(|| {
                kv.get("feasibility")
                    .and_then(|s| FeasibilityLevel::parse_str(s))
            })
            .unwrap_or(FeasibilityLevel::Medium);
        let risk_value = compute_risk_value(overall_impact, feasibility);
        let cal = compute_cal(overall_impact, feasibility);
        let treatment = kv
            .get("treatment")
            .and_then(|s| RiskTreatment::parse_str(s));
        let unece_r155 = kv
            .get("unecer155")
            .and_then(|s| UneceR155Category::parse_str(s));
        let cwe_id = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());

        let (matched_controls, matched_goal, reduction) = match_controls_and_goals(
            &ThreatControlQuery {
                threat_name: ann.target.short_name(),
                threat_short: None,
                target_asset: &target_asset,
                cwe: cwe_id.as_deref(),
                unece: unece_r155,
                explicit_ctrl: kv.get("controlname").map(String::as_str),
            },
            &controls,
            &goals,
        );
        let residual_risk = if !matched_controls.is_empty() || matched_goal.is_some() {
            risk_value.saturating_sub(reduction.max(1)).max(1)
        } else {
            risk_value
        };

        covered_assets.insert(target_asset.to_ascii_lowercase());
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: ann.target.clone(),
            name: format!("{} @Threat({})", ann.target.short_name(), stride.label()),
            target_asset,
            stride,
            unece_r155,
            cwe_id,
            impact,
            overall_impact,
            attack_potential: ap,
            feasibility,
            risk_value,
            residual_risk,
            cal,
            treatment,
            controls: matched_controls,
            cyber_goal: matched_goal,
            linked_hazard,
            safety_asil,
            inferred: false,
            span: ann.span.clone(),
        });
    }

    // 3. Auto-infer baseline threats for uncovered entry-point / ASIL assets.
    for asset in &assets {
        let key = asset.name.to_ascii_lowercase();
        if covered_assets.contains(&key) {
            continue;
        }
        if !asset.entry_point && asset.linked_safety_asil.is_none_or(|a| a == AsilLevel::Qm) {
            continue;
        }
        let stride = if asset.entry_point {
            StrideCategory::Spoofing
        } else {
            StrideCategory::Tampering
        };
        let unece = if asset.entry_point {
            UneceR155Category::ExternalConnectivity435
        } else {
            UneceR155Category::VehicleDataCode436
        };
        let cwe = stride.default_cwe().to_string();
        let safety_impact = asset
            .linked_safety_asil
            .map(ImpactLevel::from_asil)
            .unwrap_or(ImpactLevel::Negligible);
        let impact = ImpactRating {
            safety: safety_impact,
            financial: ImpactLevel::Moderate,
            operational: ImpactLevel::Moderate,
            privacy: ImpactLevel::Negligible,
        };
        let overall = impact.overall();
        let feas = if asset.entry_point {
            FeasibilityLevel::High
        } else {
            FeasibilityLevel::Medium
        };
        let risk = compute_risk_value(overall, feas);
        let cal = compute_cal(overall, feas);
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: asset.element_id.clone(),
            name: format!("Inferred {} on {}", stride.label(), asset.name),
            target_asset: asset.name.clone(),
            stride,
            unece_r155: Some(unece),
            cwe_id: Some(cwe),
            impact,
            overall_impact: overall,
            attack_potential: None,
            feasibility: feas,
            risk_value: risk,
            residual_risk: risk,
            cal,
            treatment: None,
            controls: Vec::new(),
            cyber_goal: None,
            linked_hazard: None,
            safety_asil: asset.linked_safety_asil,
            inferred: true,
            span: Span::default(),
        });
    }

    let max_risk = threats.iter().map(|t| t.risk_value).max().unwrap_or(0);
    let critical_high_count = threats.iter().filter(|t| t.risk_value >= 4).count();
    let unmitigated_high_count = threats
        .iter()
        .filter(|t| {
            t.residual_risk >= 4
                && !matches!(
                    t.treatment,
                    Some(RiskTreatment::Retain | RiskTreatment::Share)
                )
        })
        .count();
    let safety_linked_count = threats.iter().filter(|t| t.safety_asil.is_some()).count();

    TaraReport {
        assets,
        threats,
        max_risk,
        critical_high_count,
        unmitigated_high_count,
        safety_linked_count,
    }
}

pub(crate) struct ThreatControlQuery<'a> {
    pub(super) threat_name: &'a str,
    pub(super) threat_short: Option<&'a str>,
    pub(super) target_asset: &'a str,
    pub(super) cwe: Option<&'a str>,
    pub(super) unece: Option<UneceR155Category>,
    pub(super) explicit_ctrl: Option<&'a str>,
}

pub(crate) fn match_controls_and_goals(
    q: &ThreatControlQuery<'_>,
    controls: &[ControlRecord],
    goals: &[(String, Option<String>, Option<CalLevel>)],
) -> (Vec<String>, Option<String>, u8) {
    let mut matched = Vec::new();
    let mut max_red = 0u8;

    let eq_any = |cand: &str, needle: &str| {
        cand.eq_ignore_ascii_case(needle)
            || cand
                .rsplit("::")
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(needle))
    };

    if let Some(ec) = q
        .explicit_ctrl
        .map(clean_value_token)
        .filter(|s| !s.is_empty())
    {
        matched.push(ec);
        max_red = max_red.max(2);
    }

    for c in controls {
        let by_threat = c.mitigated_threat.as_deref().is_some_and(|mt| {
            eq_any(mt, q.threat_name) || q.threat_short.is_some_and(|s| eq_any(mt, s))
        });
        let by_cwe = c
            .mitigated_cwe
            .as_deref()
            .is_some_and(|mc| q.cwe.is_some_and(|cw| mc.eq_ignore_ascii_case(cw)));
        let by_elem = c
            .target_elem
            .as_ref()
            .is_some_and(|id| eq_any(id.short_name(), q.target_asset));
        let by_unece = c.unece.is_some() && c.unece == q.unece;
        if by_threat || by_cwe || by_elem || by_unece {
            if !matched.contains(&c.mechanism) {
                matched.push(c.mechanism.clone());
            }
            max_red = max_red.max(c.risk_reduction);
        }
    }

    let matched_goal = goals
        .iter()
        .find(|(_, mt, _)| {
            mt.as_deref().is_some_and(|m| {
                eq_any(m, q.threat_name) || q.threat_short.is_some_and(|s| eq_any(m, s))
            })
        })
        .map(|(lbl, _, _)| lbl.clone());

    (matched, matched_goal, max_red)
}

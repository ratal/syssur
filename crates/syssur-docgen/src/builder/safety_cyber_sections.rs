use super::*;

pub(super) fn asil_tone(asil: Option<AsilLevel>) -> Tone {
    match asil {
        Some(AsilLevel::D | AsilLevel::C) => Tone::Danger,
        Some(AsilLevel::B | AsilLevel::A) => Tone::Warning,
        Some(AsilLevel::Qm) => Tone::Success,
        None => Tone::Neutral,
    }
}

pub(super) fn build_safety_section(
    ctx: &mut SectionBuildCtx<'_>,
    sec: &SectionSpec,
    blocks: &mut Vec<DocBlock>,
) {
    let hara = extract_hara_rows(ctx.graph);
    let decomp = evaluate_asil_decompositions_pure(ctx.graph);
    let fmea = generate_fmea(ctx.graph);
    let mission_hours = f64::from(sec.fta_mission_hours.unwrap_or(10_000));
    let fta = generate_fta(ctx.graph, mission_hours);

    let mut sub_idx = 0usize;

    // 1. HARA Table
    if !hara.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "HARA & Safety Goals (ISO 26262-3)".to_string(),
            anchor: format!("saf_hara_{}", ctx.chapter_num),
        });
        let rows: Vec<Vec<TableCell>> = hara
            .iter()
            .map(|h| {
                let asil = h.effective_asil();
                let asil_str = asil.map(|a| format!("{a:?}")).unwrap_or_else(|| "-".into());
                let sec_str = format!(
                    "{}/{}/{}",
                    h.severity.map(|v| format!("{v:?}")).unwrap_or("-".into()),
                    h.exposure.map(|v| format!("{v:?}")).unwrap_or("-".into()),
                    h.controllability
                        .map(|v| format!("{v:?}"))
                        .unwrap_or("-".into()),
                );
                vec![
                    TableCell::bold(&h.event_name),
                    TableCell::plain(h.malfunction.clone().unwrap_or_else(|| "-".into())),
                    TableCell::plain(sec_str),
                    TableCell::badge(asil_str, asil_tone(asil)),
                    TableCell::plain(h.safety_goal_name.clone().unwrap_or_else(|| "-".into())),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Hazardous Event".to_string(),
                "Malfunction".to_string(),
                "S/E/C".to_string(),
                "ASIL".to_string(),
                "Safety Goal".to_string(),
            ],
            rows,
            col_weights: vec![1.8, 1.8, 1.0, 0.8, 1.8],
        });
    }

    // 2. ASIL Decompositions
    if !decomp.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "ASIL Decomposition Verification (ISO 26262-9)".to_string(),
            anchor: format!("saf_decomp_{}", ctx.chapter_num),
        });
        let rows: Vec<Vec<TableCell>> = decomp
            .iter()
            .map(|d| {
                vec![
                    TableCell::bold(&d.source_element),
                    TableCell::badge(
                        format!("{:?}", d.original_asil),
                        asil_tone(Some(d.original_asil)),
                    ),
                    TableCell::plain(&d.formula),
                    TableCell::badge(
                        if d.overall_valid { "VALID" } else { "INVALID" },
                        if d.overall_valid {
                            Tone::Success
                        } else {
                            Tone::Danger
                        },
                    ),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Requirement".to_string(),
                "Original ASIL".to_string(),
                "Decomposition".to_string(),
                ctx.labels.col_status.to_string(),
            ],
            rows,
            col_weights: vec![1.8, 1.0, 2.8, 1.0],
        });
    }

    // 3. FMEA / FMECA Grid
    if !fmea.rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "FMEA / FMECA Grid".to_string(),
            anchor: format!("saf_fmea_{}", ctx.chapter_num),
        });
        let rows: Vec<Vec<TableCell>> = fmea
            .rows
            .iter()
            .map(|r| {
                let ap = r
                    .action_priority
                    .map(|a| format!("{a:?}"))
                    .unwrap_or_else(|| "-".into());
                let ap_tone = match ap.as_str() {
                    "High" => Tone::Danger,
                    "Medium" => Tone::Warning,
                    "Low" => Tone::Success,
                    _ => Tone::Neutral,
                };
                vec![
                    TableCell::bold(&r.element_name),
                    TableCell::plain(&r.failure_mode),
                    TableCell::plain(r.system_effect.clone().unwrap_or_else(|| "-".into())),
                    TableCell::plain(r.rpn.map(|v| v.to_string()).unwrap_or_else(|| "-".into())),
                    TableCell::badge(ap, ap_tone),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Element".to_string(),
                "Failure Mode".to_string(),
                "System Effect".to_string(),
                "RPN".to_string(),
                "AP".to_string(),
            ],
            rows,
            col_weights: vec![1.5, 1.8, 2.0, 0.7, 0.9],
        });
    }

    // 4. FTA Trees (Vector Figures + Minimal Cut Sets)
    if !fta.trees.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Fault Tree Analysis (FTA)".to_string(),
            anchor: format!("saf_fta_{}", ctx.chapter_num),
        });
        for tree in &fta.trees {
            let pmhf = tree
                .computed_pmhf_fit
                .map(|v| format!("{v:.2} FIT"))
                .unwrap_or_else(|| "N/A".into());
            blocks.push(DocBlock::Callout {
                title: format!("Top Event: {}", tree.top_event_name),
                body: format!(
                    "Computed PMHF: {pmhf} | Minimal Cut Sets: {} (SPF: {}, DPF: {})",
                    tree.minimal_cut_sets.len(),
                    tree.spf_count,
                    tree.dpf_count
                ),
                tone: match tree.pmhf_meets_target {
                    Some(true) => Tone::Success,
                    Some(false) => Tone::Danger,
                    None => Tone::Info,
                },
            });
            let fta_svg = format_fta_svg(tree);
            if let Some(fig) = ctx.next_figure(&format!("FTA — {}", tree.top_event_name), fta_svg)
            {
                blocks.push(DocBlock::Figure(fig));
            }
        }
    }

    if sub_idx == 0 {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    }
}

pub(super) fn build_cyber_section(ctx: &mut SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let tara = generate_tara(ctx.graph);
    let paths = generate_attack_paths(ctx.graph);
    let compliance = generate_compliance_report(ctx.graph);
    let mut sub_idx = 0usize;

    if !tara.threats.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "TARA Threat & Risk Matrix (ISO/SAE 21434)".to_string(),
            anchor: format!("cyb_tara_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::KpiGrid {
            items: vec![
                KpiCard {
                    label: "Cyber Assets".to_string(),
                    value: tara.assets.len().to_string(),
                    tone: Tone::Info,
                },
                KpiCard {
                    label: "Threats".to_string(),
                    value: tara.threats.len().to_string(),
                    tone: Tone::Info,
                },
                KpiCard {
                    label: "Critical/High".to_string(),
                    value: tara.critical_high_count.to_string(),
                    tone: if tara.critical_high_count > 0 {
                        Tone::Danger
                    } else {
                        Tone::Success
                    },
                },
                KpiCard {
                    label: "Max Risk".to_string(),
                    value: format!("{}/5", tara.max_risk),
                    tone: if tara.max_risk >= 4 {
                        Tone::Danger
                    } else if tara.max_risk >= 3 {
                        Tone::Warning
                    } else {
                        Tone::Success
                    },
                },
            ],
        });

        let rows: Vec<Vec<TableCell>> = tara
            .threats
            .iter()
            .map(|t| {
                let r_tone = if t.risk_value >= 4 {
                    Tone::Danger
                } else if t.risk_value >= 3 {
                    Tone::Warning
                } else {
                    Tone::Success
                };
                vec![
                    TableCell::bold(&t.name),
                    TableCell::plain(&t.target_asset),
                    TableCell::plain(format!("{:?}", t.stride)),
                    TableCell::plain(t.cwe_id.clone().unwrap_or_else(|| "-".into())),
                    TableCell::badge(format!("R{} ({:?})", t.risk_value, t.cal), r_tone),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Threat Scenario".to_string(),
                "Asset".to_string(),
                "STRIDE".to_string(),
                "CWE".to_string(),
                "Risk / CAL".to_string(),
            ],
            rows,
            col_weights: vec![2.0, 1.4, 1.2, 1.0, 1.2],
        });
    }

    if !paths.trees.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Attack Trees & Paths".to_string(),
            anchor: format!("cyb_trees_{}", ctx.chapter_num),
        });
        for tree in &paths.trees {
            let svg = format_attack_tree_svg(tree);
            if let Some(fig) = ctx.next_figure(&format!("Attack Tree — {}", tree.title), svg) {
                blocks.push(DocBlock::Figure(fig));
            }
        }
    }

    if !compliance.unece_coverage.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "UNECE R155 Compliance Coverage".to_string(),
            anchor: format!("cyb_r155_{}", ctx.chapter_num),
        });
        let rows: Vec<Vec<TableCell>> = compliance
            .unece_coverage
            .iter()
            .map(|r| {
                let covered = r.mitigated_count > 0;
                vec![
                    TableCell::bold(&r.code),
                    TableCell::plain(&r.title),
                    TableCell::plain(format!("{}/{}", r.mitigated_count, r.threat_count)),
                    TableCell::badge(
                        &r.status,
                        if covered {
                            Tone::Success
                        } else {
                            Tone::Warning
                        },
                    ),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "R155".to_string(),
                "Category".to_string(),
                "Mitigated".to_string(),
                ctx.labels.col_status.to_string(),
            ],
            rows,
            col_weights: vec![1.0, 2.8, 1.0, 1.0],
        });
    }

    if sub_idx == 0 {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    }
}

pub(super) fn build_variability_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let model = extract_variability_model(ctx.graph);
    if model.points.is_empty() && model.constraints.is_empty() && model.configurations.is_empty() {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
        return;
    }

    if !model.points.is_empty() {
        let rows: Vec<Vec<TableCell>> = model
            .points
            .iter()
            .map(|vp| {
                let vars = vp
                    .variants
                    .iter()
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                vec![
                    TableCell::bold(&vp.name),
                    TableCell::plain(&vp.owner_context),
                    TableCell::plain(format!("{:?}", vp.discipline)),
                    TableCell::plain(vars),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Variation Point".to_string(),
                "Owner".to_string(),
                "Discipline".to_string(),
                "Variants".to_string(),
            ],
            rows,
            col_weights: vec![1.6, 1.4, 1.2, 2.8],
        });
    }

    if !model.constraints.is_empty() {
        let rows: Vec<Vec<TableCell>> = model
            .constraints
            .iter()
            .map(|c| {
                vec![
                    TableCell::bold(&c.name),
                    TableCell::badge(c.kind.label(), Tone::Info),
                    TableCell::plain(&c.expression),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_kind.to_string(),
                "Expression".to_string(),
            ],
            rows,
            col_weights: vec![1.6, 1.2, 3.6],
        });
    }
}

pub(super) fn sanitize_anchor(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

/// Reads width and height directly from a standard PNG IHDR chunk (first 24 bytes).
pub(crate) fn decode_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[0..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

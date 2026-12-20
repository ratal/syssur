use super::*;

pub(super) fn build_custom_markdown(sec: &SectionSpec, blocks: &mut Vec<DocBlock>) {
    let raw = sec.body.as_deref().unwrap_or("").trim();
    if raw.is_empty() {
        return;
    }
    let mut bullets: Vec<String> = Vec::new();
    let flush_bullets = |bullets: &mut Vec<String>, blocks: &mut Vec<DocBlock>| {
        if !bullets.is_empty() {
            blocks.push(DocBlock::BulletList {
                items: std::mem::take(bullets),
            });
        }
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_bullets(&mut bullets, blocks);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            flush_bullets(&mut bullets, blocks);
            blocks.push(DocBlock::Heading {
                level: 3,
                number: String::new(),
                text: h.trim().to_string(),
                anchor: sanitize_anchor(h),
            });
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            flush_bullets(&mut bullets, blocks);
            blocks.push(DocBlock::Heading {
                level: 2,
                number: String::new(),
                text: h.trim().to_string(),
                anchor: sanitize_anchor(h),
            });
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            bullets.push(item.trim().to_string());
        } else {
            flush_bullets(&mut bullets, blocks);
            blocks.push(DocBlock::Paragraph {
                text: trimmed.to_string(),
                bold: false,
                italic: false,
            });
        }
    }
    flush_bullets(&mut bullets, blocks);
}

pub(super) fn build_executive_summary(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let g = ctx.graph;
    let pkgs = g
        .packages
        .values()
        .filter(|p| ctx.scope.allows_package(&p.name, p.is_library))
        .count();
    let parts = g
        .part_defs
        .values()
        .filter(|p| ctx.scope.allows_id(&p.id))
        .count();
    let ports = g
        .port_defs
        .values()
        .filter(|p| ctx.scope.allows_id(&p.id))
        .count();
    let reqs: Vec<_> = g
        .requirements
        .values()
        .filter(|r| ctx.scope.allows_id(&r.id))
        .collect();
    let satisfied_reqs = reqs
        .iter()
        .filter(|r| {
            g.trace_links
                .iter()
                .any(|l| l.kind == RelationshipKind::Satisfy && l.requirement == r.id)
        })
        .count();
    let verified_reqs = reqs
        .iter()
        .filter(|r| {
            g.trace_links
                .iter()
                .any(|l| l.kind == RelationshipKind::Verify && l.requirement == r.id)
        })
        .count();
    let errors = g
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let warnings = g
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .count();
    let violated = g
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Violated))
        .count();
    let suspect = analyze_suspect_links(g).total_suspect_count();

    let sat_pct = if reqs.is_empty() {
        100
    } else {
        (satisfied_reqs * 100) / reqs.len()
    };
    let ver_pct = if reqs.is_empty() {
        100
    } else {
        (verified_reqs * 100) / reqs.len()
    };

    blocks.push(DocBlock::KpiGrid {
        items: vec![
            KpiCard {
                label: "Packages".to_string(),
                value: pkgs.to_string(),
                tone: Tone::Info,
            },
            KpiCard {
                label: "Parts / Ports".to_string(),
                value: format!("{parts} / {ports}"),
                tone: Tone::Info,
            },
            KpiCard {
                label: "Requirements".to_string(),
                value: format!("{} (Sat {sat_pct}% / Ver {ver_pct}%)", reqs.len()),
                tone: if reqs.is_empty() || (sat_pct == 100 && ver_pct == 100) {
                    Tone::Success
                } else {
                    Tone::Warning
                },
            },
            KpiCard {
                label: "Diagnostics".to_string(),
                value: format!("{errors} err / {warnings} warn"),
                tone: if errors > 0 {
                    Tone::Danger
                } else if warnings > 0 {
                    Tone::Warning
                } else {
                    Tone::Success
                },
            },
        ],
    });

    if violated > 0 || suspect > 0 {
        blocks.push(DocBlock::Callout {
            title: "Engineering Alerts".to_string(),
            body: format!(
                "Violated constraints: {violated} | Suspect traceability links: {suspect}"
            ),
            tone: if violated > 0 {
                Tone::Danger
            } else {
                Tone::Warning
            },
        });
    }

    // Package overview table
    let mut rows = Vec::new();
    for pkg in g.packages.values() {
        if !ctx.scope.allows_package(&pkg.name, pkg.is_library) {
            continue;
        }
        let prefix = format!("{}::", pkg.name);
        let p_cnt = g
            .part_defs
            .keys()
            .filter(|id| id.as_str().starts_with(&prefix))
            .count();
        let r_cnt = g
            .requirements
            .keys()
            .filter(|id| id.as_str().starts_with(&prefix))
            .count();
        let v_cnt = g
            .views
            .keys()
            .filter(|id| id.as_str().starts_with(&prefix))
            .count();
        rows.push(vec![
            TableCell::bold(&pkg.name),
            TableCell::plain(p_cnt.to_string()),
            TableCell::plain(r_cnt.to_string()),
            TableCell::plain(v_cnt.to_string()),
            TableCell::plain(pkg.span.file.clone()),
        ]);
    }
    if !rows.is_empty() {
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_package.to_string(),
                "Part Defs".to_string(),
                "Requirements".to_string(),
                "Views".to_string(),
                "File".to_string(),
            ],
            rows,
            col_weights: vec![2.2, 0.9, 1.0, 0.8, 2.0],
        });
    }
}

pub(super) fn view_kind_matches_filter(kind: ViewKind, filters: &[String]) -> bool {
    if filters.is_empty() {
        return true;
    }
    let tag = match kind {
        ViewKind::General => "general",
        ViewKind::Interconnection => "interconnection",
        ViewKind::ActionFlow => "action",
        ViewKind::StateTransition => "state",
        ViewKind::Sequence => "sequence",
        ViewKind::Grid => "grid",
        ViewKind::Browser => "browser",
        ViewKind::Geometry => "geometry",
    };
    filters
        .iter()
        .any(|f| f.trim().to_ascii_lowercase().contains(tag))
}

pub(super) fn build_diagrams_section(
    ctx: &mut SectionBuildCtx<'_>,
    sec: &SectionSpec,
    blocks: &mut Vec<DocBlock>,
) {
    let all_views = list_exportable_views(ctx.graph);
    let max_count = ctx.spec.scope.max_diagram_count.unwrap_or(usize::MAX);
    let mut emitted = 0usize;

    for (name, scope, kind) in all_views {
        if emitted >= max_count {
            break;
        }
        if !view_kind_matches_filter(kind, &sec.view_kinds) {
            continue;
        }
        if !ctx.spec.scope.views.is_empty() && !ctx.spec.scope.views.iter().any(|v| v == &name) {
            continue;
        }
        match &scope {
            syssur_export::ViewScope::SysmlView(vid) | syssur_export::ViewScope::AdHocRoot(vid) => {
                if !ctx.scope.allows_id(vid) {
                    continue;
                }
            }
            syssur_export::ViewScope::Workspace => {}
        }

        let scene =
            build_scene_for_scope_with_direction(ctx.graph, &scope, kind, None, name.clone());
        if scene.layout.nodes.is_empty() {
            continue;
        }
        let svg_source = export_svg(
            &scene,
            &SvgOptions {
                theme: ctx.spec.theme.diagram_theme,
                padding: 24.0,
            },
        );
        if let Some(fig) = ctx.next_figure(&name, svg_source) {
            emitted += 1;
            blocks.push(DocBlock::Heading {
                level: 2,
                number: format!("{}.{}", ctx.chapter_num, emitted),
                text: name.clone(),
                anchor: format!("diag_{}_{}", ctx.chapter_num, emitted),
            });
            blocks.push(DocBlock::Figure(fig));
        }
    }

    if emitted == 0 {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    }
}

pub(super) fn build_architecture_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let mut rows = Vec::new();
    for pdef in ctx.graph.part_defs.values() {
        if !ctx.scope.allows_id(&pdef.id) {
            continue;
        }
        let pkg = ScopeFilter::root_package_of(&pdef.id);
        let specs = pdef
            .specializes
            .iter()
            .map(|s| s.short_name())
            .collect::<Vec<_>>()
            .join(", ");
        let ports = pdef
            .ports
            .iter()
            .map(|p| {
                let t = p
                    .port_def
                    .as_ref()
                    .map(|d| format!(" : {}", d.short_name()))
                    .unwrap_or_default();
                format!("{}{t}", p.name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        let attrs = pdef.attributes.join("; ");
        let subparts = pdef
            .parts
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");

        let mut details = Vec::new();
        if !specs.is_empty() {
            details.push(format!(":> {specs}"));
        }
        if !subparts.is_empty() {
            details.push(format!("Parts: {subparts}"));
        }
        if !ports.is_empty() {
            details.push(format!("Ports: {ports}"));
        }
        if !attrs.is_empty() {
            details.push(format!("Attrs: {attrs}"));
        }

        rows.push(vec![
            TableCell::bold(&pdef.name),
            TableCell::plain(pkg),
            TableCell::plain(pdef.parts.len().to_string()),
            TableCell::plain(pdef.ports.len().to_string()),
            TableCell::plain(details.join(" | ")),
        ]);
    }

    if rows.is_empty() {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    } else {
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_package.to_string(),
                "Parts".to_string(),
                "Ports".to_string(),
                ctx.labels.col_details.to_string(),
            ],
            rows,
            col_weights: vec![1.6, 1.2, 0.6, 0.6, 3.2],
        });
    }
}

pub(super) fn build_icd_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let mut sub_idx = 0usize;

    // 1. Port Definitions
    let mut port_rows = Vec::new();
    for pdef in ctx.graph.port_defs.values() {
        if !ctx.scope.allows_id(&pdef.id) {
            continue;
        }
        port_rows.push(vec![
            TableCell::bold(&pdef.name),
            TableCell::plain(ScopeFilter::root_package_of(&pdef.id)),
            TableCell::plain(format!("{:?}", pdef.direction)),
            TableCell::plain(pdef.item_type.clone().unwrap_or_else(|| "-".to_string())),
            TableCell::plain(pdef.features.join("; ")),
        ]);
    }
    if !port_rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Port Definitions".to_string(),
            anchor: format!("icd_ports_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_package.to_string(),
                "Direction".to_string(),
                "Item Type".to_string(),
                ctx.labels.col_details.to_string(),
            ],
            rows: port_rows,
            col_weights: vec![1.6, 1.2, 0.9, 1.3, 2.4],
        });
    }

    // 2. Connections, Flows & Allocations
    let mut conn_rows = Vec::new();
    for c in &ctx.graph.connections {
        if !ctx.scope.allows_id(&c.owner_scope) {
            continue;
        }
        let iface = c
            .interface_def
            .as_ref()
            .map(|i| i.short_name().to_string())
            .unwrap_or_else(|| "-".to_string());
        conn_rows.push(vec![
            TableCell::bold(c.name.clone().unwrap_or_else(|| "-".to_string())),
            TableCell::plain(format!("{:?}", c.kind)),
            TableCell::plain(&c.source_path),
            TableCell::plain(&c.target_path),
            TableCell::plain(iface),
        ]);
    }
    if !conn_rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Connections, Flows & Allocations".to_string(),
            anchor: format!("icd_conns_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_kind.to_string(),
                ctx.labels.col_source.to_string(),
                ctx.labels.col_target.to_string(),
                "Interface".to_string(),
            ],
            rows: conn_rows,
            col_weights: vec![1.2, 1.0, 2.0, 2.0, 1.2],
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

pub(super) fn build_behavior_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let mut sub_idx = 0usize;

    // 1. State Machines
    let mut sm_rows = Vec::new();
    for st in ctx.graph.states.values() {
        if !ctx.scope.allows_id(&st.id) {
            continue;
        }
        let child_names = st
            .children
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let trans_cnt = ctx
            .graph
            .transitions
            .iter()
            .filter(|t| t.owner_scope == st.id)
            .count();
        sm_rows.push(vec![
            TableCell::bold(&st.name),
            TableCell::plain(if st.is_parallel {
                "state def (parallel)"
            } else if st.is_def {
                "state def"
            } else {
                "state"
            }),
            TableCell::plain(child_names),
            TableCell::plain(trans_cnt.to_string()),
        ]);
    }
    if !sm_rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "State Machines".to_string(),
            anchor: format!("beh_sm_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_kind.to_string(),
                "States".to_string(),
                "Transitions".to_string(),
            ],
            rows: sm_rows,
            col_weights: vec![1.6, 1.2, 3.0, 0.9],
        });
    }

    // 2. Actions
    let mut act_rows = Vec::new();
    for act in ctx.graph.actions.values() {
        if !ctx.scope.allows_id(&act.id) {
            continue;
        }
        let steps = act
            .children
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let params = act
            .params
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        act_rows.push(vec![
            TableCell::bold(&act.name),
            TableCell::plain(if act.is_def { "action def" } else { "action" }),
            TableCell::plain(params),
            TableCell::plain(steps),
        ]);
    }
    if !act_rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Activities & Actions".to_string(),
            anchor: format!("beh_act_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_kind.to_string(),
                "Parameters".to_string(),
                "Sub-actions".to_string(),
            ],
            rows: act_rows,
            col_weights: vec![1.6, 1.0, 1.5, 2.8],
        });
    }

    // 3. Sequences & Use Cases
    let mut seq_rows = Vec::new();
    for seq in ctx.graph.sequences.values() {
        if !ctx.scope.allows_id(&seq.id) {
            continue;
        }
        let lls = seq
            .lifelines
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        seq_rows.push(vec![
            TableCell::bold(&seq.name),
            TableCell::plain("Sequence"),
            TableCell::plain(lls),
            TableCell::plain(format!("{} message(s)", seq.messages.len())),
        ]);
    }
    for el in ctx.graph.generic_elements.values() {
        if el.kind == SysmlElementKind::UseCase && ctx.scope.allows_id(&el.id) {
            seq_rows.push(vec![
                TableCell::bold(&el.name),
                TableCell::plain("UseCase"),
                TableCell::plain(ScopeFilter::root_package_of(&el.id)),
                TableCell::plain(el.doc.clone().unwrap_or_default()),
            ]);
        }
    }
    if !seq_rows.is_empty() {
        sub_idx += 1;
        blocks.push(DocBlock::Heading {
            level: 2,
            number: format!("{}.{sub_idx}", ctx.chapter_num),
            text: "Interactions & Use Cases".to_string(),
            anchor: format!("beh_seq_{}", ctx.chapter_num),
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_name.to_string(),
                ctx.labels.col_kind.to_string(),
                "Participants / Scope".to_string(),
                ctx.labels.col_details.to_string(),
            ],
            rows: seq_rows,
            col_weights: vec![1.6, 1.0, 2.0, 2.4],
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

pub(super) fn build_requirements_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let req_rep = analyze_requirements(ctx.graph);
    let suspect_rep = analyze_suspect_links(ctx.graph);
    let quality_by_id: BTreeMap<ElementId, u8> = req_rep
        .items
        .iter()
        .map(|it| (it.id.clone(), it.quality_score))
        .collect();

    let mut rows = Vec::new();
    for req in ctx.graph.requirements.values() {
        if !ctx.scope.allows_id(&req.id) {
            continue;
        }
        let sid = req.short_id.clone().unwrap_or_else(|| "-".to_string());
        let text = req
            .doc
            .as_deref()
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ");
        let q = quality_by_id.get(&req.id).copied();
        let q_cell = match q {
            Some(score) if score >= 80 => TableCell::badge(format!("{score}/100"), Tone::Success),
            Some(score) if score >= 50 => TableCell::badge(format!("{score}/100"), Tone::Warning),
            Some(score) => TableCell::badge(format!("{score}/100"), Tone::Danger),
            None => TableCell::plain("-"),
        };
        let susp_cell = match suspect_rep.impacted_elements.get(&req.id) {
            Some(SuspectStatus::DirectSuspect) => TableCell::badge("SUSPECT", Tone::Danger),
            Some(SuspectStatus::TransitiveSuspect) => TableCell::badge("TRANSITIVE", Tone::Warning),
            _ => TableCell::badge("OK", Tone::Success),
        };
        rows.push(vec![
            TableCell::bold(sid),
            TableCell::bold(&req.name),
            TableCell::plain(text),
            q_cell,
            susp_cell,
        ]);
    }

    if rows.is_empty() {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    } else {
        blocks.push(DocBlock::KpiGrid {
            items: vec![
                KpiCard {
                    label: "Total Requirements".to_string(),
                    value: rows.len().to_string(),
                    tone: Tone::Info,
                },
                KpiCard {
                    label: "Avg Quality Score".to_string(),
                    value: format!("{}/100", req_rep.avg_quality_score),
                    tone: if req_rep.avg_quality_score >= 75 {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                },
                KpiCard {
                    label: "Duplicate IDs".to_string(),
                    value: req_rep.duplicate_id_count.to_string(),
                    tone: if req_rep.duplicate_id_count > 0 {
                        Tone::Danger
                    } else {
                        Tone::Success
                    },
                },
                KpiCard {
                    label: "Suspect Links".to_string(),
                    value: suspect_rep.total_suspect_count().to_string(),
                    tone: if suspect_rep.total_suspect_count() > 0 {
                        Tone::Warning
                    } else {
                        Tone::Success
                    },
                },
            ],
        });
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_id.to_string(),
                ctx.labels.col_name.to_string(),
                ctx.labels.col_text.to_string(),
                ctx.labels.col_quality.to_string(),
                ctx.labels.col_suspect.to_string(),
            ],
            rows,
            col_weights: vec![0.9, 1.5, 3.4, 0.8, 0.9],
        });
    }
}

pub(super) fn build_traceability_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let mut rows = Vec::new();
    for req in ctx.graph.requirements.values() {
        if !ctx.scope.allows_id(&req.id) {
            continue;
        }
        let sat: Vec<String> = ctx
            .graph
            .trace_links
            .iter()
            .filter(|l| l.kind == RelationshipKind::Satisfy && l.requirement == req.id)
            .map(|l| l.target.clone())
            .collect();
        let ver: Vec<String> = ctx
            .graph
            .trace_links
            .iter()
            .filter(|l| l.kind == RelationshipKind::Verify && l.requirement == req.id)
            .map(|l| l.target.clone())
            .collect();
        let status_cell = if !sat.is_empty() && !ver.is_empty() {
            TableCell::badge("COVERED", Tone::Success)
        } else if !sat.is_empty() || !ver.is_empty() {
            TableCell::badge("PARTIAL", Tone::Warning)
        } else {
            TableCell::badge("GAP", Tone::Danger)
        };
        rows.push(vec![
            TableCell::bold(req.short_id.clone().unwrap_or_else(|| req.name.clone())),
            TableCell::plain(&req.name),
            TableCell::plain(if sat.is_empty() {
                "-".to_string()
            } else {
                sat.join(", ")
            }),
            TableCell::plain(if ver.is_empty() {
                "-".to_string()
            } else {
                ver.join(", ")
            }),
            status_cell,
        ]);
    }

    if rows.is_empty() {
        blocks.push(DocBlock::Paragraph {
            text: ctx.labels.empty_section.to_string(),
            bold: false,
            italic: true,
        });
    } else {
        blocks.push(DocBlock::Table {
            headers: vec![
                ctx.labels.col_id.to_string(),
                ctx.labels.col_name.to_string(),
                ctx.labels.col_satisfied_by.to_string(),
                ctx.labels.col_verified_by.to_string(),
                ctx.labels.col_status.to_string(),
            ],
            rows,
            col_weights: vec![1.0, 1.5, 2.0, 2.0, 1.0],
        });
    }
}

pub(super) fn build_verification_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
    let pass = ctx
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Satisfied))
        .count();
    let fail = ctx
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Violated))
        .count();
    let undecided = ctx
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Undecided(_)))
        .count();

    blocks.push(DocBlock::KpiGrid {
        items: vec![
            KpiCard {
                label: "Satisfied".to_string(),
                value: pass.to_string(),
                tone: Tone::Success,
            },
            KpiCard {
                label: "Violated".to_string(),
                value: fail.to_string(),
                tone: if fail > 0 {
                    Tone::Danger
                } else {
                    Tone::Success
                },
            },
            KpiCard {
                label: "Undecided".to_string(),
                value: undecided.to_string(),
                tone: if undecided > 0 {
                    Tone::Warning
                } else {
                    Tone::Neutral
                },
            },
            KpiCard {
                label: "Diagnostics".to_string(),
                value: ctx.graph.diagnostics.len().to_string(),
                tone: if ctx
                    .graph
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == DiagnosticSeverity::Error)
                {
                    Tone::Danger
                } else {
                    Tone::Info
                },
            },
        ],
    });

    if !ctx.graph.verdicts.is_empty() {
        let rows: Vec<Vec<TableCell>> = ctx
            .graph
            .verdicts
            .iter()
            .map(|v| {
                let (st_txt, tone, note) = match &v.status {
                    VerificationStatus::Satisfied => ("PASS", Tone::Success, String::new()),
                    VerificationStatus::Violated => ("FAIL", Tone::Danger, String::new()),
                    VerificationStatus::Undecided(r) => ("UNDECIDED", Tone::Warning, r.clone()),
                };
                vec![
                    TableCell::bold(&v.name),
                    TableCell::plain(v.context.clone().unwrap_or_else(|| "-".to_string())),
                    TableCell::badge(st_txt, tone),
                    TableCell::plain(note),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Constraint".to_string(),
                "Context".to_string(),
                ctx.labels.col_status.to_string(),
                ctx.labels.col_details.to_string(),
            ],
            rows,
            col_weights: vec![1.8, 1.6, 1.0, 2.4],
        });
    }

    if !ctx.graph.diagnostics.is_empty() {
        let d_rows: Vec<Vec<TableCell>> = ctx
            .graph
            .diagnostics
            .iter()
            .take(50)
            .map(|d| {
                let tone = match d.severity {
                    DiagnosticSeverity::Error => Tone::Danger,
                    DiagnosticSeverity::Warning => Tone::Warning,
                    DiagnosticSeverity::Info | DiagnosticSeverity::Hint => Tone::Info,
                };
                vec![
                    TableCell::badge(format!("{:?}", d.severity).to_uppercase(), tone),
                    TableCell::plain(d.span.file.clone()),
                    TableCell::plain(&d.message),
                ]
            })
            .collect();
        blocks.push(DocBlock::Table {
            headers: vec![
                "Severity".to_string(),
                "File".to_string(),
                "Message".to_string(),
            ],
            rows: d_rows,
            col_weights: vec![0.9, 1.6, 4.0],
        });
    }
}

//! Builds a format-agnostic `DocumentIR` from a SysML v2 `DefinitionGraph`,
//! a declarative `DocumentSpec`, and optional runtime assets (logo, CJK font).

use crate::i18n::DocLabels;
use crate::ir::{
    DocBlock, DocFigure, DocMetadata, DocSection, DocumentIR, KpiCard, RasterImage, TableCell, Tone,
};
use crate::spec::{DocScope, DocumentSpec, SectionKind, SectionSpec};
use crate::{DocGenError, GenerateAssets};
use std::collections::{BTreeMap, BTreeSet};
use syssur_export::{
    build_scene_for_scope_with_direction, export_svg, list_exportable_views, parse_svg_tree,
    rasterize_svg_to_png_with_size, SvgOptions,
};
use syssur_lang::cyber::{
    format_attack_tree_svg, generate_attack_paths, generate_compliance_report, generate_tara,
};
use syssur_lang::req_engineering::analyze_requirements;
use syssur_lang::safety::{extract_hara_rows, AsilLevel};
use syssur_lang::safety_analysis::{format_fta_svg, generate_fmea, generate_fta};
use syssur_lang::safety_smt::evaluate_asil_decompositions_pure;
use syssur_lang::suspect::{analyze_suspect_links, SuspectStatus};
use syssur_lang::variability::extract_variability_model;
use syssur_model::{
    DefinitionGraph, DiagnosticSeverity, ElementId, RelationshipKind, SysmlElementKind,
    VerificationStatus, ViewKind,
};

pub fn build_document_ir(
    graph: &DefinitionGraph,
    spec: &DocumentSpec,
    assets: &GenerateAssets,
    generate_docx_png_fallback: bool,
) -> Result<DocumentIR, DocGenError> {
    let labels = spec.locale.labels();
    let logo_png = assets.logo_png.as_deref().and_then(|bytes| {
        decode_png_dimensions(bytes).map(|(width, height)| RasterImage {
            width,
            height,
            png_bytes: bytes.to_vec(),
        })
    });

    let mut include_cover = false;
    let mut include_toc = false;
    let mut sections: Vec<DocSection> = Vec::new();
    let mut chapter_num = 0usize;
    let mut figure_num = 0usize;

    let scope_filter = ScopeFilter::from_graph(graph, &spec.scope);

    // Precompute compact executive summary text for cover / {{summary}} corporate placeholder.
    let pkg_count = graph
        .packages
        .values()
        .filter(|p| scope_filter.allows_package(&p.name, p.is_library))
        .count();
    let part_count = graph
        .part_defs
        .values()
        .filter(|p| scope_filter.allows_id(&p.id))
        .count();
    let req_count = graph
        .requirements
        .values()
        .filter(|r| scope_filter.allows_id(&r.id))
        .count();
    let err_count = graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let executive_summary_text = format!(
        "{pkg_count} package(s), {part_count} part definition(s), {req_count} requirement(s), {} diagram view(s), {err_count} error(s).",
        graph.views.len()
    );

    for sec in &spec.sections {
        if !sec.enabled {
            continue;
        }
        match sec.kind {
            SectionKind::CoverPage => {
                include_cover = true;
                continue;
            }
            SectionKind::TableOfContents => {
                include_toc = true;
                continue;
            }
            _ => {}
        }

        chapter_num += 1;
        let num_str = chapter_num.to_string();
        let title = sec.resolved_title(spec.locale);
        let anchor = format!("sec_{}_{}", chapter_num, sanitize_anchor(sec.resolved_id()));

        let mut blocks = vec![DocBlock::Heading {
            level: 1,
            number: num_str.clone(),
            text: title.clone(),
            anchor,
        }];

        let mut ctx = SectionBuildCtx {
            graph,
            spec,
            assets,
            labels,
            scope: &scope_filter,
            chapter_num,
            figure_num: &mut figure_num,
            generate_docx_png_fallback,
        };

        match sec.kind {
            SectionKind::CoverPage | SectionKind::TableOfContents => {}
            SectionKind::CustomMarkdown => {
                build_custom_markdown(sec, &mut blocks);
            }
            SectionKind::ExecutiveSummary => {
                build_executive_summary(&ctx, &mut blocks);
            }
            SectionKind::Diagrams => {
                build_diagrams_section(&mut ctx, sec, &mut blocks);
            }
            SectionKind::ArchitectureCatalog => {
                build_architecture_section(&ctx, &mut blocks);
            }
            SectionKind::InterfaceControl => {
                build_icd_section(&ctx, &mut blocks);
            }
            SectionKind::BehaviorCatalog => {
                build_behavior_section(&ctx, &mut blocks);
            }
            SectionKind::RequirementsTable => {
                build_requirements_section(&ctx, &mut blocks);
            }
            SectionKind::TraceabilityMatrix => {
                build_traceability_section(&ctx, &mut blocks);
            }
            SectionKind::VerificationReport => {
                build_verification_section(&ctx, &mut blocks);
            }
            SectionKind::SafetyCaseIso26262 => {
                build_safety_section(&mut ctx, sec, &mut blocks);
            }
            SectionKind::CyberTaraIso21434 => {
                build_cyber_section(&mut ctx, &mut blocks);
            }
            SectionKind::VariabilityMbple => {
                build_variability_section(&ctx, &mut blocks);
            }
        }

        sections.push(DocSection {
            id: sec.resolved_id().to_string(),
            number: num_str,
            title,
            blocks,
        });
    }

    Ok(DocumentIR {
        metadata: DocMetadata {
            title: spec.title.clone(),
            subtitle: spec.subtitle.clone(),
            doc_id: spec.doc_id.clone(),
            version: spec.version.clone(),
            author: spec.author.clone(),
            date: spec.date.clone(),
            project_name: spec.project_name.clone(),
            classification: spec.classification.clone(),
            locale: spec.locale,
            logo_png,
        },
        include_cover,
        include_toc,
        executive_summary_text,
        sections,
    })
}

struct SectionBuildCtx<'a> {
    graph: &'a DefinitionGraph,
    spec: &'a DocumentSpec,
    assets: &'a GenerateAssets,
    labels: DocLabels,
    scope: &'a ScopeFilter,
    chapter_num: usize,
    figure_num: &'a mut usize,
    generate_docx_png_fallback: bool,
}

impl<'a> SectionBuildCtx<'a> {
    fn next_figure(&mut self, caption_title: &str, svg_source: String) -> Option<DocFigure> {
        let extra_font = self.assets.cjk_font_bytes.as_deref();
        let (width, height, fallback_png) = if self.generate_docx_png_fallback {
            match rasterize_svg_to_png_with_size(&svg_source, 1.0, extra_font) {
                Ok((w, h, png)) => (w as f32, h as f32, Some(png)),
                Err(_) => return None,
            }
        } else {
            match parse_svg_tree(&svg_source, extra_font) {
                Ok(tree) => {
                    let sz = tree.size();
                    (sz.width().max(1.0), sz.height().max(1.0), None)
                }
                Err(_) => (800.0, 480.0, None),
            }
        };

        *self.figure_num += 1;
        let num = *self.figure_num;
        Some(DocFigure {
            number: num,
            caption: format!("{} {} — {}", self.labels.figure, num, caption_title),
            svg_source,
            width,
            height,
            fallback_png,
        })
    }
}

struct ScopeFilter {
    explicit_packages: BTreeSet<String>,
    library_packages: BTreeSet<String>,
    exclude_libraries: bool,
}

impl ScopeFilter {
    fn from_graph(graph: &DefinitionGraph, scope: &DocScope) -> Self {
        let explicit_packages: BTreeSet<String> = scope
            .packages
            .iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let library_packages: BTreeSet<String> = graph
            .packages
            .values()
            .filter(|p| p.is_library)
            .map(|p| p.name.clone())
            .collect();
        Self {
            explicit_packages,
            library_packages,
            exclude_libraries: scope.exclude_libraries,
        }
    }

    fn root_package_of(id: &ElementId) -> &str {
        id.as_str().split("::").next().unwrap_or(id.as_str())
    }

    fn allows_package(&self, pkg_name: &str, is_library: bool) -> bool {
        if self.exclude_libraries && (is_library || self.library_packages.contains(pkg_name)) {
            return false;
        }
        if self.explicit_packages.is_empty() {
            true
        } else {
            self.explicit_packages.contains(pkg_name)
        }
    }

    fn allows_id(&self, id: &ElementId) -> bool {
        let root = Self::root_package_of(id);
        self.allows_package(root, self.library_packages.contains(root))
    }
}

fn build_custom_markdown(sec: &SectionSpec, blocks: &mut Vec<DocBlock>) {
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

fn build_executive_summary(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn view_kind_matches_filter(kind: ViewKind, filters: &[String]) -> bool {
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

fn build_diagrams_section(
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

fn build_architecture_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_icd_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_behavior_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_requirements_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_traceability_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_verification_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn asil_tone(asil: Option<AsilLevel>) -> Tone {
    match asil {
        Some(AsilLevel::D | AsilLevel::C) => Tone::Danger,
        Some(AsilLevel::B | AsilLevel::A) => Tone::Warning,
        Some(AsilLevel::Qm) => Tone::Success,
        None => Tone::Neutral,
    }
}

fn build_safety_section(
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

fn build_cyber_section(ctx: &mut SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn build_variability_section(ctx: &SectionBuildCtx<'_>, blocks: &mut Vec<DocBlock>) {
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

fn sanitize_anchor(raw: &str) -> String {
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

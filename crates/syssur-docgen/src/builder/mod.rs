//! Builds a format-agnostic `DocumentIR` from a SysML v2 `DefinitionGraph`,
//! a declarative `DocumentSpec`, and optional runtime assets (logo, CJK font).

use crate::i18n::DocLabels;
use crate::ir::{
    DocBlock, DocFigure, DocMetadata, DocSection, DocumentIR, KpiCard, RasterImage, TableCell, Tone,
};
use crate::spec::{DocScope, DocumentSpec, SectionKind, SectionSpec};
use crate::{DocGenError, GenerateAssets};
use std::collections::{BTreeMap, BTreeSet};
use syssur_analysis::cyber::{
    format_attack_tree_svg, generate_attack_paths, generate_compliance_report, generate_tara,
};
use syssur_analysis::req_engineering::analyze_requirements;
use syssur_analysis::safety::{extract_hara_rows, AsilLevel};
use syssur_analysis::safety_analysis::{format_fta_svg, generate_fmea, generate_fta};
use syssur_analysis::safety_smt::evaluate_asil_decompositions_pure;
use syssur_analysis::suspect::{analyze_suspect_links, SuspectStatus};
use syssur_analysis::variability::extract_variability_model;
use syssur_export::{
    build_scene_for_scope_with_direction, export_svg, list_exportable_views, parse_svg_tree,
    rasterize_svg_to_png_with_size, SvgOptions,
};
use syssur_model::{
    DefinitionGraph, DiagnosticSeverity, ElementId, RelationshipKind, SysmlElementKind,
    VerificationStatus, ViewKind,
};

mod model_sections;
mod safety_cyber_sections;

use self::model_sections::*;
pub(crate) use self::safety_cyber_sections::decode_png_dimensions;
use self::safety_cyber_sections::*;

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

pub(super) struct SectionBuildCtx<'a> {
    pub(super) graph: &'a DefinitionGraph,
    pub(super) spec: &'a DocumentSpec,
    pub(super) assets: &'a GenerateAssets,
    pub(super) labels: DocLabels,
    pub(super) scope: &'a ScopeFilter,
    pub(super) chapter_num: usize,
    pub(super) figure_num: &'a mut usize,
    pub(super) generate_docx_png_fallback: bool,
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

pub(super) struct ScopeFilter {
    pub(super) explicit_packages: BTreeSet<String>,
    pub(super) library_packages: BTreeSet<String>,
    pub(super) exclude_libraries: bool,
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

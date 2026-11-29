//! Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax` + `sysmlv2-model`),
//! providing cross-file semantic validation, expression/constraint evaluation,
//! AST extraction into Syssur's `DefinitionGraph`, and canonical formatting.

pub mod interchange;
pub mod stdlib_catalog;
pub mod units;

pub use stdlib_catalog::{
    parse_library_symbols, stdlib_catalog, stdlib_source, LibraryCategory, LibraryEntry,
    LibrarySymbol,
};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};
use syssur_model::{
    ActionNode, ActionNodeKind, AttributeUsage, ConnectionEdge, ConstraintVerdictItem,
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, ElementModifiers,
    FeatureOrigin, FilterCmpOp, FilterExpr, GeometryItem, MetadataAnnotation, PackageImport,
    PackageNode, PartDef, PartUsage, PortDef, PortDirection, PortUsage, RelationshipKind,
    RequirementNode, RequirementSubject, SemanticMetadataDef, SequenceEvent, SequenceLifeline,
    SequenceMessage, SequenceNode, SequenceOrder, ShapeKind, Span, StateNode, SuccessionEdge,
    SysmlElement, SysmlElementKind, TraceLink, TradeStudyAlternative, TradeStudyNode,
    TransitionEdge, VerificationStatus, ViewDef, ViewFilter, ViewKind,
};
use sysmlv2_model::check::{
    constraint_checks, satisfaction_checks, validate_model_with, validate_semantics_with,
    ConstraintVerdict,
};
use sysmlv2_model::json::ResolvedModel;
use sysmlv2_model::model::Model;
use sysmlv2_model::prepared::PreparedLibrary;
use sysmlv2_syntax::ast::{
    BinaryOp, ClassificationOp, DefKind, Definition, Expr, ExprKind, FeatureDirection,
    FeatureSpecialization, Literal, Member, MemberKind, Multiplicity, PayloadPart, PortionKind,
    QualifiedName, RequirementConstraintKind, SourceUnit, StateSubactionKind, TargetRef,
    TriggerKind, UnaryOp, Usage, UsageDetail, UsageKind, Visibility,
};
use sysmlv2_syntax::diag::Severity;
use sysmlv2_syntax::parser::parse_source;
use sysmlv2_syntax::print::print_source;

include!(concat!(env!("OUT_DIR"), "/stdlib_sources.rs"));

#[cfg(not(target_arch = "wasm32"))]
fn stdlib_content_key() -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, src) in STDLIB_SOURCES {
        feed(name.as_bytes());
        feed(&[0]);
        feed(src.as_bytes());
        feed(&[0]);
    }
    sysmlv2_model::ambient::mix_key(h)
}

fn build_prepared_standard_library() -> Arc<PreparedLibrary> {
    #[cfg(not(target_arch = "wasm32"))]
    let key = stdlib_content_key();

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(cache_dir) = sysmlv2_model::libcache::default_cache_dir() {
        let cache_path = cache_dir.join(format!("syssur-stdlib-{key:016x}.prepared"));
        if let Some(cached) = PreparedLibrary::load_cache(&cache_path, key) {
            return Arc::new(cached);
        }
    }

    let build_fn = move || {
        let mut lib_model = Model::new();
        for (name, src) in STDLIB_SOURCES {
            lib_model.add_library_source(*name, src);
        }
        sysmlv2_model::ambient::add_to(&mut lib_model);
        let prepared = PreparedLibrary::build(&lib_model).expect("prepare OMG SysML v2 stdlib");

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(cache_dir) = sysmlv2_model::libcache::default_cache_dir() {
            let _ = std::fs::create_dir_all(&cache_dir);
            let cache_path = cache_dir.join(format!("syssur-stdlib-{key:016x}.prepared"));
            let _ = prepared.save(&cache_path, key);
        }

        Arc::new(prepared)
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        // Build on an explicit 16 MiB stack so debug test threads never overflow.
        std::thread::Builder::new()
            .name("syssur-stdlib-prep".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(build_fn)
            .map(|h| h.join().expect("stdlib prep thread panicked"))
            .unwrap_or_else(|_| build_fn())
    }
    #[cfg(target_arch = "wasm32")]
    {
        build_fn()
    }
}

fn prepared_standard_library() -> &'static Arc<PreparedLibrary> {
    static PREPARED: OnceLock<Arc<PreparedLibrary>> = OnceLock::new();
    PREPARED.get_or_init(build_prepared_standard_library)
}

fn populate_element_uuids(graph: &mut DefinitionGraph) {
    let std_pkg_prefixes: Vec<String> = graph
        .packages
        .values()
        .filter(|p| p.is_standard && p.is_library)
        .map(|p| p.id.as_str().to_string())
        .collect();

    let is_in_std_pkg = |id: &ElementId| -> bool {
        let qn = id.as_str();
        std_pkg_prefixes
            .iter()
            .any(|p| qn == p || qn.starts_with(&format!("{p}::")))
    };

    let mut ids: Vec<(ElementId, bool, bool)> = Vec::new();
    for (id, p) in &graph.packages {
        ids.push((id.clone(), p.is_standard && p.is_library, p.span.file.ends_with(".kerml")));
    }
    for (id, d) in &graph.part_defs {
        ids.push((id.clone(), is_in_std_pkg(id), d.span.file.ends_with(".kerml")));
    }
    for (id, d) in &graph.port_defs {
        ids.push((id.clone(), is_in_std_pkg(id), d.span.file.ends_with(".kerml")));
    }
    for (id, p) in &graph.top_level_parts {
        ids.push((id.clone(), is_in_std_pkg(id), p.span.file.ends_with(".kerml")));
    }
    for (id, a) in &graph.actions {
        ids.push((id.clone(), is_in_std_pkg(id), a.span.file.ends_with(".kerml")));
    }
    for (id, s) in &graph.states {
        ids.push((id.clone(), is_in_std_pkg(id), s.span.file.ends_with(".kerml")));
    }
    for (id, seq) in &graph.sequences {
        ids.push((id.clone(), is_in_std_pkg(id), seq.span.file.ends_with(".kerml")));
    }
    for (id, r) in &graph.requirements {
        ids.push((id.clone(), is_in_std_pkg(id), r.span.file.ends_with(".kerml")));
    }
    for (id, v) in &graph.views {
        ids.push((id.clone(), is_in_std_pkg(id), v.span.file.ends_with(".kerml")));
    }
    for (id, g) in &graph.generic_elements {
        ids.push((id.clone(), is_in_std_pkg(id), g.span.file.ends_with(".kerml")));
    }
    for (id, ts) in &graph.trade_studies {
        ids.push((id.clone(), is_in_std_pkg(id), ts.span.file.ends_with(".kerml")));
    }
    for (id, gi) in &graph.geometry_items {
        ids.push((id.clone(), is_in_std_pkg(id), gi.span.file.ends_with(".kerml")));
    }

    for (id, is_std, is_kerml) in ids {
        graph
            .element_uuids
            .entry(id.clone())
            .or_insert_with(|| interchange::normative_element_uuid(id.as_str(), is_std, is_kerml));
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceParseResult {
    pub graph: DefinitionGraph,
    pub parsed_units: BTreeMap<String, SourceUnit>,
}

pub struct SysmlEngine;

impl SysmlEngine {
    /// Parses all `.sysml` files, runs cross-file semantic validation and constraint
    /// evaluation via `sysmlv2-model` against the full OMG SysML v2 standard library,
    /// and extracts a unified `DefinitionGraph`.
    pub fn parse_workspace(files: &BTreeMap<String, String>) -> WorkspaceParseResult {
        Self::parse_workspace_with_libraries(files, &BTreeMap::new())
    }

    /// Parses all `.sysml` workspace files against both the bundled OMG SysML v2 standard
    /// library AND any user-mounted external custom model libraries (`.sysml`/`.kerml`).
    pub fn parse_workspace_with_libraries(
        files: &BTreeMap<String, String>,
        external_libraries: &BTreeMap<String, String>,
    ) -> WorkspaceParseResult {
        let mut graph = DefinitionGraph::default();
        let mut parsed_units = BTreeMap::new();
        let mut model = Model::new();
        prepared_standard_library()
            .clone()
            .install(&mut model)
            .expect("install OMG SysML v2 stdlib");

        let mut unit_files: Vec<String> = vec![String::new(); model.unit_count()];
        let mut seen_diags: BTreeSet<(String, usize, usize, String)> = BTreeSet::new();

        for (lib_name, lib_content) in external_libraries {
            model.add_library_source(lib_name.clone(), lib_content);
            unit_files.push(lib_name.clone());
        }

        for (file, content) in files {
            let parsed = parse_source(content);
            for diag in &parsed.diagnostics {
                let start = diag.span.start as usize;
                let end = diag.span.end as usize;
                if seen_diags.insert((file.clone(), start, end, diag.message.clone())) {
                    graph.diagnostics.push(DiagnosticItem {
                        severity: map_severity(diag.severity),
                        message: diag.message.clone(),
                        span: Span::new(file, start, end),
                    });
                }
            }
            extract_members(file, None, None, &parsed.unit.members, &mut graph);
            parsed_units.insert(file.clone(), parsed.unit);

            model.add_source(file.clone(), content);
            unit_files.push(file.clone());
        }
        resolve_inherited_view_kinds(&mut graph);
        resolve_semantic_metadata_extensions(&mut graph);
        materialize_filtered_package_members(&mut graph);
        populate_element_uuids(&mut graph);

        // Cross-file referential & semantic validation + constraint checks in one resolve pass.
        let mut resolved = ResolvedModel::build(&model);
        for (unit_idx, diag) in validate_model_with(&mut resolved, &model)
            .into_iter()
            .chain(validate_semantics_with(&mut resolved, &model))
        {
            if model.is_library_unit(unit_idx) {
                continue;
            }
            let file = unit_files
                .get(unit_idx)
                .cloned()
                .unwrap_or_else(|| "<workspace>".to_string());
            let start = diag.span.start as usize;
            let end = diag.span.end as usize;
            if seen_diags.insert((file.clone(), start, end, diag.message.clone())) {
                graph.diagnostics.push(DiagnosticItem {
                    severity: map_severity(diag.severity),
                    message: diag.message,
                    span: Span::new(file, start, end),
                });
            }
        }

        // Evaluate requirement & constraint verdicts via sysmlv2-model
        for check in constraint_checks(&model, &mut resolved)
            .into_iter()
            .chain(satisfaction_checks(&model, &mut resolved))
        {
            if model.is_library_unit(check.unit) {
                continue;
            }
            let file = unit_files
                .get(check.unit)
                .cloned()
                .unwrap_or_else(|| "<workspace>".to_string());
            let status = match check.verdict {
                ConstraintVerdict::Satisfied => VerificationStatus::Satisfied,
                ConstraintVerdict::Violated => VerificationStatus::Violated,
                ConstraintVerdict::Undecided(reason) => VerificationStatus::Undecided(reason),
            };
            let name = check
                .name
                .unwrap_or_else(|| check.element_type.to_string());
            graph.verdicts.push(ConstraintVerdictItem {
                name,
                context: check.context,
                status,
                span: Span::new(file, check.span.start as usize, check.span.end as usize),
            });
        }

        WorkspaceParseResult {
            graph,
            parsed_units,
        }
    }

    /// Formats a `.sysml` document using `sysmlv2-syntax`'s canonical printer.
    pub fn format_source(content: &str) -> String {
        let parsed = parse_source(content);
        if parsed.has_errors() {
            return content.to_string();
        }
        print_source(&parsed.unit)
    }
}

fn map_severity(sev: Severity) -> DiagnosticSeverity {
    match sev {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
    }
}

fn extract_members(
    file: &str,
    scope: Option<&ElementId>,
    enclosing_part_def: Option<&ElementId>,
    members: &[Member],
    graph: &mut DefinitionGraph,
) {
    for member in members {
        let span = Span::new(file, member.span.start as usize, member.span.end as usize);
        match &member.kind {
            MemberKind::Package(pkg) => {
                let name = pkg
                    .id
                    .name
                    .as_ref()
                    .or(pkg.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let pkg_id = match scope {
                    Some(parent) => parent.child(&name),
                    None => ElementId::new(&name),
                };

                let mut imports = Vec::new();
                let mut import_entries = Vec::new();
                let mut filter_exprs = Vec::new();
                if let Some(body) = &pkg.body {
                    for child in body {
                        match &child.kind {
                            MemberKind::Import(imp) => {
                                let target_raw = imp.target.to_display_string();
                                let mut target = target_raw.clone();
                                if imp.is_recursive {
                                    target.push_str("::**");
                                } else if imp.is_namespace {
                                    target.push_str("::*");
                                }
                                let imp_filters: Vec<FilterExpr> =
                                    imp.filters.iter().map(expr_to_filter_expr).collect();
                                if !imp_filters.is_empty() {
                                    let rendered_filters: Vec<String> =
                                        imp.filters.iter().map(format_expr).collect();
                                    target.push('[');
                                    target.push_str(&rendered_filters.join("]["));
                                    target.push(']');
                                }
                                imports.push(target);
                                import_entries.push(PackageImport {
                                    target: target_raw,
                                    is_private: matches!(
                                        child.visibility,
                                        Some(Visibility::Private)
                                    ),
                                    is_namespace: imp.is_namespace,
                                    is_recursive: imp.is_recursive,
                                    filter_exprs: imp_filters,
                                });
                            }
                            MemberKind::Filter(expr) => {
                                filter_exprs.push(expr_to_filter_expr(expr));
                            }
                            _ => {}
                        }
                    }
                    extract_members(file, Some(&pkg_id), None, body, graph);
                }

                extract_prefix_metadata(&pkg.metadata, &pkg_id, &span, graph);
                graph.packages.insert(
                    pkg_id.clone(),
                    PackageNode {
                        id: pkg_id,
                        name,
                        is_library: pkg.is_library,
                        is_standard: pkg.is_standard,
                        imports,
                        import_entries,
                        filter_exprs,
                        filtered_members: Vec::new(),
                        span,
                    },
                );
            }
            MemberKind::Definition(def) => {
                extract_definition(file, scope, member.visibility, def, span, graph);
            }
            MemberKind::Usage(usage) => {
                if let Some(parent_def_id) = enclosing_part_def {
                    attach_usage_to_part_def(file, scope, parent_def_id, usage, span, graph);
                } else {
                    extract_top_level_usage(file, scope, member.visibility, usage, span, graph);
                }
            }
            MemberKind::Dependency(dep) => {
                let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
                let name = dep
                    .id
                    .name
                    .as_ref()
                    .or(dep.id.short_name.as_ref())
                    .map(|n| n.value.clone());
                let is_refinement = dep.metadata.iter().any(|m| {
                    let s = m.to_display_string();
                    s.rsplit("::")
                        .next()
                        .unwrap_or(&s)
                        .eq_ignore_ascii_case("refinement")
                });
                let dep_kind = if is_refinement {
                    RelationshipKind::Refinement
                } else {
                    RelationshipKind::Dependency
                };
                for client in &dep.clients {
                    for supplier in &dep.suppliers {
                        let id = owner.child(name.as_deref().unwrap_or("dep"));
                        extract_prefix_metadata(&dep.metadata, &id, &span, graph);
                        graph.connections.push(ConnectionEdge {
                            id,
                            name: name.clone(),
                            kind: dep_kind,
                            interface_def: None,
                            owner_scope: owner.clone(),
                            source_path: client.to_display_string(),
                            target_path: supplier.to_display_string(),
                            span: span.clone(),
                        });
                    }
                }
            }
            MemberKind::Comment(c) => {
                let is_anonymous = c.id.name.is_none() && c.id.short_name.is_none();
                let name = c
                    .id
                    .name
                    .as_ref()
                    .or(c.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| format!("comment_{}", span.start));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                let annotated_elements = c
                    .about
                    .iter()
                    .map(|qn| ElementId::new(qn.to_display_string()))
                    .collect();
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Comment,
                        is_def: false,
                        short_id: c.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(c.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements,
                        locale: c.locale.clone(),
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Alias(a) => {
                let name = a
                    .id
                    .name
                    .as_ref()
                    .or(a.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| a.target.to_display_string());
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Alias,
                        is_def: false,
                        short_id: a.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: Some(ElementId::new(a.target.to_display_string())),
                        specializes: vec![],
                        doc: None,
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Filter(expr) => {
                let id = scope
                    .map(|p| p.child(&format!("filter_{}", span.start)))
                    .unwrap_or_else(|| ElementId::new(format!("filter_{}", span.start)));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name: format!("filter {}", format_expr(expr)),
                        kind: SysmlElementKind::Filter,
                        is_def: false,
                        short_id: None,
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(format_expr(expr)),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::TextualRep(rep) => {
                let is_anonymous = rep.id.name.is_none() && rep.id.short_name.is_none();
                let name = rep
                    .id
                    .name
                    .as_ref()
                    .or(rep.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| format!("rep_{}", rep.language));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::TextualRep,
                        is_def: false,
                        short_id: rep.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(rep.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements: vec![],
                        locale: None,
                        language: Some(rep.language.clone()),
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::RequirementVerification(u) => {
                extract_verify_usage(scope, u, span, graph);
            }
            _ => {}
        }
    }
}

fn map_visibility(vis: Option<Visibility>) -> Option<String> {
    vis.map(|v| match v {
        Visibility::Public => "public".to_string(),
        Visibility::Private => "private".to_string(),
        Visibility::Protected => "protected".to_string(),
    })
}

fn def_modifiers(vis: Option<Visibility>, def: &Definition) -> ElementModifiers {
    ElementModifiers {
        visibility: map_visibility(vis),
        direction: None,
        is_abstract: def.prefix.is_abstract,
        is_variation: def.prefix.is_variation,
        is_variant: false,
        is_individual: def.prefix.is_individual,
        is_ref: false,
        is_derived: false,
        is_constant: false,
        is_parallel: def.is_parallel,
        value_expr: None,
    }
}

fn usage_modifiers(vis: Option<Visibility>, usage: &Usage) -> ElementModifiers {
    ElementModifiers {
        visibility: map_visibility(vis),
        direction: usage.prefix.direction.map(map_direction),
        is_abstract: usage.prefix.is_abstract,
        is_variation: usage.prefix.is_variation,
        is_variant: usage.prefix.is_variant,
        is_individual: usage.prefix.is_individual,
        is_ref: usage.prefix.is_ref,
        is_derived: usage.prefix.is_derived,
        is_constant: usage.prefix.is_constant,
        is_parallel: usage.is_parallel,
        value_expr: usage.value.as_ref().map(|v| format_expr(&v.expr)),
    }
}

fn extract_definition(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    def: &Definition,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(name_node) = def.id.name.as_ref().or(def.id.short_name.as_ref()) else {
        return;
    };
    let name = name_node.value.clone();
    let def_id = match scope {
        Some(parent) => parent.child(&name),
        None => ElementId::new(&name),
    };
    graph
        .element_modifiers
        .insert(def_id.clone(), def_modifiers(vis, def));
    extract_prefix_metadata(&def.prefix.metadata, &def_id, &span, graph);

    match def.kind {
        DefKind::Part => {
            let specializes = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let mut part_def = PartDef {
                id: def_id.clone(),
                name,
                specializes,
                ports: Vec::new(),
                parts: Vec::new(),
                attributes: Vec::new(),
                attribute_usages: Vec::new(),
                owned_features: Vec::new(),
                span,
            };

            if let Some(body) = &def.body {
                for member in body {
                    let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
                    match &member.kind {
                        MemberKind::Usage(usage) => match usage.kind {
                            UsageKind::Part => {
                                if let Some(pu) = build_part_usage(file, &def_id, usage, mspan, graph) {
                                    collect_nested_part_satisfies(
                                        file,
                                        &pu.id,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    part_def.parts.push(pu);
                                }
                            }
                            UsageKind::Port => {
                                if let Some(port) = build_port_usage(&def_id, usage, mspan.clone(), graph) {
                                    extract_prefix_metadata(&usage.prefix.metadata, &port.id, &mspan, graph);
                                    part_def.ports.push(port);
                                }
                            }
                            UsageKind::Attribute => {
                                if let Some(attr) = build_attribute_usage(&def_id, usage, mspan.clone()) {
                                    extract_prefix_metadata(&usage.prefix.metadata, &attr.id, &mspan, graph);
                                    part_def.attributes.push(attr.display_label());
                                    part_def.attribute_usages.push(attr);
                                }
                            }
                            UsageKind::Metadata => {
                                extract_metadata_usage(&def_id, usage, mspan.clone(), graph);
                                insert_metadata_element_if_anchored(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Item | UsageKind::Occurrence | UsageKind::Default => {
                                extract_geometry_from_usage(file, &def_id, usage, mspan, graph);
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Ref | UsageKind::Event | UsageKind::AssertConstraint => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Connection
                            | UsageKind::Interface
                            | UsageKind::Flow
                            | UsageKind::SuccessionFlow
                            | UsageKind::Allocation
                            | UsageKind::Binding
                            | UsageKind::Extended => {
                                let edges = build_connection_edges(&def_id, usage, mspan.clone());
                                if edges.is_empty() && usage.kind == UsageKind::Extended {
                                    if let Some(lbl) = format_owned_part_feature(usage) {
                                        part_def.owned_features.push(lbl);
                                    }
                                } else {
                                    for edge in &edges {
                                        extract_prefix_metadata(
                                            &usage.prefix.metadata,
                                            &edge.id,
                                            &mspan,
                                            graph,
                                        );
                                    }
                                    graph.connections.extend(edges);
                                }
                            }
                            UsageKind::Satisfy => {
                                extract_satisfy_usage(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Exhibit | UsageKind::State => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                let state_target = usage_name(usage).or_else(|| {
                                    first_type_ref(usage)
                                        .map(|(id, _)| id.short_name().to_string())
                                        .or_else(|| extract_usage_ref_target(usage).map(|id| id.short_name().to_string()))
                                });
                                if let Some(sname) = state_target {
                                    let sid = def_id.child(&sname);
                                    extract_prefix_metadata(&usage.prefix.metadata, &sid, &mspan, graph);
                                    extract_nested_metadata_from_body(&sid, usage.body.as_deref(), file, graph);
                                    let doc = extract_doc_from_members(usage.body.as_deref());
                                    let type_def = first_type_ref(usage)
                                        .map(|(id, _)| id)
                                        .or_else(|| extract_usage_ref_target(usage));
                                    let st_body = extract_state_body(
                                        file,
                                        &sid,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    graph.states.insert(
                                        sid.clone(),
                                        StateNode {
                                            id: sid,
                                            name: sname,
                                            is_def: false,
                                            type_def,
                                            is_parallel: usage.is_parallel,
                                            entry_action: st_body.entry_action,
                                            do_action: st_body.do_action,
                                            exit_action: st_body.exit_action,
                                            doc,
                                            children: st_body.children,
                                            span: mspan,
                                        },
                                    );
                                }
                            }
                            UsageKind::Perform | UsageKind::Action => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                if usage.body.as_ref().is_some_and(|b| !b.is_empty()) {
                                    if let Some(aname) = usage_name(usage) {
                                        let aid = def_id.child(&aname);
                                        let doc = extract_doc_from_members(usage.body.as_deref());
                                        let type_def = first_type_ref(usage).map(|(id, _)| id);
                                        let (children, params, return_param) = extract_action_body(
                                            file,
                                            &aid,
                                            usage.body.as_deref(),
                                            graph,
                                        );
                                        graph.actions.insert(
                                            aid.clone(),
                                            ActionNode {
                                                id: aid,
                                                name: aname,
                                                kind: if usage.kind == UsageKind::Perform {
                                                    ActionNodeKind::Perform
                                                } else {
                                                    ActionNodeKind::Action
                                                },
                                                is_def: false,
                                                type_def,
                                                params,
                                                detail: None,
                                                return_param,
                                                doc,
                                                children,
                                                span: mspan,
                                            },
                                        );
                                    }
                                }
                            }
                            _ => {}
                        },
                        MemberKind::RequirementVerification(u) => {
                            extract_verify_usage(Some(&def_id), u, mspan, graph);
                        }
                        _ => {}
                    }
                }
            }
            graph.part_defs.insert(def_id, part_def);
        }
        DefKind::Port => {
            let mut direction = PortDirection::InOut;
            let mut item_type = None;
            let mut has_dir = false;
            let mut features = Vec::new();
            let mut nested_ports = Vec::new();
            if let Some(body) = &def.body {
                for member in body {
                    let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
                    if let MemberKind::Usage(usage) = &member.kind {
                        if usage.kind == UsageKind::Port {
                            if let Some(np) = build_port_usage(&def_id, usage, mspan.clone(), graph) {
                                extract_prefix_metadata(&usage.prefix.metadata, &np.id, &mspan, graph);
                                let conj = if np.is_conjugated { "~" } else { "" };
                                let ty = np
                                    .port_def
                                    .as_ref()
                                    .map(|t| format!(" : {conj}{}", t.short_name()))
                                    .unwrap_or_default();
                                features.push(format!("port {}{ty}", np.name));
                                nested_ports.push(np);
                                continue;
                            }
                        }
                        let dir_prefix = usage
                            .prefix
                            .direction
                            .map(|d| match map_direction(d) {
                                PortDirection::In => "in ",
                                PortDirection::Out => "out ",
                                PortDirection::InOut => "inout ",
                            })
                            .unwrap_or("");
                        if let Some(dir) = usage.prefix.direction {
                            if !has_dir {
                                direction = map_direction(dir);
                                has_dir = true;
                            }
                        }
                        let ty_ref = first_type_ref(usage);
                        if item_type.is_none() {
                            item_type = ty_ref.as_ref().map(|(id, _)| id.0.clone());
                        }
                        let kw = match usage.kind {
                            UsageKind::Attribute => "attribute ",
                            UsageKind::Ref => "ref ",
                            UsageKind::Item => "item ",
                            _ => "",
                        };
                        let name = usage_name(usage).unwrap_or_else(|| "item".to_string());
                        let ty_lbl = ty_ref
                            .as_ref()
                            .map(|(id, conj)| {
                                format!(
                                    " : {}{}",
                                    if *conj { "~" } else { "" },
                                    id.short_name()
                                )
                            })
                            .unwrap_or_default();
                        features.push(format!("{dir_prefix}{kw}{name}{ty_lbl}"));
                    }
                }
            }
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            graph.port_defs.insert(
                def_id.clone(),
                PortDef {
                    id: def_id,
                    name,
                    direction,
                    item_type,
                    features,
                    nested_ports,
                    span,
                },
            );
        }
        DefKind::Requirement => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let doc = extract_doc_from_members(def.body.as_deref());
            let req_body = extract_requirement_body(file, &def_id, def.body.as_deref(), graph);
            graph.requirements.insert(
                def_id.clone(),
                RequirementNode {
                    id: def_id,
                    short_id,
                    name,
                    type_def: None,
                    subject: req_body.subject,
                    attributes: req_body.attributes,
                    assume_constraints: req_body.assume_constraints,
                    require_constraints: req_body.require_constraints,
                    actors: req_body.actors,
                    stakeholders: req_body.stakeholders,
                    framed_concerns: req_body.framed_concerns,
                    children: req_body.children,
                    doc,
                    is_usage: false,
                    span,
                },
            );
        }
        DefKind::Action => {
            let doc = extract_doc_from_members(def.body.as_deref());
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let (children, params, return_param) =
                extract_action_body(file, &def_id, def.body.as_deref(), graph);
            graph.actions.insert(
                def_id.clone(),
                ActionNode {
                    id: def_id,
                    name,
                    kind: ActionNodeKind::Action,
                    is_def: true,
                    type_def: None,
                    params,
                    detail: None,
                    return_param,
                    doc,
                    children,
                    span,
                },
            );
        }
        DefKind::State => {
            let doc = extract_doc_from_members(def.body.as_deref());
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let st_body = extract_state_body(file, &def_id, def.body.as_deref(), graph);
            graph.states.insert(
                def_id.clone(),
                StateNode {
                    id: def_id,
                    name,
                    is_def: true,
                    type_def: None,
                    is_parallel: def.is_parallel,
                    entry_action: st_body.entry_action,
                    do_action: st_body.do_action,
                    exit_action: st_body.exit_action,
                    doc,
                    children: st_body.children,
                    span,
                },
            );
        }
        DefKind::View => {
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let expose_patterns = extract_expose_patterns(def.body.as_deref());
            let element_filters = extract_view_filters(def.body.as_deref());
            let filter_exprs = extract_view_filter_exprs(def.body.as_deref());
            let rendering = extract_view_rendering(def.body.as_deref());
            let child_views = extract_child_views(file, &def_id, def.body.as_deref(), graph);
            let base_views: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let kind = infer_view_kind(&name, base_views.first());
            graph.views.insert(
                def_id.clone(),
                ViewDef {
                    id: def_id,
                    name,
                    kind,
                    base_views,
                    is_usage: false,
                    expose_patterns,
                    element_filters,
                    filter_exprs,
                    rendering,
                    child_views,
                    include_relationships: Vec::new(),
                    span,
                },
            );
        }
        DefKind::Extended => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let doc = extract_doc_from_members(def.body.as_deref());
            let custom_keywords = all_custom_keywords(&def.prefix.metadata);
            let custom_keyword = custom_keywords.first().cloned();
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            if let Some(body) = &def.body {
                extract_body_verifications(file, &def_id, body, graph);
            }
            let (members, result_expr) =
                extract_element_body_summary(SysmlElementKind::Occurrence, def.body.as_deref());
            graph.generic_elements.insert(
                def_id.clone(),
                SysmlElement {
                    id: def_id,
                    name,
                    kind: SysmlElementKind::Occurrence,
                    is_def: true,
                    short_id,
                    type_ref: None,
                    specializes,
                    doc,
                    is_anonymous: false,
                    annotated_elements: vec![],
                    locale: None,
                    language: None,
                    custom_keyword,
                    custom_keywords,
                    members,
                    result_expr,
                    span,
                },
            );
        }
        other_kind => {
            if let Some(elem_kind) = map_def_kind(other_kind) {
                let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
                let specializes: Vec<ElementId> = def
                    .specializes
                    .iter()
                    .filter_map(target_ref_to_element_id)
                    .collect();
                let doc = extract_doc_from_members(def.body.as_deref());
                let custom_keywords = all_custom_keywords(&def.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                if other_kind == DefKind::Metadata {
                    extract_semantic_metadata_def(
                        &def_id,
                        &name,
                        short_id.clone(),
                        &specializes,
                        def.body.as_deref(),
                        span.clone(),
                        graph,
                    );
                }
                extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
                if let Some(body) = &def.body {
                    extract_body_verifications(file, &def_id, body, graph);
                    if matches!(other_kind, DefKind::Occurrence | DefKind::Individual) {
                        let (lifelines, messages, orders) =
                            extract_sequence_body(file, &def_id, body);
                        if !lifelines.is_empty() || !messages.is_empty() {
                            graph.sequences.insert(
                                def_id.clone(),
                                SequenceNode {
                                    id: def_id.clone(),
                                    name: name.clone(),
                                    is_def: true,
                                    doc: doc.clone(),
                                    lifelines,
                                    messages,
                                    orders,
                                    span: span.clone(),
                                },
                            );
                        }
                    }
                    if elem_kind == SysmlElementKind::AnalysisCase {
                        extract_trade_study(
                            file,
                            &def_id,
                            &name,
                            def.specializes.first().and_then(target_ref_to_element_id).as_ref(),
                            Some(body),
                            span.clone(),
                            graph,
                        );
                    }
                    if matches!(
                        elem_kind,
                        SysmlElementKind::UseCase
                            | SysmlElementKind::Case
                            | SysmlElementKind::AnalysisCase
                            | SysmlElementKind::VerificationCase
                            | SysmlElementKind::Concern
                            | SysmlElementKind::Viewpoint
                    ) {
                        extract_generic_body_members(file, &def_id, body, graph);
                    }
                }
                let (members, result_expr) =
                    extract_element_body_summary(elem_kind, def.body.as_deref());
                graph.generic_elements.insert(
                    def_id.clone(),
                    SysmlElement {
                        id: def_id,
                        name,
                        kind: elem_kind,
                        is_def: true,
                        short_id,
                        type_ref: None,
                        specializes,
                        doc,
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword,
                        custom_keywords,
                        members,
                        result_expr,
                        span,
                    },
                );
            }
        }
    }
}

fn attach_usage_to_part_def(
    file: &str,
    _scope: Option<&ElementId>,
    parent_def_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    if usage.kind == UsageKind::Part {
        if let Some(pu) = build_part_usage(file, parent_def_id, usage, span, graph) {
            if let Some(part_def) = graph.part_defs.get_mut(parent_def_id) {
                part_def.parts.push(pu);
            }
        }
    }
}

fn extract_top_level_usage(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
    if let Some(name) = usage_name(usage) {
        let uid = if owner.as_str().is_empty() {
            ElementId::new(&name)
        } else {
            owner.child(&name)
        };
        graph
            .element_modifiers
            .insert(uid.clone(), usage_modifiers(vis, usage));
        extract_prefix_metadata(&usage.prefix.metadata, &uid, &span, graph);
    }

    match usage.kind {
        UsageKind::Part => {
            if let Some(pu) = build_part_usage(file, &owner, usage, span.clone(), graph) {
                extract_prefix_metadata(&usage.prefix.metadata, &pu.id, &span, graph);
                collect_nested_part_satisfies(file, &pu.id, usage.body.as_deref(), graph);
                graph.top_level_parts.insert(pu.id.clone(), pu);
            }
        }
        UsageKind::Requirement => {
            if let Some(name) = usage_name(usage) {
                let req_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let short_id = usage
                    .declaration
                    .id
                    .short_name
                    .as_ref()
                    .map(|n| n.value.clone());
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let req_body =
                    extract_requirement_body(file, &req_id, usage.body.as_deref(), graph);
                graph.requirements.insert(
                    req_id.clone(),
                    RequirementNode {
                        id: req_id,
                        short_id,
                        name,
                        type_def,
                        subject: req_body.subject,
                        attributes: req_body.attributes,
                        assume_constraints: req_body.assume_constraints,
                        require_constraints: req_body.require_constraints,
                        actors: req_body.actors,
                        stakeholders: req_body.stakeholders,
                        framed_concerns: req_body.framed_concerns,
                        children: req_body.children,
                        doc,
                        is_usage: true,
                        span,
                    },
                );
            }
        }
        UsageKind::Action => {
            if let Some(name) = usage_name(usage) {
                let act_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&act_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let (children, params, return_param) =
                    extract_action_body(file, &act_id, usage.body.as_deref(), graph);
                graph.actions.insert(
                    act_id.clone(),
                    ActionNode {
                        id: act_id,
                        name,
                        kind: ActionNodeKind::Action,
                        is_def: false,
                        type_def,
                        params,
                        detail: None,
                        return_param,
                        doc,
                        children,
                        span,
                    },
                );
            }
        }
        UsageKind::State | UsageKind::Exhibit => {
            let state_name = usage_name(usage).or_else(|| {
                first_type_ref(usage)
                    .map(|(id, _)| id.short_name().to_string())
                    .or_else(|| extract_usage_ref_target(usage).map(|id| id.short_name().to_string()))
            });
            if let Some(name) = state_name {
                let state_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&state_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage)
                    .map(|(id, _)| id)
                    .or_else(|| extract_usage_ref_target(usage));
                let st_body = extract_state_body(file, &state_id, usage.body.as_deref(), graph);
                graph.states.insert(
                    state_id.clone(),
                    StateNode {
                        id: state_id,
                        name,
                        is_def: false,
                        type_def,
                        is_parallel: usage.is_parallel,
                        entry_action: st_body.entry_action,
                        do_action: st_body.do_action,
                        exit_action: st_body.exit_action,
                        doc,
                        children: st_body.children,
                        span,
                    },
                );
            }
        }
        UsageKind::View => {
            if let Some(name) = usage_name(usage) {
                let view_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&view_id, usage.body.as_deref(), file, graph);
                let mut base_views = Vec::new();
                if let Some((ty, _)) = first_type_ref(usage) {
                    base_views.push(ty);
                }
                for spec in &usage.declaration.specializations {
                    if let FeatureSpecialization::Subsets(targets)
                    | FeatureSpecialization::Redefines(targets) = spec
                    {
                        for t in targets {
                            if let Some(id) = target_ref_to_element_id(t) {
                                if !base_views.contains(&id) {
                                    base_views.push(id);
                                }
                            }
                        }
                    }
                }
                let kind = infer_view_kind(&name, base_views.first());
                let expose_patterns = extract_expose_patterns(usage.body.as_deref());
                let element_filters = extract_view_filters(usage.body.as_deref());
                let filter_exprs = extract_view_filter_exprs(usage.body.as_deref());
                let rendering = extract_view_rendering(usage.body.as_deref());
                let child_views = extract_child_views(file, &view_id, usage.body.as_deref(), graph);
                graph.views.insert(
                    view_id.clone(),
                    ViewDef {
                        id: view_id,
                        name,
                        kind,
                        base_views,
                        is_usage: true,
                        expose_patterns,
                        element_filters,
                        filter_exprs,
                        rendering,
                        child_views,
                        include_relationships: Vec::new(),
                        span,
                    },
                );
            }
        }
        UsageKind::Satisfy => {
            extract_satisfy_usage(&owner, usage, span, graph);
        }
        UsageKind::Metadata => {
            extract_metadata_usage(&owner, usage, span.clone(), graph);
            insert_metadata_element_if_anchored(&owner, usage, span, graph);
        }
        UsageKind::Extended => {
            let edges = build_connection_edges(&owner, usage, span.clone());
            if !edges.is_empty() {
                graph.connections.extend(edges);
            } else if let Some(name) = usage_name(usage) {
                let elem_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let specializes = extract_usage_specializes(usage);
                let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                let (members, result_expr) =
                    extract_element_body_summary(SysmlElementKind::Occurrence, usage.body.as_deref());
                graph.generic_elements.insert(
                    elem_id.clone(),
                    SysmlElement {
                        id: elem_id,
                        name,
                        kind: SysmlElementKind::Occurrence,
                        is_def: false,
                        short_id: usage
                            .declaration
                            .id
                            .short_name
                            .as_ref()
                            .map(|n| n.value.clone()),
                        type_ref: first_type_ref(usage).map(|(t, _)| t),
                        specializes,
                        doc: extract_doc_from_members(usage.body.as_deref()),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword,
                        custom_keywords,
                        members,
                        result_expr,
                        span,
                    },
                );
            }
        }
        UsageKind::Connection
        | UsageKind::Interface
        | UsageKind::Flow
        | UsageKind::SuccessionFlow
        | UsageKind::Allocation
        | UsageKind::Binding => {
            graph
                .connections
                .extend(build_connection_edges(&owner, usage, span.clone()));
            if let Some(name) = usage_name(usage) {
                if let Some(elem_kind) = map_usage_kind(usage.kind, usage.prefix.portion) {
                    let elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id: usage
                                .declaration
                                .id
                                .short_name
                                .as_ref()
                                .map(|n| n.value.clone()),
                            type_ref: first_type_ref(usage).map(|(t, _)| t),
                            specializes: vec![],
                            doc: extract_doc_from_members(usage.body.as_deref()),
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword: None,
                            custom_keywords: vec![],
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            }
        }
        other_kind => {
            if matches!(other_kind, UsageKind::Item | UsageKind::Occurrence | UsageKind::Default) {
                extract_geometry_from_usage(file, &owner, usage, span.clone(), graph);
            }
            if let Some(elem_kind) = map_usage_kind(other_kind, usage.prefix.portion) {
                let fallback_name = if elem_kind == SysmlElementKind::AssertConstraint {
                    usage_name(usage)
                        .or_else(|| first_type_ref(usage).map(|(t, _)| t.short_name().to_string()))
                        .or_else(|| {
                            extract_usage_ref_target(usage).map(|t| t.short_name().to_string())
                        })
                        .or_else(|| Some(format!("assert_{}", span.start)))
                } else {
                    usage_name(usage)
                };
                if let Some(name) = fallback_name {
                    let elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    let short_id = usage
                        .declaration
                        .id
                        .short_name
                        .as_ref()
                        .map(|n| n.value.clone());
                    let type_ref = first_type_ref(usage).map(|(t, _)| t);
                    let doc = extract_doc_from_members(usage.body.as_deref());
                    if let Some(body) = &usage.body {
                        extract_body_verifications(file, &elem_id, body, graph);
                        if other_kind == UsageKind::Analysis {
                            extract_trade_study(
                                file,
                                &elem_id,
                                &name,
                                type_ref.as_ref(),
                                Some(body),
                                span.clone(),
                                graph,
                            );
                        }
                        if other_kind == UsageKind::Occurrence {
                            let (lifelines, messages, orders) =
                                extract_sequence_body(file, &elem_id, body);
                            if !lifelines.is_empty() || !messages.is_empty() {
                                graph.sequences.insert(
                                    elem_id.clone(),
                                    SequenceNode {
                                        id: elem_id.clone(),
                                        name: name.clone(),
                                        is_def: false,
                                        doc: doc.clone(),
                                        lifelines,
                                        messages,
                                        orders,
                                        span: span.clone(),
                                    },
                                );
                            }
                        }
                        if matches!(
                            elem_kind,
                            SysmlElementKind::UseCase
                                | SysmlElementKind::IncludeUseCase
                                | SysmlElementKind::Case
                                | SysmlElementKind::AnalysisCase
                                | SysmlElementKind::VerificationCase
                                | SysmlElementKind::Concern
                                | SysmlElementKind::Viewpoint
                        ) {
                            extract_generic_body_members(file, &elem_id, body, graph);
                        }
                    }
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, mut result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    if elem_kind == SysmlElementKind::AssertConstraint && result_expr.is_none() {
                        result_expr = format_owned_part_feature(usage);
                    }
                    let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                    let custom_keyword = custom_keywords.first().cloned();
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id,
                            type_ref,
                            specializes: vec![],
                            doc,
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword,
                            custom_keywords,
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            }
        }
    }
}

fn extract_generic_body_members(
    file: &str,
    owner: &ElementId,
    body: &[Member],
    graph: &mut DefinitionGraph,
) {
    let insert_member = |graph: &mut DefinitionGraph,
                         m: &Member,
                         u: &Usage,
                         kind: SysmlElementKind,
                         name: String,
                         type_ref: Option<ElementId>,
                         mspan: Span|
     -> ElementId {
        let child_id = owner.child(&name);
        graph
            .element_modifiers
            .insert(child_id.clone(), usage_modifiers(m.visibility, u));
        extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
        let (members, result_expr) = extract_element_body_summary(kind, u.body.as_deref());
        let custom_keywords = all_custom_keywords(&u.prefix.metadata);
        let custom_keyword = custom_keywords.first().cloned();
        graph.generic_elements.insert(
            child_id.clone(),
            SysmlElement {
                id: child_id.clone(),
                name,
                kind,
                is_def: false,
                short_id: u.declaration.id.short_name.as_ref().map(|n| n.value.clone()),
                type_ref,
                specializes: vec![],
                doc: extract_doc_from_members(u.body.as_deref()),
                is_anonymous: false,
                annotated_elements: vec![],
                locale: None,
                language: None,
                custom_keyword,
                custom_keywords,
                members,
                result_expr,
                span: mspan,
            },
        );
        child_id
    };

    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Subject,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Actor(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Actor,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Stakeholder,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::FramedConcern(u) => {
                let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                    u.declaration.specializations.iter().find_map(|spec| match spec {
                        FeatureSpecialization::References(t) => target_ref_to_element_id(t),
                        FeatureSpecialization::Subsets(targets) => {
                            targets.first().and_then(target_ref_to_element_id)
                        }
                        _ => None,
                    })
                });
                if let Some(name) =
                    usage_name(u).or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Concern,
                        name,
                        type_ref,
                        mspan,
                    );
                }
            }
            MemberKind::Usage(u)
                if matches!(
                    u.kind,
                    UsageKind::Include
                        | UsageKind::UseCase
                        | UsageKind::Case
                        | UsageKind::Analysis
                        | UsageKind::Verification
                ) =>
            {
                if let Some(elem_kind) = map_usage_kind(u.kind, u.prefix.portion) {
                    let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                        if u.kind == UsageKind::Include {
                            u.declaration.specializations.iter().find_map(|spec| match spec {
                                FeatureSpecialization::References(t) => target_ref_to_element_id(t),
                                FeatureSpecialization::Subsets(targets) => {
                                    targets.first().and_then(target_ref_to_element_id)
                                }
                                _ => None,
                            })
                        } else {
                            None
                        }
                    });
                    if let Some(name) = usage_name(u)
                        .or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                    {
                        let child_id =
                            insert_member(graph, m, u, elem_kind, name, type_ref, mspan);
                        if let Some(sub_body) = &u.body {
                            extract_body_verifications(file, &child_id, sub_body, graph);
                            extract_generic_body_members(file, &child_id, sub_body, graph);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn extract_body_verifications(
    file: &str,
    owner: &ElementId,
    body: &[Member],
    graph: &mut DefinitionGraph,
) {
    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::RequirementVerification(u) => {
                extract_verify_usage(Some(owner), u, mspan, graph);
            }
            MemberKind::Objective(obj) => {
                if let Some(obj_body) = &obj.body {
                    extract_body_verifications(file, owner, obj_body, graph);
                }
            }
            _ => {}
        }
    }
}

fn extract_verify_usage(
    owner: Option<&ElementId>,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let req = usage
        .declaration
        .specializations
        .iter()
        .find_map(|spec| match spec {
            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
            FeatureSpecialization::Subsets(targets) => {
                targets.first().and_then(target_ref_to_element_id)
            }
            FeatureSpecialization::TypedBy(refs) => {
                refs.first().and_then(|tr| target_ref_to_element_id(&tr.target))
            }
            _ => None,
        })
        .or_else(|| usage_name(usage).map(ElementId::new));
    if let Some(req_id) = req {
        let verifier = owner
            .map(|o| o.short_name().to_string())
            .unwrap_or_else(|| "Verification".to_string());
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Verify,
            requirement: req_id,
            target: verifier,
            is_asserted: false,
            is_negated: false,
            span,
        });
    }
}

fn map_def_kind(kind: DefKind) -> Option<SysmlElementKind> {
    Some(match kind {
        DefKind::Attribute => SysmlElementKind::Attribute,
        DefKind::Enum => SysmlElementKind::Enum,
        DefKind::Item => SysmlElementKind::Item,
        DefKind::Occurrence | DefKind::Individual => SysmlElementKind::Occurrence,
        DefKind::Connection => SysmlElementKind::Connection,
        DefKind::Interface => SysmlElementKind::Interface,
        DefKind::Allocation => SysmlElementKind::Allocation,
        DefKind::Flow => SysmlElementKind::Flow,
        DefKind::Calc => SysmlElementKind::Calc,
        DefKind::Constraint => SysmlElementKind::Constraint,
        DefKind::Concern => SysmlElementKind::Concern,
        DefKind::Case => SysmlElementKind::Case,
        DefKind::Analysis => SysmlElementKind::AnalysisCase,
        DefKind::Verification => SysmlElementKind::VerificationCase,
        DefKind::UseCase => SysmlElementKind::UseCase,
        DefKind::Viewpoint => SysmlElementKind::Viewpoint,
        DefKind::Rendering => SysmlElementKind::Rendering,
        DefKind::Metadata => SysmlElementKind::Metadata,
        _ => return None,
    })
}

fn map_usage_kind(kind: UsageKind, portion: Option<PortionKind>) -> Option<SysmlElementKind> {
    if let Some(p) = portion {
        return Some(match p {
            PortionKind::Timeslice => SysmlElementKind::Timeslice,
            PortionKind::Snapshot => SysmlElementKind::Snapshot,
        });
    }
    Some(match kind {
        UsageKind::Attribute => SysmlElementKind::Attribute,
        UsageKind::Enum => SysmlElementKind::Enum,
        UsageKind::Item => SysmlElementKind::Item,
        UsageKind::Occurrence => SysmlElementKind::Occurrence,
        UsageKind::Connection => SysmlElementKind::Connection,
        UsageKind::Interface => SysmlElementKind::Interface,
        UsageKind::Allocation => SysmlElementKind::Allocation,
        UsageKind::Flow | UsageKind::SuccessionFlow => SysmlElementKind::Flow,
        UsageKind::Calc => SysmlElementKind::Calc,
        UsageKind::Constraint => SysmlElementKind::Constraint,
        UsageKind::Concern => SysmlElementKind::Concern,
        UsageKind::Case => SysmlElementKind::Case,
        UsageKind::Analysis => SysmlElementKind::AnalysisCase,
        UsageKind::Verification => SysmlElementKind::VerificationCase,
        UsageKind::UseCase => SysmlElementKind::UseCase,
        UsageKind::Viewpoint => SysmlElementKind::Viewpoint,
        UsageKind::Rendering => SysmlElementKind::Rendering,
        UsageKind::Metadata => SysmlElementKind::Metadata,
        UsageKind::Perform => SysmlElementKind::PerformAction,
        UsageKind::Accept => SysmlElementKind::AcceptAction,
        UsageKind::Send => SysmlElementKind::SendAction,
        UsageKind::Assign => SysmlElementKind::AssignAction,
        UsageKind::Terminate => SysmlElementKind::TerminateAction,
        UsageKind::IfNode => SysmlElementKind::IfAction,
        UsageKind::WhileLoop | UsageKind::ForLoop => SysmlElementKind::LoopAction,
        UsageKind::Exhibit => SysmlElementKind::ExhibitState,
        UsageKind::Include => SysmlElementKind::IncludeUseCase,
        UsageKind::AssertConstraint => SysmlElementKind::AssertConstraint,
        UsageKind::Event => SysmlElementKind::EventOccurrence,
        UsageKind::Ref | UsageKind::Default => SysmlElementKind::RefUsage,
        _ => return None,
    })
}

fn extract_usage_ref_target(usage: &Usage) -> Option<ElementId> {
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    return Some(id);
                }
            }
            FeatureSpecialization::Subsets(ts) | FeatureSpecialization::Redefines(ts) => {
                if let Some(id) = ts.first().and_then(target_ref_to_element_id) {
                    return Some(id);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_child_views(
    file: &str,
    owner_view: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> Vec<ElementId> {
    let Some(members) = body else {
        return Vec::new();
    };
    let mut children = Vec::new();
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            if u.kind == UsageKind::View {
                if let Some(cname) = usage_name(u) {
                    let child_id = owner_view.child(&cname);
                    let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
                    let mut base_views = Vec::new();
                    if let Some((ty, _)) = first_type_ref(u) {
                        base_views.push(ty);
                    }
                    for spec in &u.declaration.specializations {
                        if let FeatureSpecialization::Subsets(targets)
                        | FeatureSpecialization::Redefines(targets) = spec
                        {
                            for t in targets {
                                if let Some(id) = target_ref_to_element_id(t) {
                                    if !base_views.contains(&id) {
                                        base_views.push(id);
                                    }
                                }
                            }
                        }
                    }
                    let kind = infer_view_kind(&cname, base_views.first());
                    let expose_patterns = extract_expose_patterns(u.body.as_deref());
                    let element_filters = extract_view_filters(u.body.as_deref());
                    let filter_exprs = extract_view_filter_exprs(u.body.as_deref());
                    let rendering = extract_view_rendering(u.body.as_deref());
                    let sub_children = extract_child_views(file, &child_id, u.body.as_deref(), graph);
                    graph.views.insert(
                        child_id.clone(),
                        ViewDef {
                            id: child_id.clone(),
                            name: cname,
                            kind,
                            base_views,
                            is_usage: true,
                            expose_patterns,
                            element_filters,
                            filter_exprs,
                            rendering,
                            child_views: sub_children,
                            include_relationships: Vec::new(),
                            span: mspan,
                        },
                    );
                    children.push(child_id);
                }
            }
        }
    }
    children
}

fn format_owned_part_feature(u: &Usage) -> Option<String> {
    let prefix = if u.prefix.is_variant { "variant " } else { "" };
    if let UsageDetail::Assert { negated } = &u.detail {
        let neg = if *negated { "not " } else { "" };
        let body_expr = u.body.as_deref().and_then(|ms| {
            ms.iter().find_map(|m| match &m.kind {
                MemberKind::Result(e) => Some(format_expr(e)),
                _ => None,
            })
        });
        let target = usage_name(u)
            .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
            .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))
            .or(body_expr)?;
        return Some(format!("{prefix}assert {neg}constraint {target}"));
    }
    let kw = if let Some(p) = u.prefix.portion {
        match p {
            PortionKind::Timeslice => "timeslice ",
            PortionKind::Snapshot => "snapshot ",
        }
    } else {
        match u.kind {
            UsageKind::Ref => "ref ",
            UsageKind::Item => "item ",
            UsageKind::Occurrence => "occurrence ",
            UsageKind::Event => "event ",
            UsageKind::Exhibit => "exhibit state ",
            UsageKind::State => "state ",
            UsageKind::Perform => "perform ",
            UsageKind::Action => "action ",
            UsageKind::Extended => {
                return first_custom_keyword(&u.prefix.metadata).and_then(|ck| {
                    let name = usage_name(u)?;
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    Some(format!("#{ck} {name}{ty}"))
                });
            }
            UsageKind::Default => "",
            _ => return None,
        }
    };
    let name = usage_name(u)
        .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
        .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))?;
    let ty = if usage_name(u).is_some() {
        first_type_ref(u)
            .map(|(t, _)| format!(" : {}", t.short_name()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let val = u
        .value
        .as_ref()
        .map(|v| format!(" = {}", format_expr(&v.expr)))
        .unwrap_or_default();
    Some(format!("{prefix}{kw}{name}{ty}{val}"))
}

fn format_param_usage(u: &Usage) -> Option<String> {
    let dir = u
        .prefix
        .direction
        .map(|d| match map_direction(d) {
            PortDirection::In => "in ",
            PortDirection::Out => "out ",
            PortDirection::InOut => "inout ",
        })
        .unwrap_or("");
    let name = usage_name(u)?;
    let ty = first_type_ref(u)
        .map(|(t, _)| format!(" : {}", t.short_name()))
        .unwrap_or_default();
    let val = u
        .value
        .as_ref()
        .map(|v| format!(" = {}", format_expr(&v.expr)))
        .unwrap_or_default();
    Some(format!("{dir}{name}{ty}{val}"))
}

fn format_req_constraint_line(prefix: &str, u: &Usage) -> String {
    if let Some(expr_str) = u.body.as_deref().and_then(|ms| {
        ms.iter().find_map(|m| match &m.kind {
            MemberKind::Result(e) => Some(format_expr(e)),
            _ => None,
        })
    }) {
        if let Some(n) = usage_name(u) {
            return format!("{prefix} {n} {{ {expr_str} }}");
        }
        return format!("{prefix} {{ {expr_str} }}");
    }
    if let Some(n) = usage_name(u) {
        let ty = first_type_ref(u)
            .map(|(t, _)| format!(" : {}", t.short_name()))
            .unwrap_or_default();
        return format!("{prefix} {n}{ty}");
    }
    first_type_ref(u)
        .map(|(t, _)| format!("{prefix} {}", t.short_name()))
        .unwrap_or_else(|| format!("{prefix} constraint"))
}

fn extract_element_body_summary(
    elem_kind: SysmlElementKind,
    body: Option<&[Member]>,
) -> (Vec<String>, Option<String>) {
    let Some(members) = body else {
        return (Vec::new(), None);
    };
    let mut items = Vec::new();
    let mut result_expr = None;
    for m in members {
        match &m.kind {
            MemberKind::Result(e) => {
                result_expr = Some(format_expr(e));
            }
            MemberKind::Return(r) => {
                if let Some(lbl) = format_param_usage(r) {
                    items.push(format!("return {lbl}"));
                }
            }
            MemberKind::Objective(obj) => {
                if let Some(obj_members) = &obj.body {
                    for om in obj_members {
                        match &om.kind {
                            MemberKind::RequirementConstraint { kind, usage } => {
                                let kw = match kind {
                                    RequirementConstraintKind::Assumption => "assume",
                                    RequirementConstraintKind::Requirement => "require",
                                };
                                items.push(format_req_constraint_line(kw, usage));
                            }
                            MemberKind::Result(e) => {
                                result_expr.get_or_insert_with(|| format_expr(e));
                            }
                            MemberKind::Usage(u) if u.kind == UsageKind::Attribute => {
                                if let Some(lbl) = format_param_usage(u) {
                                    items.push(format!("objective {lbl}"));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            MemberKind::Usage(u) => match elem_kind {
                SysmlElementKind::Enum => {
                    if let Some(n) = usage_name(u) {
                        let val = u
                            .value
                            .as_ref()
                            .map(|v| format!(" = {}", format_expr(&v.expr)))
                            .unwrap_or_default();
                        items.push(format!("{n}{val}"));
                    }
                }
                SysmlElementKind::Calc | SysmlElementKind::Constraint => {
                    if u.prefix.direction.is_some()
                        || matches!(u.kind, UsageKind::Attribute | UsageKind::Default | UsageKind::Ref)
                    {
                        if let Some(lbl) = format_param_usage(u) {
                            items.push(lbl);
                        }
                    }
                }
                SysmlElementKind::Connection
                | SysmlElementKind::Interface
                | SysmlElementKind::Allocation
                | SysmlElementKind::Flow => {
                    if u.prefix.is_end {
                        if let Some(n) = usage_name(u)
                            .or_else(|| end_target_display(u))
                        {
                            let ty = first_type_ref(u)
                                .map(|(t, conj)| {
                                    format!(
                                        " : {}{}",
                                        if conj { "~" } else { "" },
                                        t.short_name()
                                    )
                                })
                                .unwrap_or_default();
                            items.push(format!("end {n}{ty}"));
                        }
                    }
                }
                SysmlElementKind::Case
                | SysmlElementKind::AnalysisCase
                | SysmlElementKind::VerificationCase
                | SysmlElementKind::UseCase => {
                    if u.prefix.direction.is_some() {
                        if let Some(lbl) = format_param_usage(u) {
                            items.push(lbl);
                        }
                    }
                }
                SysmlElementKind::Metadata => {
                    if matches!(
                        u.kind,
                        UsageKind::Attribute
                            | UsageKind::Ref
                            | UsageKind::Default
                            | UsageKind::Item
                    ) {
                        if let Some(lbl) = format_param_usage(u) {
                            items.push(lbl);
                        } else if let Some(redef) = u.declaration.specializations.iter().find_map(|s| match s {
                            FeatureSpecialization::Redefines(t) => t
                                .first()
                                .and_then(target_ref_to_element_id)
                                .map(|id| id.short_name().to_string()),
                            _ => None,
                        }) {
                            let ty = first_type_ref(u)
                                .map(|(t, _)| format!(" : {}", t.short_name()))
                                .unwrap_or_default();
                            let val = u
                                .value
                                .as_ref()
                                .map(|v| format!(" = {}", format_expr(&v.expr)))
                                .unwrap_or_default();
                            items.push(format!(":>> {redef}{ty}{val}"));
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    (items, result_expr)
}

struct ExtractedStateBody {
    children: Vec<StateNode>,
    entry_action: Option<String>,
    do_action: Option<String>,
    exit_action: Option<String>,
}

fn format_state_subaction(kind: StateSubactionKind, action: Option<&Usage>) -> Option<String> {
    let Some(u) = action else {
        return None;
    };
    let label = usage_name(u)
        .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
        .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))
        .or_else(|| format_action_usage_detail(u))
        .unwrap_or_else(|| match kind {
            StateSubactionKind::Entry => "entry".to_string(),
            StateSubactionKind::Do => "do".to_string(),
            StateSubactionKind::Exit => "exit".to_string(),
        });
    Some(label)
}

fn extract_state_body(
    file: &str,
    owner_state: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> ExtractedStateBody {
    let Some(members) = body else {
        return ExtractedStateBody {
            children: Vec::new(),
            entry_action: None,
            do_action: None,
            exit_action: None,
        };
    };
    let mut children = Vec::new();
    let mut entry_action = None;
    let mut do_action = None;
    let mut exit_action = None;
    let mut prev_state: Option<String> = None;

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::StateSubaction { kind, action } => {
                let lbl = format_state_subaction(*kind, action.as_ref());
                match kind {
                    StateSubactionKind::Entry => {
                        if lbl.is_some() {
                            entry_action = lbl;
                        }
                        prev_state = Some("start".to_string());
                    }
                    StateSubactionKind::Do => {
                        if lbl.is_some() {
                            do_action = lbl;
                        }
                    }
                    StateSubactionKind::Exit => {
                        if lbl.is_some() {
                            exit_action = lbl;
                        }
                    }
                }
            }
            MemberKind::InitialNode(qn) => {
                let target_name = qn.to_display_string();
                if target_name != "start" {
                    graph.transitions.push(TransitionEdge {
                        id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                        owner_scope: owner_state.clone(),
                        name: None,
                        source: "start".to_string(),
                        target: target_name.clone(),
                        trigger: None,
                        guard: None,
                        effect: None,
                        span: mspan,
                    });
                }
                prev_state = Some(target_name);
            }
            MemberKind::Usage(u) => {
                if u.kind == UsageKind::State {
                    let name = usage_name(u).unwrap_or_else(|| "state".to_string());
                    let child_id = owner_state.child(&name);
                    extract_prefix_metadata(&u.prefix.metadata, &child_id, &mspan, graph);
                    extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
                    let doc = extract_doc_from_members(u.body.as_deref());
                    let type_def = first_type_ref(u)
                        .map(|(id, _)| id)
                        .or_else(|| extract_usage_ref_target(u));
                    let nested = extract_state_body(file, &child_id, u.body.as_deref(), graph);
                    children.push(StateNode {
                        id: child_id,
                        name: name.clone(),
                        is_def: false,
                        type_def,
                        is_parallel: u.is_parallel,
                        entry_action: nested.entry_action,
                        do_action: nested.do_action,
                        exit_action: nested.exit_action,
                        doc,
                        children: nested.children,
                        span: mspan.clone(),
                    });
                    if m.leading_then {
                        if let Some(ref src) = prev_state {
                            graph.transitions.push(TransitionEdge {
                                id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                                owner_scope: owner_state.clone(),
                                name: None,
                                source: src.clone(),
                                target: name.clone(),
                                trigger: None,
                                guard: None,
                                effect: None,
                                span: mspan,
                            });
                        }
                    }
                    prev_state = Some(name);
                } else if let UsageDetail::Succession { source, target } = &u.detail {
                    let src_name = source
                        .as_deref()
                        .map(|s| target_ref_display(&s.target))
                        .or_else(|| prev_state.clone());
                    if let Some(src) = src_name {
                        let dst_name = target_ref_display(&target.target);
                        graph.transitions.push(TransitionEdge {
                            id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                            owner_scope: owner_state.clone(),
                            name: usage_name(u),
                            source: src,
                            target: dst_name.clone(),
                            trigger: None,
                            guard: None,
                            effect: None,
                            span: mspan,
                        });
                        prev_state = Some(dst_name);
                    }
                } else if let UsageDetail::Transition {
                    source,
                    trigger,
                    guard,
                    effect,
                    target,
                    ..
                } = &u.detail
                {
                    let src_name = source
                        .as_ref()
                        .map(target_ref_display)
                        .or_else(|| prev_state.clone());
                    if let (Some(src), Some(tgt)) = (src_name, target) {
                        let dst_name = target_ref_display(&tgt.target);
                        let trigger_str = trigger.as_deref().and_then(format_trigger_detail);
                        let guard_str = guard.as_deref().map(format_expr);
                        let effect_str = effect.as_deref().and_then(format_effect_usage);
                        graph.transitions.push(TransitionEdge {
                            id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                            owner_scope: owner_state.clone(),
                            name: usage_name(u),
                            source: src,
                            target: dst_name.clone(),
                            trigger: trigger_str,
                            guard: guard_str,
                            effect: effect_str,
                            span: mspan,
                        });
                        prev_state = Some(dst_name);
                    }
                }
            }
            _ => {}
        }
    }
    ExtractedStateBody {
        children,
        entry_action,
        do_action,
        exit_action,
    }
}

fn format_trigger_detail(detail: &UsageDetail) -> Option<String> {
    let UsageDetail::Accept { payload, trigger, .. } = detail else {
        return None;
    };
    if let Some(trig) = trigger {
        let kw = match trig.kind {
            TriggerKind::At => "at",
            TriggerKind::After => "after",
            TriggerKind::When => "when",
        };
        return Some(format!("{kw} {}", format_expr(&trig.expr)));
    }
    let name = payload
        .id
        .name
        .as_ref()
        .or(payload.id.short_name.as_ref())
        .map(|n| n.value.clone());
    let ty = payload.specializations.iter().find_map(|s| match s {
        FeatureSpecialization::TypedBy(refs) => {
            refs.first().and_then(|r| target_ref_to_element_id(&r.target))
        }
        _ => None,
    });
    match (name, ty) {
        (Some(n), Some(t)) => Some(format!("{n} : {}", t.short_name())),
        (Some(n), None) => Some(n),
        (None, Some(t)) => Some(t.short_name().to_string()),
        (None, None) => None,
    }
}

fn format_effect_usage(u: &Usage) -> Option<String> {
    usage_name(u).or_else(|| first_type_ref(u).map(|(id, _)| id.short_name().to_string()))
}

fn collect_nested_part_satisfies(
    file: &str,
    part_id: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) {
    let Some(members) = body else {
        return;
    };
    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        if let MemberKind::Usage(u) = &m.kind {
            match u.kind {
                UsageKind::Satisfy => extract_satisfy_usage(part_id, u, mspan, graph),
                UsageKind::Connection
                | UsageKind::Interface
                | UsageKind::Flow
                | UsageKind::SuccessionFlow
                | UsageKind::Allocation
                | UsageKind::Binding
                | UsageKind::Extended => {
                    graph
                        .connections
                        .extend(build_connection_edges(part_id, u, mspan));
                }
                UsageKind::Part => {
                    if let Some(pname) = usage_name(u) {
                        collect_nested_part_satisfies(
                            file,
                            &part_id.child(&pname),
                            u.body.as_deref(),
                            graph,
                        );
                    }
                }
                UsageKind::Exhibit | UsageKind::State => {
                    let sname = usage_name(u).or_else(|| {
                        first_type_ref(u)
                            .map(|(id, _)| id.short_name().to_string())
                            .or_else(|| extract_usage_ref_target(u).map(|id| id.short_name().to_string()))
                    });
                    if let Some(sname) = sname {
                        let sid = part_id.child(&sname);
                        let doc = extract_doc_from_members(u.body.as_deref());
                        let type_def = first_type_ref(u)
                            .map(|(id, _)| id)
                            .or_else(|| extract_usage_ref_target(u));
                        let st_body =
                            extract_state_body(file, &sid, u.body.as_deref(), graph);
                        graph.states.insert(
                            sid.clone(),
                            StateNode {
                                id: sid,
                                name: sname,
                                is_def: false,
                                type_def,
                                is_parallel: u.is_parallel,
                                entry_action: st_body.entry_action,
                                do_action: st_body.do_action,
                                exit_action: st_body.exit_action,
                                doc,
                                children: st_body.children,
                                span: mspan,
                            },
                        );
                    }
                }
                UsageKind::Perform | UsageKind::Action => {
                    if u.body.as_ref().is_some_and(|b| !b.is_empty()) {
                        if let Some(aname) = usage_name(u) {
                            let aid = part_id.child(&aname);
                            let doc = extract_doc_from_members(u.body.as_deref());
                            let type_def = first_type_ref(u).map(|(id, _)| id);
                            let (children, params, return_param) =
                                extract_action_body(file, &aid, u.body.as_deref(), graph);
                            graph.actions.insert(
                                aid.clone(),
                                ActionNode {
                                    id: aid,
                                    name: aname,
                                    kind: if u.kind == UsageKind::Perform {
                                        ActionNodeKind::Perform
                                    } else {
                                        ActionNodeKind::Action
                                    },
                                    is_def: false,
                                    type_def,
                                    params,
                                    detail: None,
                                    return_param,
                                    doc,
                                    children,
                                    span: mspan,
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

struct ExtractedReqBody {
    subject: Option<RequirementSubject>,
    attributes: Vec<AttributeUsage>,
    assume_constraints: Vec<String>,
    require_constraints: Vec<String>,
    actors: Vec<String>,
    stakeholders: Vec<String>,
    framed_concerns: Vec<ElementId>,
    children: Vec<ElementId>,
}

fn extract_requirement_body(
    file: &str,
    owner_req: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> ExtractedReqBody {
    let Some(members) = body else {
        return ExtractedReqBody {
            subject: None,
            attributes: Vec::new(),
            assume_constraints: Vec::new(),
            require_constraints: Vec::new(),
            actors: Vec::new(),
            stakeholders: Vec::new(),
            framed_concerns: Vec::new(),
            children: Vec::new(),
        };
    };
    let mut subject: Option<RequirementSubject> = None;
    let mut attributes = Vec::new();
    let mut assume_constraints = Vec::new();
    let mut require_constraints = Vec::new();
    let mut actors = Vec::new();
    let mut stakeholders = Vec::new();
    let mut framed_concerns = Vec::new();
    let mut children = Vec::new();

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if subject.is_none() {
                    if let Some(sname) = usage_name(u) {
                        subject = Some(RequirementSubject {
                            name: sname,
                            type_def: first_type_ref(u).map(|(id, _)| id),
                            value_expr: u.value.as_ref().map(|v| format_expr(&v.expr)),
                            span: mspan,
                        });
                    }
                }
            }
            MemberKind::Actor(u) => {
                if let Some(lbl) = format_param_usage(u) {
                    actors.push(lbl);
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(lbl) = format_param_usage(u) {
                    stakeholders.push(lbl);
                }
            }
            MemberKind::FramedConcern(u) => {
                if let Some(cid) = first_type_ref(u)
                    .map(|(id, _)| id)
                    .or_else(|| extract_usage_ref_target(u))
                    .or_else(|| usage_name(u).map(ElementId::new))
                {
                    framed_concerns.push(cid);
                }
            }
            MemberKind::RequirementConstraint { kind, usage } => {
                let prefix = match kind {
                    RequirementConstraintKind::Assumption => "assume",
                    RequirementConstraintKind::Requirement => "require",
                };
                let line = format_req_constraint_line(prefix, usage);
                match kind {
                    RequirementConstraintKind::Assumption => assume_constraints.push(line),
                    RequirementConstraintKind::Requirement => require_constraints.push(line),
                }
            }
            MemberKind::Usage(u) => match u.kind {
                UsageKind::Attribute => {
                    if let Some(attr) = build_attribute_usage(owner_req, u, mspan) {
                        attributes.push(attr);
                    }
                }
                UsageKind::Requirement => {
                    if let Some(name) = usage_name(u) {
                        let child_id = owner_req.child(&name);
                        let short_id = u.declaration.id.short_name.as_ref().map(|n| n.value.clone());
                        let doc = extract_doc_from_members(u.body.as_deref());
                        let type_def = first_type_ref(u).map(|(id, _)| id);
                        graph
                            .element_modifiers
                            .insert(child_id.clone(), usage_modifiers(m.visibility, u));
                        let child_body =
                            extract_requirement_body(file, &child_id, u.body.as_deref(), graph);
                        graph.requirements.insert(
                            child_id.clone(),
                            RequirementNode {
                                id: child_id.clone(),
                                short_id,
                                name,
                                type_def,
                                subject: child_body.subject,
                                attributes: child_body.attributes,
                                assume_constraints: child_body.assume_constraints,
                                require_constraints: child_body.require_constraints,
                                actors: child_body.actors,
                                stakeholders: child_body.stakeholders,
                                framed_concerns: child_body.framed_concerns,
                                children: child_body.children,
                                doc,
                                is_usage: true,
                                span: mspan,
                            },
                        );
                        children.push(child_id);
                    }
                }
                UsageKind::AssertConstraint => {
                    if let Some(line) = format_owned_part_feature(u) {
                        require_constraints.push(line);
                    }
                }
                UsageKind::Metadata => {
                    extract_metadata_usage(owner_req, u, mspan.clone(), graph);
                    insert_metadata_element_if_anchored(owner_req, u, mspan, graph);
                }
                UsageKind::Satisfy => {
                    extract_satisfy_usage(owner_req, u, mspan, graph);
                }
                _ => {}
            },
            _ => {}
        }
    }

    ExtractedReqBody {
        subject,
        attributes,
        assume_constraints,
        require_constraints,
        actors,
        stakeholders,
        framed_concerns,
        children,
    }
}

fn extract_satisfy_usage(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let req = usage
        .declaration
        .specializations
        .iter()
        .find_map(|spec| match spec {
            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
            FeatureSpecialization::Subsets(targets) => {
                targets.first().and_then(target_ref_to_element_id)
            }
            FeatureSpecialization::TypedBy(refs) => {
                refs.first().and_then(|tr| target_ref_to_element_id(&tr.target))
            }
            _ => None,
        })
        .or_else(|| usage_name(usage).map(ElementId::new));
    if let (Some(req_id), UsageDetail::Satisfy { asserted, negated, by }) = (req, &usage.detail) {
        let target = by
            .as_ref()
            .map(target_ref_display)
            .unwrap_or_else(|| owner.short_name().to_string());
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Satisfy,
            requirement: req_id,
            target,
            is_asserted: *asserted,
            is_negated: *negated,
            span,
        });
    }
}

fn extract_doc_from_members(body: Option<&[Member]>) -> Option<String> {
    body.and_then(|members| {
        members
            .iter()
            .find_map(|m| match &m.kind {
                MemberKind::Doc(d) => Some(d.body.trim().to_string()),
                _ => None,
            })
            .or_else(|| {
                members.iter().find_map(|m| match &m.kind {
                    MemberKind::Objective(obj) => extract_doc_from_members(obj.body.as_deref()),
                    _ => None,
                })
            })
    })
}

fn extract_expose_patterns(body: Option<&[Member]>) -> Vec<String> {
    let mut expose_patterns = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Expose(imp) = &m.kind {
                let mut pat = imp.target.to_display_string();
                if imp.is_recursive {
                    pat.push_str("::**");
                } else if imp.is_namespace {
                    pat.push_str("::*");
                }
                expose_patterns.push(pat);
            }
        }
    }
    expose_patterns
}

fn unwrap_paren_expr(mut expr: &Expr) -> &Expr {
    while let ExprKind::Sequence(items) = &expr.kind {
        if items.len() == 1 {
            expr = &items[0];
        } else {
            break;
        }
    }
    expr
}

fn extract_chained_metadata_access(expr: &Expr) -> Option<(String, String, String)> {
    let ExprKind::ChainStep { target, member } = &expr.kind else {
        return None;
    };
    let prop = target_ref_display(member);
    let inner = unwrap_paren_expr(target);
    match &inner.kind {
        ExprKind::Classification {
            op:
                ClassificationOp::AtType
                | ClassificationOp::MetaAtType
                | ClassificationOp::Meta
                | ClassificationOp::As,
            operand: Some(obj),
            ty,
        } => {
            let target_str = match &unwrap_paren_expr(obj).kind {
                ExprKind::MetadataAccess { target } => target.to_display_string(),
                _ => format_expr(obj),
            };
            Some((target_str, target_ref_display(ty), prop))
        }
        ExprKind::MetadataAccess { target } => Some((target.to_display_string(), String::new(), prop)),
        _ => None,
    }
}

fn extract_property_path(expr: &Expr) -> Option<(Option<String>, String)> {
    match &expr.kind {
        ExprKind::Ref(qn) => {
            let disp = qn.to_display_string();
            if let Some((meta, prop)) = disp.rsplit_once("::") {
                Some((Some(meta.to_string()), prop.to_string()))
            } else {
                Some((None, disp))
            }
        }
        ExprKind::ChainStep { target, member } => {
            let prop = target_ref_display(member);
            let meta = match &target.kind {
                ExprKind::Ref(qn) => Some(qn.to_display_string()),
                ExprKind::Classification {
                    op: ClassificationOp::AtType | ClassificationOp::MetaAtType | ClassificationOp::Meta,
                    operand: None,
                    ty,
                } => Some(target_ref_display(ty)),
                _ => None,
            };
            Some((meta, prop))
        }
        _ => None,
    }
}

fn build_property_cmp(lhs: &Expr, op: FilterCmpOp, rhs: &Expr) -> FilterExpr {
    if let Some((target, metaclass, property)) = extract_chained_metadata_access(lhs) {
        FilterExpr::ChainedPropertyCheck {
            target,
            metaclass,
            property,
            op: Some(op),
            expected: Some(format_expr(rhs)),
        }
    } else if let Some((metaclass, property)) = extract_property_path(lhs) {
        FilterExpr::PropertyCheck {
            metaclass,
            property,
            op: Some(op),
            expected: Some(format_expr(rhs)),
        }
    } else {
        FilterExpr::Raw(format!("{} {:?}", format_expr(lhs), op))
    }
}

fn expr_to_filter_expr(expr: &Expr) -> FilterExpr {
    match &expr.kind {
        ExprKind::Literal(Literal::Bool(b)) => FilterExpr::BoolLiteral(*b),
        ExprKind::Unary {
            op: UnaryOp::Not,
            operand,
        } => FilterExpr::Not(Box::new(expr_to_filter_expr(operand))),
        ExprKind::Classification {
            op:
                ClassificationOp::AtType
                | ClassificationOp::MetaAtType
                | ClassificationOp::Meta
                | ClassificationOp::IsType
                | ClassificationOp::HasType,
            ty,
            ..
        } => FilterExpr::HasMetadata(target_ref_display(ty)),
        ExprKind::Binary { op, lhs, rhs } => match op {
            BinaryOp::CondAnd | BinaryOp::AndAmp => FilterExpr::And(
                Box::new(expr_to_filter_expr(lhs)),
                Box::new(expr_to_filter_expr(rhs)),
            ),
            BinaryOp::CondOr | BinaryOp::OrBar => FilterExpr::Or(
                Box::new(expr_to_filter_expr(lhs)),
                Box::new(expr_to_filter_expr(rhs)),
            ),
            BinaryOp::Eq | BinaryOp::Same => build_property_cmp(lhs, FilterCmpOp::Eq, rhs),
            BinaryOp::NotEq | BinaryOp::NotSame => build_property_cmp(lhs, FilterCmpOp::Ne, rhs),
            BinaryOp::Lt => build_property_cmp(lhs, FilterCmpOp::Lt, rhs),
            BinaryOp::LtEq => build_property_cmp(lhs, FilterCmpOp::Le, rhs),
            BinaryOp::Gt => build_property_cmp(lhs, FilterCmpOp::Gt, rhs),
            BinaryOp::GtEq => build_property_cmp(lhs, FilterCmpOp::Ge, rhs),
            _ => FilterExpr::Raw(format_expr(expr)),
        },
        ExprKind::Ref(_) | ExprKind::ChainStep { .. } => {
            if let Some((target, metaclass, property)) = extract_chained_metadata_access(expr) {
                FilterExpr::ChainedPropertyCheck {
                    target,
                    metaclass,
                    property,
                    op: None,
                    expected: None,
                }
            } else if let Some((metaclass, property)) = extract_property_path(expr) {
                FilterExpr::PropertyCheck {
                    metaclass,
                    property,
                    op: None,
                    expected: None,
                }
            } else {
                FilterExpr::Raw(format_expr(expr))
            }
        }
        _ => FilterExpr::Raw(format_expr(expr)),
    }
}

fn extract_view_filter_exprs(body: Option<&[Member]>) -> Vec<FilterExpr> {
    let mut exprs = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Filter(expr) = &m.kind {
                exprs.push(expr_to_filter_expr(expr));
            }
        }
    }
    exprs
}

fn extract_view_rendering(body: Option<&[Member]>) -> Option<String> {
    let members = body?;
    for m in members {
        if let MemberKind::Render(u) = &m.kind {
            if let Some((type_id, _)) = first_type_ref(u) {
                return Some(type_id.0);
            }
            for spec in &u.declaration.specializations {
                match spec {
                    FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                        if let Some(id) = t.first().and_then(target_ref_to_element_id) {
                            return Some(id.0);
                        }
                    }
                    FeatureSpecialization::References(t) => {
                        if let Some(id) = target_ref_to_element_id(t) {
                            return Some(id.0);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(name) = usage_name(u) {
                return Some(name);
            }
        }
    }
    None
}

fn all_custom_keywords(metadata: &[QualifiedName]) -> Vec<String> {
    metadata
        .iter()
        .filter_map(|qn| {
            let s = qn.to_display_string();
            let short = s.rsplit("::").next().unwrap_or(&s).trim().to_string();
            (!short.is_empty()).then_some(short)
        })
        .collect()
}

#[allow(dead_code)]
fn first_custom_keyword(metadata: &[QualifiedName]) -> Option<String> {
    all_custom_keywords(metadata).into_iter().next()
}

fn extract_usage_specializes(usage: &Usage) -> Vec<ElementId> {
    let mut specs = Vec::new();
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                for item in t {
                    if let Some(id) = target_ref_to_element_id(item) {
                        specs.push(id);
                    }
                }
            }
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    specs.push(id);
                }
            }
            _ => {}
        }
    }
    specs
}

fn infer_kind_from_base_type(base_type: &str) -> Option<SysmlElementKind> {
    let short = base_type.rsplit("::").next().unwrap_or(base_type);
    let lower = short.to_ascii_lowercase();
    if lower.contains("attribute") {
        Some(SysmlElementKind::Attribute)
    } else if lower.contains("enum") {
        Some(SysmlElementKind::Enum)
    } else if lower.contains("item") {
        Some(SysmlElementKind::Item)
    } else if lower.contains("connection") {
        Some(SysmlElementKind::Connection)
    } else if lower.contains("interface") {
        Some(SysmlElementKind::Interface)
    } else if lower.contains("allocation") {
        Some(SysmlElementKind::Allocation)
    } else if lower.contains("flow") {
        Some(SysmlElementKind::Flow)
    } else if lower.contains("constraint") {
        Some(SysmlElementKind::Constraint)
    } else if lower.contains("concern") {
        Some(SysmlElementKind::Concern)
    } else if lower.contains("calculation") || lower == "calc" {
        Some(SysmlElementKind::Calc)
    } else if lower.contains("analysiscase") {
        Some(SysmlElementKind::AnalysisCase)
    } else if lower.contains("verificationcase") {
        Some(SysmlElementKind::VerificationCase)
    } else if lower.contains("usecase") {
        Some(SysmlElementKind::UseCase)
    } else if lower.contains("case") {
        Some(SysmlElementKind::Case)
    } else if lower.contains("viewpoint") {
        Some(SysmlElementKind::Viewpoint)
    } else if lower.contains("rendering") {
        Some(SysmlElementKind::Rendering)
    } else if lower.contains("metadata") {
        Some(SysmlElementKind::Metadata)
    } else if lower.contains("occurrence") || lower.contains("usage") {
        Some(SysmlElementKind::Occurrence)
    } else {
        None
    }
}

fn extract_semantic_metadata_def(
    id: &ElementId,
    name: &str,
    short_name: Option<String>,
    specializes: &[ElementId],
    body: Option<&[Member]>,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let is_semantic = specializes
        .iter()
        .any(|s| s.short_name().eq_ignore_ascii_case("SemanticMetadata"));
    let mut base_type: Option<String> = None;
    let mut annotated_element_types: Vec<String> = Vec::new();
    if let Some(members) = body {
        for m in members {
            let MemberKind::Usage(u) = &m.kind else {
                continue;
            };
            let key = usage_name(u).or_else(|| {
                u.declaration.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|tid| tid.short_name().to_string()),
                    _ => None,
                })
            });
            match key.as_deref() {
                Some("baseType") => {
                    if let Some(val) = &u.value {
                        let extracted = match &val.expr.kind {
                            ExprKind::Classification { ty, .. } => target_ref_display(ty),
                            ExprKind::Ref(qn) => qn.to_display_string(),
                            _ => format_expr(&val.expr),
                        };
                        base_type = Some(extracted);
                    }
                }
                Some("annotatedElement") => {
                    for spec in &u.declaration.specializations {
                        match spec {
                            FeatureSpecialization::TypedBy(refs) => {
                                for r in refs {
                                    let disp = target_ref_display(&r.target);
                                    if !disp.is_empty() && !annotated_element_types.contains(&disp) {
                                        annotated_element_types.push(disp);
                                    }
                                }
                            }
                            FeatureSpecialization::Subsets(targets) => {
                                for t in targets {
                                    let disp = target_ref_display(t);
                                    if !disp.is_empty() && !annotated_element_types.contains(&disp) {
                                        annotated_element_types.push(disp);
                                    }
                                }
                            }
                            FeatureSpecialization::References(t) => {
                                let disp = target_ref_display(t);
                                if !disp.is_empty() && !annotated_element_types.contains(&disp) {
                                    annotated_element_types.push(disp);
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(val) = &u.value {
                        let extracted = match &val.expr.kind {
                            ExprKind::Classification { ty, .. } => target_ref_display(ty),
                            ExprKind::Ref(qn) => qn.to_display_string(),
                            _ => format_expr(&val.expr),
                        };
                        if !extracted.is_empty() && !annotated_element_types.contains(&extracted) {
                            annotated_element_types.push(extracted);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if !is_semantic && base_type.is_none() && annotated_element_types.is_empty() {
        return;
    }
    let inferred_kind = base_type.as_deref().and_then(infer_kind_from_base_type);
    graph.semantic_metadata_defs.insert(
        id.clone(),
        SemanticMetadataDef {
            id: id.clone(),
            name: name.to_string(),
            short_name,
            base_type,
            annotated_element_types,
            inferred_kind,
            span,
        },
    );
}

fn extract_view_filters(body: Option<&[Member]>) -> Vec<String> {
    fn collect_expr(expr: &Expr, out: &mut Vec<String>) {
        match &expr.kind {
            ExprKind::Literal(Literal::Bool(false)) => out.push("false".to_string()),
            ExprKind::Classification {
                op:
                    ClassificationOp::AtType
                    | ClassificationOp::MetaAtType
                    | ClassificationOp::Meta
                    | ClassificationOp::IsType
                    | ClassificationOp::HasType,
                ty,
                ..
            } => out.push(target_ref_display(ty)),
            ExprKind::Binary {
                op: BinaryOp::CondOr | BinaryOp::OrBar | BinaryOp::CondAnd | BinaryOp::AndAmp,
                lhs,
                rhs,
            } => {
                collect_expr(lhs, out);
                collect_expr(rhs, out);
            }
            _ => {}
        }
    }

    let mut filters = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Filter(expr) = &m.kind {
                collect_expr(expr, &mut filters);
            }
        }
    }
    filters
}

fn infer_standard_view_kind(type_ref: &ElementId) -> Option<ViewKind> {
    let s = type_ref.short_name();
    if s.eq_ignore_ascii_case("StateTransitionView")
        || s.eq_ignore_ascii_case("stv")
        || s.contains("StateTransition")
    {
        Some(ViewKind::StateTransition)
    } else if s.eq_ignore_ascii_case("ActionFlowView")
        || s.eq_ignore_ascii_case("afv")
        || s.contains("ActionFlow")
    {
        Some(ViewKind::ActionFlow)
    } else if s.eq_ignore_ascii_case("SequenceView")
        || s.eq_ignore_ascii_case("sv")
        || s.contains("Sequence")
    {
        Some(ViewKind::Sequence)
    } else if s.eq_ignore_ascii_case("InterconnectionView")
        || s.eq_ignore_ascii_case("iv")
        || s.contains("Interconnection")
        || s.contains("Nested")
    {
        Some(ViewKind::Interconnection)
    } else if s.eq_ignore_ascii_case("GeometryView")
        || s.eq_ignore_ascii_case("gev")
        || s.contains("Geometry")
        || s.contains("Spatial")
    {
        Some(ViewKind::Geometry)
    } else if s.eq_ignore_ascii_case("GridView")
        || s.eq_ignore_ascii_case("grv")
        || s.contains("Grid")
        || s.contains("Table")
        || s.contains("Tabular")
        || s.contains("Matrix")
    {
        Some(ViewKind::Grid)
    } else if s.eq_ignore_ascii_case("BrowserView")
        || s.eq_ignore_ascii_case("bv")
        || s.contains("Browser")
    {
        Some(ViewKind::Browser)
    } else if s.eq_ignore_ascii_case("GeneralView")
        || s.eq_ignore_ascii_case("gv")
        || s.contains("General")
    {
        Some(ViewKind::General)
    } else {
        None
    }
}

fn infer_view_kind(name: &str, type_ref: Option<&ElementId>) -> ViewKind {
    if let Some(tr) = type_ref {
        if let Some(kind) = infer_standard_view_kind(tr) {
            return kind;
        }
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("state") || lower.contains("transition") {
        ViewKind::StateTransition
    } else if lower.contains("action") || lower.contains("flow") || lower.contains("behavior") {
        ViewKind::ActionFlow
    } else if lower.contains("sequence") {
        ViewKind::Sequence
    } else if lower.contains("interconnection")
        || lower.contains("interface")
        || lower.contains("nested")
    {
        ViewKind::Interconnection
    } else if lower.contains("geometry") || lower.contains("spatial") {
        ViewKind::Geometry
    } else if lower.contains("grid") || lower.contains("matrix") {
        ViewKind::Grid
    } else if lower.contains("browser") {
        ViewKind::Browser
    } else {
        ViewKind::General
    }
}

fn resolve_inherited_view_kinds(graph: &mut DefinitionGraph) {
    fn find_base_view_id(
        views: &BTreeMap<ElementId, ViewDef>,
        view_id: &ElementId,
        base: &ElementId,
    ) -> Option<ElementId> {
        let short = base.short_name();
        let scope_prefix = view_id.as_str().rsplit_once("::").map(|(p, _)| p);
        if views.contains_key(base) {
            Some(base.clone())
        } else if let Some(prefix) = scope_prefix {
            let sibling = ElementId::new(format!("{prefix}::{short}"));
            if views.contains_key(&sibling) {
                Some(sibling)
            } else {
                views
                    .values()
                    .find(|v| v.name == short || v.id.as_str().ends_with(&format!("::{short}")))
                    .map(|v| v.id.clone())
            }
        } else {
            views
                .values()
                .find(|v| v.name == short || v.id.as_str().ends_with(&format!("::{short}")))
                .map(|v| v.id.clone())
        }
    }

    fn resolve_recursive(
        views: &BTreeMap<ElementId, ViewDef>,
        view_id: &ElementId,
        visited: &mut BTreeSet<ElementId>,
    ) -> Option<ViewKind> {
        if !visited.insert(view_id.clone()) {
            return None;
        }
        let view = views.get(view_id)?;
        for base in &view.base_views {
            if let Some(kind) = infer_standard_view_kind(base) {
                return Some(kind);
            }
        }
        for base in &view.base_views {
            if let Some(tid) = find_base_view_id(views, view_id, base) {
                if let Some(kind) = resolve_recursive(views, &tid, visited) {
                    return Some(kind);
                }
            }
        }
        None
    }

    fn resolve_filters_recursive(
        views: &BTreeMap<ElementId, ViewDef>,
        view_id: &ElementId,
        visited: &mut BTreeSet<ElementId>,
    ) -> Vec<String> {
        if !visited.insert(view_id.clone()) {
            return Vec::new();
        }
        let Some(view) = views.get(view_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for base in &view.base_views {
            if let Some(tid) = find_base_view_id(views, view_id, base) {
                for f in resolve_filters_recursive(views, &tid, visited) {
                    if !out.contains(&f) {
                        out.push(f);
                    }
                }
            }
        }
        for f in &view.element_filters {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
        out
    }

    fn resolve_render_recursive(
        views: &BTreeMap<ElementId, ViewDef>,
        view_id: &ElementId,
        visited: &mut BTreeSet<ElementId>,
    ) -> Option<String> {
        if !visited.insert(view_id.clone()) {
            return None;
        }
        let view = views.get(view_id)?;
        if let Some(r) = &view.rendering {
            return Some(r.clone());
        }
        for base in &view.base_views {
            if let Some(tid) = find_base_view_id(views, view_id, base) {
                if let Some(r) = resolve_render_recursive(views, &tid, visited) {
                    return Some(r);
                }
            }
        }
        None
    }

    fn resolve_filter_exprs_recursive(
        views: &BTreeMap<ElementId, ViewDef>,
        view_id: &ElementId,
        visited: &mut BTreeSet<ElementId>,
    ) -> Vec<FilterExpr> {
        if !visited.insert(view_id.clone()) {
            return Vec::new();
        }
        let Some(view) = views.get(view_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for base in &view.base_views {
            if let Some(tid) = find_base_view_id(views, view_id, base) {
                for expr in resolve_filter_exprs_recursive(views, &tid, visited) {
                    if !out.contains(&expr) {
                        out.push(expr);
                    }
                }
            }
        }
        for expr in &view.filter_exprs {
            if !out.contains(expr) {
                out.push(expr.clone());
            }
        }
        out
    }

    let ids: Vec<ElementId> = graph.views.keys().cloned().collect();
    for id in ids {
        let mut visited = BTreeSet::new();
        let kind_opt = resolve_recursive(&graph.views, &id, &mut visited);
        let mut f_visited = BTreeSet::new();
        let filters = resolve_filters_recursive(&graph.views, &id, &mut f_visited);
        let mut fe_visited = BTreeSet::new();
        let filter_exprs = resolve_filter_exprs_recursive(&graph.views, &id, &mut fe_visited);
        let mut r_visited = BTreeSet::new();
        let rendering = resolve_render_recursive(&graph.views, &id, &mut r_visited);
        if let Some(v) = graph.views.get_mut(&id) {
            if let Some(kind) = kind_opt {
                v.kind = kind;
            }
            if !filters.is_empty() {
                v.element_filters = filters;
            }
            if !filter_exprs.is_empty() {
                v.filter_exprs = filter_exprs;
            }
            if v.rendering.is_none() {
                v.rendering = rendering.clone();
            }
            if kind_opt.is_none() && v.kind == ViewKind::General {
                if let Some(render_short) = v
                    .rendering
                    .as_deref()
                    .map(|r| r.rsplit("::").next().unwrap_or(r))
                {
                    if render_short.eq_ignore_ascii_case("asInterconnectionDiagram") {
                        v.kind = ViewKind::Interconnection;
                    } else if render_short.eq_ignore_ascii_case("asElementTable") {
                        v.kind = ViewKind::Grid;
                    }
                }
            }
        }
    }
}

fn resolve_semantic_metadata_extensions(graph: &mut DefinitionGraph) {
    if graph.semantic_metadata_defs.is_empty() {
        return;
    }
    let defs: Vec<SemanticMetadataDef> = graph.semantic_metadata_defs.values().cloned().collect();
    for elem in graph.generic_elements.values_mut() {
        let keywords: Vec<String> = if !elem.custom_keywords.is_empty() {
            elem.custom_keywords.clone()
        } else if let Some(kw) = &elem.custom_keyword {
            vec![kw.clone()]
        } else {
            continue;
        };
        for kw in &keywords {
            let Some(def) = defs.iter().find(|def| {
                def.name.eq_ignore_ascii_case(kw)
                    || def
                        .short_name
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(kw))
                    || def.id.short_name().eq_ignore_ascii_case(kw)
            }) else {
                continue;
            };
            if elem.kind != SysmlElementKind::Metadata {
                if let Some(kind) = def.inferred_kind {
                    elem.kind = kind;
                }
            }
            if let Some(base) = &def.base_type {
                let base_id = ElementId::new(base.as_str());
                if !elem
                    .specializes
                    .iter()
                    .any(|s| s == &base_id || s.short_name() == base_id.short_name())
                {
                    elem.specializes.push(base_id);
                }
            }
        }
    }
}

fn sysml_element_metaclass(elem: &SysmlElement) -> &'static str {
    match (elem.kind, elem.is_def) {
        (SysmlElementKind::Attribute, true) => "AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "AttributeUsage",
        (SysmlElementKind::Enum, true) => "EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "EnumerationUsage",
        (SysmlElementKind::Item, true) => "ItemDefinition",
        (SysmlElementKind::Item, false) => "ItemUsage",
        (SysmlElementKind::Occurrence, true) => "OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "OccurrenceUsage",
        (SysmlElementKind::Connection, true) => "ConnectionDefinition",
        (SysmlElementKind::Connection, false) => "ConnectionUsage",
        (SysmlElementKind::Interface, true) => "InterfaceDefinition",
        (SysmlElementKind::Interface, false) => "InterfaceUsage",
        (SysmlElementKind::Allocation, true) => "AllocationDefinition",
        (SysmlElementKind::Allocation, false) => "AllocationUsage",
        (SysmlElementKind::Flow, true) => "FlowConnectionDefinition",
        (SysmlElementKind::Flow, false) => "FlowConnectionUsage",
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::Calc, true) => "CalculationDefinition",
        (SysmlElementKind::Calc, false) => "CalculationUsage",
        (SysmlElementKind::Case, true) => "CaseDefinition",
        (SysmlElementKind::Case, false) => "CaseUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
        (SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
        (SysmlElementKind::Viewpoint, true) => "ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "ViewpointUsage",
        (SysmlElementKind::Rendering, true) => "RenderingDefinition",
        (SysmlElementKind::Rendering, false) => "RenderingUsage",
        (SysmlElementKind::Metadata, true) => "MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "MetadataUsage",
        _ => "Usage",
    }
}

fn collect_part_candidates(
    part: &PartUsage,
    out: &mut Vec<(ElementId, &'static str)>,
) {
    out.push((part.id.clone(), "PartUsage"));
    for nested in &part.nested_parts {
        collect_part_candidates(nested, out);
    }
}

fn annotations_matching_id<'a>(
    annotations: &'a [MetadataAnnotation],
    id: &ElementId,
) -> Vec<&'a MetadataAnnotation> {
    let raw = id.as_str();
    let base_raw = raw.split('#').next().unwrap_or(raw);
    let short = id.short_name();
    let base_short = short.split('#').next().unwrap_or(short);
    annotations
        .iter()
        .filter(|a| {
            let t = a.target.as_str();
            t == base_raw
                || t == base_short
                || base_raw.ends_with(&format!("::{t}"))
                || t.ends_with(&format!("::{base_short}"))
        })
        .collect()
}

fn materialize_filtered_package_members(graph: &mut DefinitionGraph) {
    let has_any_filter = graph.packages.values().any(|p| {
        !p.filter_exprs.is_empty() || p.import_entries.iter().any(|i| !i.filter_exprs.is_empty())
    });
    if !has_any_filter {
        return;
    }

    let mut candidates: Vec<(ElementId, &'static str)> = Vec::new();
    for pd in graph.part_defs.values() {
        candidates.push((pd.id.clone(), "PartDefinition"));
        for p in &pd.parts {
            collect_part_candidates(p, &mut candidates);
        }
    }
    for pd in graph.port_defs.values() {
        candidates.push((pd.id.clone(), "PortDefinition"));
    }
    for p in graph.top_level_parts.values() {
        collect_part_candidates(p, &mut candidates);
    }
    for a in graph.actions.values() {
        candidates.push((
            a.id.clone(),
            if a.is_def {
                "ActionDefinition"
            } else {
                "ActionUsage"
            },
        ));
    }
    for s in graph.states.values() {
        candidates.push((
            s.id.clone(),
            if s.is_def {
                "StateDefinition"
            } else {
                "StateUsage"
            },
        ));
    }
    for seq in graph.sequences.values() {
        candidates.push((
            seq.id.clone(),
            if seq.is_def {
                "OccurrenceDefinition"
            } else {
                "OccurrenceUsage"
            },
        ));
    }
    for r in graph.requirements.values() {
        candidates.push((
            r.id.clone(),
            if r.is_usage {
                "RequirementUsage"
            } else {
                "RequirementDefinition"
            },
        ));
    }
    for v in graph.views.values() {
        candidates.push((
            v.id.clone(),
            if v.is_usage {
                "ViewUsage"
            } else {
                "ViewDefinition"
            },
        ));
    }
    for ts in graph.trade_studies.values() {
        candidates.push((ts.id.clone(), "AnalysisCaseUsage"));
    }
    for g in graph.generic_elements.values() {
        if matches!(g.kind, SysmlElementKind::Filter) {
            continue;
        }
        candidates.push((g.id.clone(), sysml_element_metaclass(g)));
    }

    let pkg_ids: Vec<ElementId> = graph.packages.keys().cloned().collect();
    for pkg_id in pkg_ids {
        let Some(pkg) = graph.packages.get(&pkg_id) else {
            continue;
        };
        let has_pkg_filter = !pkg.filter_exprs.is_empty();
        let has_imp_filter = pkg.import_entries.iter().any(|i| !i.filter_exprs.is_empty());
        if !has_pkg_filter && !has_imp_filter {
            continue;
        }

        let pkg_prefix = format!("{}::", pkg_id.as_str());
        let mut matched: BTreeSet<ElementId> = BTreeSet::new();

        for (cand_id, metaclass) in &candidates {
            let anns = annotations_matching_id(&graph.metadata_annotations, cand_id);
            let pkg_ok = !has_pkg_filter
                || pkg
                    .filter_exprs
                    .iter()
                    .all(|expr| expr.evaluate_in_graph(graph, Some(metaclass), &anns));

            let is_owned = cand_id.as_str().starts_with(&pkg_prefix);
            let matches_import = pkg.import_entries.iter().any(|imp| {
                if !has_pkg_filter && imp.filter_exprs.is_empty() {
                    return false;
                }
                let mut pat = imp.target.clone();
                if imp.is_recursive {
                    pat.push_str("::**");
                } else if imp.is_namespace {
                    pat.push_str("::*");
                }
                let matcher = ViewFilter {
                    expose_patterns: vec![pat],
                    ..ViewFilter::default()
                };
                if !matcher.matches_element(cand_id) {
                    return false;
                }
                imp.filter_exprs
                    .iter()
                    .all(|expr| expr.evaluate_in_graph(graph, Some(metaclass), &anns))
            });

            if matches_import && pkg_ok {
                matched.insert(cand_id.clone());
            } else if is_owned && has_pkg_filter && pkg_ok {
                matched.insert(cand_id.clone());
            }
        }

        if let Some(pkg_mut) = graph.packages.get_mut(&pkg_id) {
            pkg_mut.filtered_members = matched.into_iter().collect();
        }
    }
}

fn format_payload_part(payload: &PayloadPart) -> Option<String> {
    for spec in &payload.specializations {
        if let FeatureSpecialization::TypedBy(refs) = spec {
            if let Some(id) = refs.first().and_then(|r| target_ref_to_element_id(&r.target)) {
                return Some(id.short_name().to_string());
            }
        }
    }
    payload
        .id
        .name
        .as_ref()
        .or(payload.id.short_name.as_ref())
        .map(|n| n.value.clone())
}

fn extract_sequence_body(
    file: &str,
    owner: &ElementId,
    body: &[Member],
) -> (Vec<SequenceLifeline>, Vec<SequenceMessage>, Vec<SequenceOrder>) {
    let mut lifelines = Vec::new();
    let mut messages = Vec::new();
    let mut orders = Vec::new();

    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        match u.kind {
            UsageKind::Part => {
                let Some(name) = usage_name(u) else {
                    continue;
                };
                let lifeline_id = owner.child(&name);
                let type_def = first_type_ref(u).map(|(id, _)| id);
                let mut events = Vec::new();
                let mut prev_ev: Option<String> = None;

                if let Some(part_body) = &u.body {
                    for ev_member in part_body {
                        let ev_span = Span::new(
                            file,
                            ev_member.span.start as usize,
                            ev_member.span.end as usize,
                        );
                        let MemberKind::Usage(ev) = &ev_member.kind else {
                            continue;
                        };
                        if ev.kind == UsageKind::Event {
                            if let Some(ev_name) = usage_name(ev) {
                                events.push(SequenceEvent {
                                    id: lifeline_id.child(&ev_name),
                                    name: ev_name.clone(),
                                    span: ev_span.clone(),
                                });
                                if ev_member.leading_then {
                                    if let Some(ref prev) = prev_ev {
                                        orders.push(SequenceOrder {
                                            before: format!("{name}.{prev}"),
                                            after: format!("{name}.{ev_name}"),
                                            span: ev_span,
                                        });
                                    }
                                }
                                prev_ev = Some(ev_name);
                            }
                        } else if let UsageDetail::Succession { source, target } = &ev.detail {
                            let src_opt = source
                                .as_ref()
                                .map(|s| target_ref_display(&s.target))
                                .or_else(|| prev_ev.clone());
                            if let Some(src_raw) = src_opt {
                                let dst_raw = target_ref_display(&target.target);
                                let before = if src_raw.contains('.') {
                                    src_raw
                                } else {
                                    format!("{name}.{src_raw}")
                                };
                                let after = if dst_raw.contains('.') {
                                    dst_raw.clone()
                                } else {
                                    format!("{name}.{dst_raw}")
                                };
                                orders.push(SequenceOrder {
                                    before,
                                    after,
                                    span: ev_span,
                                });
                                prev_ev = Some(dst_raw);
                            }
                        }
                    }
                }

                lifelines.push(SequenceLifeline {
                    id: lifeline_id,
                    name,
                    type_def,
                    events,
                    span: mspan,
                });
            }
            UsageKind::Message => {
                if let UsageDetail::Flow {
                    payload,
                    source,
                    target,
                } = &u.detail
                {
                    if let (Some(src), Some(dst)) = (
                        source.as_ref().map(|fe| target_ref_display(&fe.target)),
                        target.as_ref().map(|fe| target_ref_display(&fe.target)),
                    ) {
                        messages.push(SequenceMessage {
                            id: owner.child(&format!("msg_{}", messages.len())),
                            name: usage_name(u),
                            payload: payload.as_deref().and_then(format_payload_part),
                            source: src,
                            target: dst,
                            span: mspan,
                        });
                    }
                }
            }
            _ => {
                if let UsageDetail::Succession { source, target } = &u.detail {
                    if let Some(src) = source {
                        orders.push(SequenceOrder {
                            before: target_ref_display(&src.target),
                            after: target_ref_display(&target.target),
                            span: mspan,
                        });
                    }
                }
            }
        }
    }

    (lifelines, messages, orders)
}

fn format_action_usage_detail(usage: &Usage) -> Option<String> {
    match &usage.detail {
        UsageDetail::Accept { payload, trigger, via } => {
            let what = if let Some(trig) = trigger {
                let kw = match trig.kind {
                    TriggerKind::At => "at",
                    TriggerKind::After => "after",
                    TriggerKind::When => "when",
                };
                format!("{kw} {}", format_expr(&trig.expr))
            } else {
                format_trigger_detail(&usage.detail).unwrap_or_else(|| {
                    payload
                        .id
                        .name
                        .as_ref()
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| "signal".to_string())
                })
            };
            let via_str = via
                .as_deref()
                .map(|v| format!(" via {}", format_expr(v)))
                .unwrap_or_default();
            Some(format!("accept {what}{via_str}"))
        }
        UsageDetail::Send { payload, via, to } => {
            let p = payload
                .as_deref()
                .map(format_expr)
                .unwrap_or_else(|| "signal".to_string());
            let via_s = via
                .as_deref()
                .map(|v| format!(" via {}", format_expr(v)))
                .unwrap_or_default();
            let to_s = to
                .as_deref()
                .map(|t| format!(" to {}", format_expr(t)))
                .unwrap_or_default();
            Some(format!("send {p}{via_s}{to_s}"))
        }
        UsageDetail::Assign { target, value } => {
            Some(format!("assign {} := {}", format_expr(target), format_expr(value)))
        }
        UsageDetail::IfNode { cond, .. } => Some(format!("if {}", format_expr(cond))),
        UsageDetail::WhileLoop { cond, until, .. } => {
            let head = cond
                .as_deref()
                .map(|c| format!("while {}", format_expr(c)))
                .unwrap_or_else(|| "loop".to_string());
            let tail = until
                .as_deref()
                .map(|u| format!(" until {}", format_expr(u)))
                .unwrap_or_default();
            Some(format!("{head}{tail}"))
        }
        UsageDetail::ForLoop { var, seq, .. } => {
            let vname = var
                .id
                .name
                .as_ref()
                .or(var.id.short_name.as_ref())
                .map(|n| n.value.as_str())
                .unwrap_or("item");
            Some(format!("for {vname} in {}", format_expr(seq)))
        }
        _ if usage.kind == UsageKind::Perform => {
            let tgt = usage_name(usage)
                .or_else(|| first_type_ref(usage).map(|(t, _)| t.short_name().to_string()))
                .or_else(|| extract_usage_ref_target(usage).map(|t| t.short_name().to_string()))?;
            Some(format!("perform {tgt}"))
        }
        _ => None,
    }
}

fn extract_action_body(
    file: &str,
    owner_action: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> (Vec<ActionNode>, Vec<PortUsage>, Option<String>) {
    let Some(members) = body else {
        return (Vec::new(), Vec::new(), None);
    };
    let mut children = Vec::new();
    let mut params = Vec::new();
    let mut return_param: Option<String> = None;
    let mut prev_node: Option<String> = None;
    let mut has_start = false;
    let mut has_done = false;
    let mut synthetic_start_span = Span::new(file, 0, 0);
    let mut synthetic_done_span = Span::new(file, 0, 0);

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Return(r) => {
                if return_param.is_none() {
                    return_param = format_param_usage(r);
                }
                if let Some(mut param) = build_port_usage(owner_action, r, mspan, graph) {
                    param.direction = PortDirection::Out;
                    params.push(param);
                }
            }
            MemberKind::InitialNode(qn) => {
                let target_name = qn.to_display_string();
                if target_name == "start" {
                    has_start = true;
                    synthetic_start_span = mspan.clone();
                    prev_node = Some("start".to_string());
                } else {
                    has_start = true;
                    synthetic_start_span = mspan.clone();
                    graph.successions.push(SuccessionEdge {
                        id: owner_action.child(&format!("succ_start_{}", graph.successions.len())),
                        owner_scope: owner_action.clone(),
                        source: "start".to_string(),
                        target: target_name.clone(),
                        guard: None,
                        span: mspan,
                    });
                    prev_node = Some(target_name);
                }
            }
            MemberKind::Usage(u) => {
                let kind_opt = match u.kind {
                    UsageKind::Action => Some(ActionNodeKind::Action),
                    UsageKind::Perform => Some(ActionNodeKind::Perform),
                    UsageKind::Accept => Some(ActionNodeKind::Accept),
                    UsageKind::Send => Some(ActionNodeKind::Send),
                    UsageKind::Assign => Some(ActionNodeKind::Assign),
                    UsageKind::IfNode => Some(ActionNodeKind::If),
                    UsageKind::WhileLoop => Some(ActionNodeKind::WhileLoop),
                    UsageKind::ForLoop => Some(ActionNodeKind::ForLoop),
                    UsageKind::Fork => Some(ActionNodeKind::Fork),
                    UsageKind::Join => Some(ActionNodeKind::Join),
                    UsageKind::Decide => Some(ActionNodeKind::Decide),
                    UsageKind::Merge => Some(ActionNodeKind::Merge),
                    UsageKind::Terminate => Some(ActionNodeKind::Terminate),
                    _ => None,
                };
                if let Some(nk) = kind_opt {
                    let detail = format_action_usage_detail(u);
                    let name = usage_name(u)
                        .or_else(|| {
                            if nk == ActionNodeKind::Perform {
                                extract_usage_ref_target(u)
                                    .or_else(|| first_type_ref(u).map(|(id, _)| id))
                                    .map(|id| id.short_name().to_string())
                            } else {
                                None
                            }
                        })
                        .or_else(|| detail.clone())
                        .unwrap_or_else(|| format!("{nk:?}_{}", children.len()));
                    let child_id = owner_action.child(&name);
                    extract_prefix_metadata(&u.prefix.metadata, &child_id, &mspan, graph);
                    extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
                    let doc = extract_doc_from_members(u.body.as_deref());
                    let type_def = if matches!(nk, ActionNodeKind::Action | ActionNodeKind::Perform)
                    {
                        first_type_ref(u)
                            .map(|(id, _)| id)
                            .or_else(|| extract_usage_ref_target(u))
                    } else {
                        None
                    };
                    let (mut nested, mut child_params, child_ret) = match &u.detail {
                        UsageDetail::IfNode {
                            then_body,
                            else_body,
                            ..
                        } => {
                            let (mut then_nodes, then_params, then_ret) = extract_action_body(
                                file,
                                &child_id.child("then"),
                                then_body.body.as_deref(),
                                graph,
                            );
                            if let Some(eb) = else_body {
                                let (else_nodes, _, _) = extract_action_body(
                                    file,
                                    &child_id.child("else"),
                                    eb.body.as_deref(),
                                    graph,
                                );
                                then_nodes.extend(else_nodes);
                            }
                            (then_nodes, then_params, then_ret)
                        }
                        UsageDetail::WhileLoop { body, .. }
                        | UsageDetail::ForLoop { body, .. } => extract_action_body(
                            file,
                            &child_id,
                            body.body.as_deref(),
                            graph,
                        ),
                        _ => extract_action_body(file, &child_id, u.body.as_deref(), graph),
                    };
                    if let Some(ref b) = u.body {
                        let (extra, extra_p, _) =
                            extract_action_body(file, &child_id, Some(b), graph);
                        if nested.is_empty() {
                            nested = extra;
                        }
                        if child_params.is_empty() {
                            child_params = extra_p;
                        }
                    }
                    if m.leading_then {
                        if let Some(ref prev) = prev_node {
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: prev.clone(),
                                target: name.clone(),
                                guard: None,
                                span: mspan.clone(),
                            });
                        }
                    }
                    children.push(ActionNode {
                        id: child_id,
                        name: name.clone(),
                        kind: nk,
                        is_def: false,
                        type_def,
                        params: child_params,
                        detail,
                        return_param: child_ret,
                        doc,
                        children: nested,
                        span: mspan,
                    });
                    prev_node = Some(name);
                    continue;
                }

                if u.prefix.direction.is_some()
                    && !matches!(
                        &u.detail,
                        UsageDetail::Flow { .. }
                            | UsageDetail::Succession { .. }
                            | UsageDetail::Transition { .. }
                            | UsageDetail::Connector { .. }
                            | UsageDetail::Binding { .. }
                    )
                {
                    if let Some(param) = build_port_usage(owner_action, u, mspan.clone(), graph) {
                        extract_prefix_metadata(&u.prefix.metadata, &param.id, &mspan, graph);
                        params.push(param);
                        continue;
                    }
                }

                match &u.detail {
                    UsageDetail::Succession { source, target } => {
                        let src_name = source
                            .as_ref()
                            .map(|s| target_ref_display(&s.target))
                            .or_else(|| prev_node.clone());
                        let dst_name = target_ref_display(&target.target);
                        if let Some(src) = src_name {
                            if src == "start" {
                                has_start = true;
                                synthetic_start_span = mspan.clone();
                            }
                            if dst_name == "done" {
                                has_done = true;
                                synthetic_done_span = mspan.clone();
                            }
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: src,
                                target: dst_name.clone(),
                                guard: None,
                                span: mspan,
                            });
                            prev_node = Some(dst_name);
                        }
                    }
                    UsageDetail::Transition {
                        source,
                        guard,
                        target,
                        ..
                    } => {
                        let src_name = source
                            .as_ref()
                            .map(target_ref_display)
                            .or_else(|| prev_node.clone());
                        if let (Some(src), Some(tgt)) = (src_name, target) {
                            let dst_name = target_ref_display(&tgt.target);
                            if src == "start" {
                                has_start = true;
                                synthetic_start_span = mspan.clone();
                            }
                            if dst_name == "done" {
                                has_done = true;
                                synthetic_done_span = mspan.clone();
                            }
                            let guard_text = guard.as_deref().map(format_expr);
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: src,
                                target: dst_name.clone(),
                                guard: guard_text,
                                span: mspan,
                            });
                            prev_node = Some(dst_name);
                        }
                    }
                    UsageDetail::Flow { .. }
                    | UsageDetail::Connector { .. }
                    | UsageDetail::Binding { .. } => {
                        graph
                            .connections
                            .extend(build_connection_edges(owner_action, u, mspan));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if has_start && !children.iter().any(|c| c.kind == ActionNodeKind::Start) {
        children.insert(
            0,
            ActionNode {
                id: owner_action.child("start"),
                name: "start".to_string(),
                kind: ActionNodeKind::Start,
                is_def: false,
                type_def: None,
                params: Vec::new(),
                detail: None,
                return_param: None,
                doc: None,
                children: Vec::new(),
                span: synthetic_start_span,
            },
        );
    }
    if has_done && !children.iter().any(|c| c.kind == ActionNodeKind::Done) {
        children.push(ActionNode {
            id: owner_action.child("done"),
            name: "done".to_string(),
            kind: ActionNodeKind::Done,
            is_def: false,
            type_def: None,
            params: Vec::new(),
            detail: None,
            return_param: None,
            doc: None,
            children: Vec::new(),
            span: synthetic_done_span,
        });
    }

    (children, params, return_param)
}

fn format_expr(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Literal(lit) => match lit {
            Literal::Bool(b) => b.to_string(),
            Literal::String(s) => format!("\"{s}\""),
            Literal::Integer(n) | Literal::Real(n) => n.clone(),
            Literal::Infinity => "*".to_string(),
        },
        ExprKind::Null => "null".to_string(),
        ExprKind::Ref(qn) => qn.to_display_string(),
        ExprKind::Unary { op, operand } => {
            let prefix = match op {
                UnaryOp::Plus => "+",
                UnaryOp::Minus => "-",
                UnaryOp::Tilde => "~",
                UnaryOp::Not => "not ",
            };
            format!("{prefix}{}", format_expr(operand))
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let sym = match op {
                BinaryOp::NullCoalescing => "??",
                BinaryOp::Implies => "implies",
                BinaryOp::OrBar => "|",
                BinaryOp::CondOr => "or",
                BinaryOp::Xor => "xor",
                BinaryOp::AndAmp => "&",
                BinaryOp::CondAnd => "and",
                BinaryOp::Eq => "==",
                BinaryOp::NotEq => "!=",
                BinaryOp::Same => "===",
                BinaryOp::NotSame => "!==",
                BinaryOp::Lt => "<",
                BinaryOp::Gt => ">",
                BinaryOp::LtEq => "<=",
                BinaryOp::GtEq => ">=",
                BinaryOp::Range => "..",
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::Pow => "**",
                BinaryOp::Caret => "^",
            };
            format!("{} {sym} {}", format_expr(lhs), format_expr(rhs))
        }
        ExprKind::ChainStep { target, member } => {
            format!("{}.{}", format_expr(target), target_ref_display(member))
        }
        ExprKind::Bracket { target, arg } => {
            format!("{} [{}]", format_expr(target), format_expr(arg))
        }
        ExprKind::Conditional {
            cond,
            then_branch,
            else_branch,
        } => format!(
            "if {} ? {} else {}",
            format_expr(cond),
            format_expr(then_branch),
            format_expr(else_branch)
        ),
        ExprKind::Classification { op, operand, ty } => {
            let kw = match op {
                ClassificationOp::AtType => "@",
                ClassificationOp::MetaAtType => "@@",
                ClassificationOp::IsType => "istype ",
                ClassificationOp::HasType => "hastype ",
                ClassificationOp::As => "as ",
                ClassificationOp::Meta => "meta ",
            };
            match operand {
                Some(lhs) => format!("{} {kw}{}", format_expr(lhs), target_ref_display(ty)),
                None => format!("{kw}{}", target_ref_display(ty)),
            }
        }
        _ => "<expr>".to_string(),
    }
}

fn build_part_usage(
    file: &str,
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) -> Option<PartUsage> {
    let origin = detect_feature_origin(usage);
    let name = usage_name(usage).or_else(|| match &origin {
        FeatureOrigin::Redefined(target) => Some(target.short_name().to_string()),
        FeatureOrigin::Subsetted(target) => Some(target.short_name().to_string()),
        _ => None,
    })?;

    let id = parent_id.child(&name);
    let type_def = first_type_ref(usage).map(|(t, _)| t);
    let multiplicity = usage
        .declaration
        .multiplicity
        .as_deref()
        .and_then(extract_multiplicity_count);

    let mut nested_parts = Vec::new();
    let mut ports = Vec::new();
    let mut attributes = Vec::new();
    let mut owned_features = Vec::new();
    if let Some(body) = &usage.body {
        for member in body {
            let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
            if let MemberKind::Usage(child) = &member.kind {
                if child.kind == UsageKind::Part {
                    if let Some(np) = build_part_usage(file, &id, child, mspan.clone(), graph) {
                        extract_prefix_metadata(&child.prefix.metadata, &np.id, &mspan, graph);
                        nested_parts.push(np);
                    }
                } else if child.kind == UsageKind::Port {
                    let pd = first_type_ref(child);
                    let pname = usage_name(child).unwrap_or_else(|| "port".into());
                    let port_id = id.child(&pname);
                    extract_prefix_metadata(&child.prefix.metadata, &port_id, &mspan, graph);
                    ports.push(PortUsage {
                        id: port_id,
                        name: pname,
                        port_def: pd.as_ref().map(|(t, _)| t.clone()),
                        is_conjugated: pd.as_ref().is_some_and(|(_, conj)| *conj),
                        direction: child
                            .prefix
                            .direction
                            .map(map_direction)
                            .unwrap_or(PortDirection::InOut),
                        origin: detect_feature_origin(child),
                        span: mspan,
                    });
                } else if child.kind == UsageKind::Attribute {
                    if let Some(attr) = build_attribute_usage(&id, child, mspan.clone()) {
                        extract_prefix_metadata(&child.prefix.metadata, &attr.id, &mspan, graph);
                        attributes.push(attr);
                    }
                } else if child.kind == UsageKind::Metadata {
                    extract_metadata_usage(&id, child, mspan.clone(), graph);
                    insert_metadata_element_if_anchored(&id, child, mspan, graph);
                } else if matches!(
                    child.kind,
                    UsageKind::Item | UsageKind::Occurrence | UsageKind::Default
                ) {
                    extract_geometry_from_usage(file, &id, child, mspan, graph);
                    if let Some(lbl) = format_owned_part_feature(child) {
                        owned_features.push(lbl);
                    }
                } else if matches!(
                    child.kind,
                    UsageKind::Ref
                        | UsageKind::Event
                        | UsageKind::AssertConstraint
                        | UsageKind::Exhibit
                        | UsageKind::Perform
                        | UsageKind::Extended
                ) {
                    if let Some(lbl) = format_owned_part_feature(child) {
                        owned_features.push(lbl);
                    }
                }
            }
        }
    }

    Some(PartUsage {
        id,
        name,
        type_def,
        multiplicity,
        origin,
        ports,
        nested_parts,
        attributes,
        owned_features,
        span,
    })
}

fn build_attribute_usage(
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
) -> Option<AttributeUsage> {
    let origin = detect_feature_origin(usage);
    let name = usage_name(usage).or_else(|| match &origin {
        FeatureOrigin::Redefined(target) => Some(target.short_name().to_string()),
        FeatureOrigin::Subsetted(target) => Some(target.short_name().to_string()),
        _ => None,
    })?;
    let type_name = first_type_ref(usage)
        .map(|(id, _)| id.0)
        .or_else(|| {
            usage.declaration.specializations.iter().find_map(|s| match s {
                FeatureSpecialization::Subsets(targets) => targets
                    .first()
                    .and_then(target_ref_to_element_id)
                    .map(|id| format!(":> {}", id.0)),
                _ => None,
            })
        });
    let value_expr = usage.value.as_ref().map(|v| format_expr(&v.expr));
    Some(AttributeUsage {
        id: parent_id.child(&name),
        name,
        type_name,
        value_expr,
        origin,
        span,
    })
}

fn build_port_usage(
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &DefinitionGraph,
) -> Option<PortUsage> {
    let name = usage_name(usage)?;
    let type_info = first_type_ref(usage);
    let is_conjugated = type_info.as_ref().is_some_and(|(_, c)| *c);
    let port_def = type_info.map(|(id, _)| id);

    let direction = if let Some(explicit_dir) = usage.prefix.direction {
        map_direction(explicit_dir).effective_direction(is_conjugated)
    } else if let Some(ref pd_id) = port_def {
        if let Some(pd) = graph.resolve_port_def(pd_id) {
            pd.direction.effective_direction(is_conjugated)
        } else {
            PortDirection::InOut
        }
    } else {
        PortDirection::InOut
    };

    Some(PortUsage {
        id: parent_id.child(&name),
        name,
        port_def,
        is_conjugated,
        direction,
        origin: detect_feature_origin(usage),
        span,
    })
}

fn meta_short(raw: &str) -> &str {
    raw.rsplit("::").next().unwrap_or(raw)
}

fn has_prefix_keyword(usage: &Usage, kw: &str) -> bool {
    usage
        .prefix
        .metadata
        .iter()
        .any(|m| meta_short(&m.to_display_string()).eq_ignore_ascii_case(kw))
}

fn connection_kind_for_usage(usage: &Usage, interface_def: Option<&ElementId>) -> RelationshipKind {
    if has_prefix_keyword(usage, "derivation")
        || interface_def
            .is_some_and(|id| meta_short(id.as_str()).to_ascii_lowercase().contains("derivation"))
    {
        return RelationshipKind::Derivation;
    }
    if has_prefix_keyword(usage, "causation")
        || has_prefix_keyword(usage, "multicausation")
        || interface_def.is_some_and(|id| {
            let l = meta_short(id.as_str()).to_ascii_lowercase();
            l.contains("causation") || l.contains("cause")
        })
    {
        return RelationshipKind::Causation;
    }
    match usage.kind {
        UsageKind::Interface => RelationshipKind::Interface,
        UsageKind::Allocation => RelationshipKind::Allocate,
        _ => RelationshipKind::Connection,
    }
}

fn extract_prefix_metadata(
    metadata: &[sysmlv2_syntax::ast::QualifiedName],
    target: &ElementId,
    span: &Span,
    graph: &mut DefinitionGraph,
) {
    for qn in metadata {
        let mc = qn.to_display_string();
        if mc.is_empty() {
            continue;
        }
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: mc,
            target: target.clone(),
            is_prefix: true,
            properties: BTreeMap::new(),
            span: span.clone(),
        });
    }
}

fn collect_metadata_properties(
    members: &[Member],
    prefix: &str,
    out: &mut BTreeMap<String, String>,
) {
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            let key_base = usage_name(u).or_else(|| {
                u.declaration.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|id| id.short_name().to_string()),
                    _ => None,
                })
            });
            let Some(k) = key_base else {
                continue;
            };
            let full_key = if prefix.is_empty() {
                k
            } else {
                format!("{prefix}.{k}")
            };
            if let Some(val) = &u.value {
                out.insert(full_key.clone(), format_expr(&val.expr));
            }
            if let Some(sub_body) = &u.body {
                collect_metadata_properties(sub_body, &full_key, out);
            }
        }
    }
}

fn insert_metadata_element_if_anchored(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let annotated_elements: Vec<ElementId> = match &usage.detail {
        UsageDetail::Metadata { about } => about
            .iter()
            .map(|qn| ElementId::new(qn.to_display_string()))
            .collect(),
        _ => Vec::new(),
    };
    let explicit_name = usage_name(usage);
    if explicit_name.is_none() && annotated_elements.is_empty() {
        return;
    }
    let type_ref = first_type_ref(usage).map(|(t, _)| t);
    let is_anonymous = explicit_name.is_none();
    let short_meta = type_ref
        .as_ref()
        .map(|t| t.short_name())
        .unwrap_or("Metadata");
    let name = explicit_name.unwrap_or_else(|| format!("{short_meta}_{}", span.start));
    let elem_id = if owner.as_str().is_empty() {
        ElementId::new(&name)
    } else {
        owner.child(&name)
    };
    let mut props = BTreeMap::new();
    if let Some(body) = &usage.body {
        collect_metadata_properties(body, "", &mut props);
    }
    let members: Vec<String> = props
        .into_iter()
        .map(|(k, v)| format!("{k} = {v}"))
        .collect();
    let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
    let custom_keyword = custom_keywords.first().cloned();
    graph.generic_elements.insert(
        elem_id.clone(),
        SysmlElement {
            id: elem_id,
            name,
            kind: SysmlElementKind::Metadata,
            is_def: false,
            short_id: usage
                .declaration
                .id
                .short_name
                .as_ref()
                .map(|n| n.value.clone()),
            type_ref,
            specializes: vec![],
            doc: extract_doc_from_members(usage.body.as_deref()),
            is_anonymous,
            annotated_elements,
            locale: None,
            language: None,
            custom_keyword,
            custom_keywords,
            members,
            result_expr: None,
            span,
        },
    );
}

fn extract_nested_metadata_from_body(
    owner: &ElementId,
    body: Option<&[Member]>,
    file: &str,
    graph: &mut DefinitionGraph,
) {
    let Some(members) = body else {
        return;
    };
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            if u.kind == UsageKind::Metadata {
                let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
                extract_metadata_usage(owner, u, mspan.clone(), graph);
                insert_metadata_element_if_anchored(owner, u, mspan, graph);
            }
        }
    }
}

fn extract_metadata_usage(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let metaclass = first_type_ref(usage)
        .map(|(id, _)| id.0)
        .or_else(|| usage_name(usage))
        .unwrap_or_else(|| "Metadata".to_string());

    let mut properties = BTreeMap::new();
    if let Some(body) = &usage.body {
        collect_metadata_properties(body, "", &mut properties);
    }

    let targets: Vec<ElementId> = match &usage.detail {
        UsageDetail::Metadata { about } if !about.is_empty() => about
            .iter()
            .map(|qn| {
                let raw = qn.to_display_string();
                if owner.as_str().is_empty() || raw.starts_with(owner.as_str()) {
                    ElementId::new(raw)
                } else {
                    owner.child(&raw)
                }
            })
            .collect(),
        _ => vec![owner.clone()],
    };

    for target in targets {
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: metaclass.clone(),
            target,
            is_prefix: false,
            properties: properties.clone(),
            span: span.clone(),
        });
    }
}

fn infer_shape_kind(usage: &Usage) -> Option<ShapeKind> {
    let mut candidates = Vec::new();
    if let Some((ty, _)) = first_type_ref(usage) {
        candidates.push(ty.short_name().to_string());
    }
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                for item in t {
                    if let Some(id) = target_ref_to_element_id(item) {
                        candidates.push(id.short_name().to_string());
                    }
                }
            }
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    candidates.push(id.short_name().to_string());
                }
            }
            _ => {}
        }
    }
    for cand in candidates {
        let lower = cand.to_ascii_lowercase();
        if lower == "box" || lower == "cuboid" || lower == "rectangularcuboid" {
            return Some(ShapeKind::Box);
        } else if lower == "cylinder" || lower == "rightcircularcylinder" {
            return Some(ShapeKind::Cylinder);
        } else if lower == "cone" || lower == "rightcircularcone" {
            return Some(ShapeKind::Cone);
        } else if lower == "sphere" {
            return Some(ShapeKind::Sphere);
        } else if lower == "spatialitem"
            || lower == "shape"
            || lower == "envelopingshapes"
            || lower == "shapeitem"
        {
            return Some(ShapeKind::SpatialItem);
        }
    }
    None
}

fn extract_geometry_from_usage(
    _file: &str,
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(shape_kind) = infer_shape_kind(usage) else {
        return;
    };
    let name = usage_name(usage).unwrap_or_else(|| match shape_kind {
        ShapeKind::Box => "box".to_string(),
        ShapeKind::Cylinder => "cylinder".to_string(),
        ShapeKind::Cone => "cone".to_string(),
        ShapeKind::Sphere => "sphere".to_string(),
        ShapeKind::SpatialItem => "spatialItem".to_string(),
    });
    let id = if owner.as_str().is_empty() {
        ElementId::new(&name)
    } else {
        owner.child(&name)
    };

    let mut length_um = None;
    let mut width_um = None;
    let mut height_um = None;
    let mut radius_um = None;
    let mut position_um = [0i64; 3];
    let mut raw_dimensions = BTreeMap::new();

    if let Some(body) = &usage.body {
        for m in body {
            let MemberKind::Usage(dim_u) = &m.kind else {
                continue;
            };
            let dim_key = dim_u
                .declaration
                .specializations
                .iter()
                .find_map(|s| match s {
                    FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|i| i.short_name().to_string()),
                    _ => None,
                })
                .or_else(|| usage_name(dim_u));
            let Some(key) = dim_key else {
                continue;
            };
            let Some(val) = &dim_u.value else {
                continue;
            };
            let expr_str = format_expr(&val.expr);
            raw_dimensions.insert(key.clone(), expr_str.clone());
            if let Some(um) = crate::units::parse_length_to_micrometers(&expr_str) {
                match key.to_ascii_lowercase().as_str() {
                    "length" | "depth" | "dx" => length_um = Some(um),
                    "width" | "breadth" | "dy" => width_um = Some(um),
                    "height" | "dz" => height_um = Some(um),
                    "radius" | "r" => radius_um = Some(um),
                    "diameter" | "d" => radius_um = Some(um / 2),
                    "x" | "posx" => position_um[0] = um,
                    "y" | "posy" => position_um[1] = um,
                    "z" | "posz" => position_um[2] = um,
                    _ => {}
                }
            }
        }
    }

    graph.geometry_items.insert(
        id.clone(),
        GeometryItem {
            id,
            owner_id: owner.clone(),
            name,
            shape_kind,
            length_um,
            width_um,
            height_um,
            radius_um,
            position_um,
            raw_dimensions,
            span,
        },
    );
}

fn collect_part_attrs_flat(body: &[Member], prefix: &str, out: &mut BTreeMap<String, String>) {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if u.kind == UsageKind::Part {
            let sub_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
                FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                    Some(t.short_name().to_string())
                }
                _ => None,
            });
            if let (Some(sn), Some(sub_body)) = (sub_name, &u.body) {
                let next_prefix = if prefix.is_empty() {
                    sn
                } else {
                    format!("{prefix}.{sn}")
                };
                collect_part_attrs_flat(sub_body, &next_prefix, out);
            }
        } else if matches!(u.kind, UsageKind::Attribute | UsageKind::Default) {
            let attr_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
                FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                    Some(t.short_name().to_string())
                }
                _ => None,
            });
            if let Some(an) = attr_name {
                let key = if prefix.is_empty() {
                    an
                } else {
                    format!("{prefix}.{an}")
                };
                if let Some(val) = &u.value {
                    out.insert(key, format_expr(&val.expr));
                }
            }
        }
    }
}

fn extract_trade_study(
    file: &str,
    id: &ElementId,
    name: &str,
    type_ref: Option<&ElementId>,
    body: Option<&[Member]>,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let is_trade_study = type_ref.is_some_and(|t| {
        t.short_name().eq_ignore_ascii_case("TradeStudy")
            || t.short_name().to_ascii_lowercase().contains("tradestudy")
    });
    if !is_trade_study {
        return;
    }
    let Some(members) = body else {
        return;
    };

    let mut objective: Option<String> = None;
    let mut subject: Option<String> = None;
    let mut alternatives: Vec<TradeStudyAlternative> = Vec::new();
    let mut selected_alternative: Option<String> = None;

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if subject.is_none() {
                    subject = usage_name(u).or_else(|| {
                        first_type_ref(u).map(|(t, _)| t.short_name().to_string())
                    });
                }
            }
            MemberKind::Objective(o) => {
                objective = first_type_ref(o)
                    .map(|(t, _)| t.short_name().to_string())
                    .or_else(|| usage_name(o))
                    .or_else(|| extract_doc_from_members(o.body.as_deref()));
            }
            MemberKind::Return(r) => {
                selected_alternative = usage_name(r).or_else(|| {
                    first_type_ref(r).map(|(t, _)| t.short_name().to_string())
                });
            }
            MemberKind::Usage(u) if u.kind == UsageKind::Part => {
                if let Some(alt_name) = usage_name(u) {
                    let alt_id = id.child(&alt_name);
                    let mut attributes = BTreeMap::new();
                    if let Some(alt_body) = &u.body {
                        collect_part_attrs_flat(alt_body, "", &mut attributes);
                    }
                    alternatives.push(TradeStudyAlternative {
                        id: alt_id,
                        name: alt_name,
                        attributes,
                        span: mspan,
                    });
                }
            }
            _ => {}
        }
    }

    graph.trade_studies.insert(
        id.clone(),
        TradeStudyNode {
            id: id.clone(),
            name: name.to_string(),
            objective,
            subject,
            alternatives,
            selected_alternative,
            span,
        },
    );
}

fn end_target_display(u: &Usage) -> Option<String> {
    for spec in &u.declaration.specializations {
        match spec {
            FeatureSpecialization::References(t) => {
                return Some(target_ref_display(t));
            }
            FeatureSpecialization::Subsets(targets)
            | FeatureSpecialization::Redefines(targets) => {
                if let Some(first) = targets.first() {
                    return Some(target_ref_display(first));
                }
            }
            FeatureSpecialization::TypedBy(refs) => {
                if let Some(first) = refs.first() {
                    return Some(target_ref_display(&first.target));
                }
            }
            _ => {}
        }
    }
    usage_name(u)
}

fn build_connection_edges(
    owner_scope: &ElementId,
    usage: &Usage,
    span: Span,
) -> Vec<ConnectionEdge> {
    let name = usage_name(usage);
    let id = owner_scope.child(name.as_deref().unwrap_or("conn"));
    let interface_def = first_type_ref(usage).map(|(id, _)| id);

    match &usage.detail {
        UsageDetail::Connector { ends } if ends.len() >= 2 => {
            let kind = connection_kind_for_usage(usage, interface_def.as_ref());
            let src = target_ref_display(&ends[0].target);
            ends[1..]
                .iter()
                .enumerate()
                .map(|(i, end)| ConnectionEdge {
                    id: if i == 0 {
                        id.clone()
                    } else {
                        ElementId::new(format!("{}_end{}", id, i + 1))
                    },
                    name: name.clone(),
                    kind,
                    interface_def: interface_def.clone(),
                    owner_scope: owner_scope.clone(),
                    source_path: src.clone(),
                    target_path: target_ref_display(&end.target),
                    span: span.clone(),
                })
                .collect()
        }
        UsageDetail::Binding { ends } if ends.len() >= 2 => vec![ConnectionEdge {
            id,
            name,
            kind: RelationshipKind::Binding,
            interface_def,
            owner_scope: owner_scope.clone(),
            source_path: target_ref_display(&ends[0].target),
            target_path: target_ref_display(&ends[1].target),
            span,
        }],
        UsageDetail::Flow {
            source: Some(src),
            target: Some(dst),
            payload,
        } => {
            let payload_lbl = payload.as_ref().and_then(|p| {
                p.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::TypedBy(refs) => refs
                        .first()
                        .and_then(|r| target_ref_to_element_id(&r.target))
                        .map(|t| t.short_name().to_string()),
                    _ => None,
                })
            });
            let kind = if usage.kind == UsageKind::SuccessionFlow {
                RelationshipKind::SuccessionFlow
            } else {
                RelationshipKind::Flow
            };
            vec![ConnectionEdge {
                id,
                name: name.or(payload_lbl),
                kind,
                interface_def,
                owner_scope: owner_scope.clone(),
                source_path: target_ref_display(&src.target),
                target_path: target_ref_display(&dst.target),
                span,
            }]
        }
        _ => {
            // Handle body-end syntax: `#derivation connection { end #original ::> a; end #derive ::> b; }`
            // or `#causation connection { end #cause ::> a; end #effect ::> b; }`.
            let Some(body) = &usage.body else {
                return Vec::new();
            };
            let mut sources = Vec::new();
            let mut targets = Vec::new();
            let mut generic_ends = Vec::new();
            for m in body {
                let MemberKind::Usage(end_u) = &m.kind else {
                    continue;
                };
                if !end_u.prefix.is_end {
                    continue;
                }
                let Some(path) = end_target_display(end_u) else {
                    continue;
                };
                if has_prefix_keyword(end_u, "original") || has_prefix_keyword(end_u, "cause") {
                    sources.push(path);
                } else if has_prefix_keyword(end_u, "derive")
                    || has_prefix_keyword(end_u, "derived")
                    || has_prefix_keyword(end_u, "effect")
                {
                    targets.push(path);
                } else {
                    generic_ends.push(path);
                }
            }
            if sources.is_empty() && targets.is_empty() && generic_ends.len() >= 2 {
                sources.push(generic_ends.remove(0));
                targets.extend(generic_ends);
            } else if sources.is_empty() && !generic_ends.is_empty() {
                sources.push(generic_ends.remove(0));
            } else if targets.is_empty() && !generic_ends.is_empty() {
                targets.extend(generic_ends);
            }

            let kind = connection_kind_for_usage(usage, interface_def.as_ref());
            let mut edges = Vec::new();
            for (si, src) in sources.iter().enumerate() {
                for (ti, dst) in targets.iter().enumerate() {
                    let edge_id = if si == 0 && ti == 0 {
                        id.clone()
                    } else {
                        ElementId::new(format!("{}_{}_{}", id.as_str(), si, ti))
                    };
                    edges.push(ConnectionEdge {
                        id: edge_id,
                        name: name.clone(),
                        kind,
                        interface_def: interface_def.clone(),
                        owner_scope: owner_scope.clone(),
                        source_path: src.clone(),
                        target_path: dst.clone(),
                        span: span.clone(),
                    });
                }
            }
            edges
        }
    }
}

fn detect_feature_origin(usage: &Usage) -> FeatureOrigin {
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Redefines(targets) => {
                if let Some(id) = targets.first().and_then(target_ref_to_element_id) {
                    return FeatureOrigin::Redefined(id);
                }
            }
            FeatureSpecialization::Subsets(targets) => {
                if let Some(id) = targets.first().and_then(target_ref_to_element_id) {
                    return FeatureOrigin::Subsetted(id);
                }
            }
            _ => {}
        }
    }
    FeatureOrigin::Owned
}

fn first_type_ref(usage: &Usage) -> Option<(ElementId, bool)> {
    for spec in &usage.declaration.specializations {
        if let FeatureSpecialization::TypedBy(refs) = spec {
            if let Some(tr) = refs.first() {
                if let Some(id) = target_ref_to_element_id(&tr.target) {
                    return Some((id, tr.is_conjugated));
                }
            }
        }
    }
    None
}

fn usage_name(usage: &Usage) -> Option<String> {
    usage
        .declaration
        .id
        .name
        .as_ref()
        .or(usage.declaration.id.short_name.as_ref())
        .map(|n| n.value.clone())
}

fn target_ref_to_element_id(target: &TargetRef) -> Option<ElementId> {
    if target.is_unspelled() {
        return None;
    }
    Some(ElementId::new(target_ref_display(target)))
}

fn target_ref_display(target: &TargetRef) -> String {
    match target {
        TargetRef::Name(qn) => qn.to_display_string(),
        TargetRef::Chain(links) => links
            .iter()
            .map(|qn| qn.to_display_string())
            .collect::<Vec<_>>()
            .join("."),
    }
}

fn extract_multiplicity_count(mult: &Multiplicity) -> Option<u32> {
    if let ExprKind::Literal(Literal::Integer(raw)) = &mult.upper.kind {
        return raw.parse::<u32>().ok();
    }
    None
}

fn map_direction(dir: FeatureDirection) -> PortDirection {
    match dir {
        FeatureDirection::In => PortDirection::In,
        FeatureDirection::Out => PortDirection::Out,
        FeatureDirection::InOut => PortDirection::InOut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::InstanceNode;

    #[test]
    fn parses_rover_system_example_cleanly() {
        let mut files = BTreeMap::new();
        files.insert(
            "power.sysml".into(),
            include_str!("../../../examples/rover-system/power.sysml").into(),
        );
        files.insert(
            "chassis.sysml".into(),
            include_str!("../../../examples/rover-system/chassis.sysml").into(),
        );
        files.insert(
            "vehicle.sysml".into(),
            include_str!("../../../examples/rover-system/vehicle.sysml").into(),
        );
        files.insert(
            "views.sysml".into(),
            include_str!("../../../examples/rover-system/views.sysml").into(),
        );

        let parsed = SysmlEngine::parse_workspace(&files);
        let errors: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .collect();
        assert!(
            errors.is_empty(),
            "unexpected error diagnostics: {:?}",
            errors
        );
        assert!(parsed.graph.part_defs.contains_key(&ElementId::new("Power::Powertrain")));
        assert!(parsed.graph.part_defs.contains_key(&ElementId::new("RoverSystem::HeavyDutyRover")));
        assert!(parsed.graph.views.contains_key(&ElementId::new("RoverViews::StructuralBreakdown")));
        assert_eq!(parsed.graph.trace_links.len(), 2);
        assert!(
            parsed
                .graph
                .verdicts
                .iter()
                .any(|v| v.status == VerificationStatus::Satisfied),
            "expected at least one Satisfied requirement verdict, got: {:?}",
            parsed.graph.verdicts
        );

        let rover_tree = InstanceNode::expand_from_graph(
            &parsed.graph,
            &ElementId::new("RoverSystem::Rover"),
            4,
        )
        .expect("rover instance tree");
        assert_eq!(rover_tree.children.len(), 2);
    }

    #[test]
    fn evaluates_violated_requirement_and_reports_semantic_diagnostics() {
        let mut files = BTreeMap::new();
        files.insert(
            "power.sysml".into(),
            include_str!("../../../examples/rover-system/power.sysml")
                .replace("12.0", "8.0"),
        );
        files.insert(
            "chassis.sysml".into(),
            include_str!("../../../examples/rover-system/chassis.sysml").into(),
        );
        files.insert(
            "vehicle.sysml".into(),
            include_str!("../../../examples/rover-system/vehicle.sysml").into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        assert!(
            parsed
                .graph
                .verdicts
                .iter()
                .any(|v| v.status == VerificationStatus::Violated),
            "expected Violated verdict when maxPowerKW=8.0 < 10.0, got: {:?}",
            parsed.graph.verdicts
        );

        let mut broken = BTreeMap::new();
        broken.insert(
            "bad.sysml".into(),
            "package Bad { part x : NonExistentPartDef; }\n".into(),
        );
        let bad_parsed = SysmlEngine::parse_workspace(&broken);
        assert!(
            !bad_parsed.graph.diagnostics.is_empty(),
            "expected semantic diagnostic for unresolved type"
        );
    }

    #[test]
    fn parses_doorbell_system_example_cleanly() {
        let mut files = BTreeMap::new();
        files.insert(
            "structure.sysml".into(),
            include_str!("../../../examples/doorbell-system/structure.sysml").into(),
        );
        files.insert(
            "behavior.sysml".into(),
            include_str!("../../../examples/doorbell-system/behavior.sysml").into(),
        );
        files.insert(
            "requirements.sysml".into(),
            include_str!("../../../examples/doorbell-system/requirements.sysml").into(),
        );

        let parsed = SysmlEngine::parse_workspace(&files);
        let errors: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .collect();
        assert!(
            errors.is_empty(),
            "unexpected error diagnostics in doorbell-system: {:?}",
            errors
        );

        let story = parsed
            .graph
            .resolve_action(&ElementId::new("System Behavior::Visitor Arrival Story"))
            .expect("Visitor Arrival Story action");
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Start));
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Fork));
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Join));
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Decide));
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Merge));
        assert!(story.children.iter().any(|c| c.kind == ActionNodeKind::Done));

        assert!(
            parsed
                .graph
                .successions
                .iter()
                .any(|s| s.guard.as_deref() == Some("timeElapsed == false")),
            "expected guarded succession, got: {:?}",
            parsed.graph.successions
        );

        let ch02 = parsed
            .graph
            .requirements
            .get(&ElementId::new("Requirements::Chime Cycle"))
            .expect("CH-02 requirement");
        assert_eq!(ch02.short_id.as_deref(), Some("CH-02"));
        assert!(ch02.doc.as_deref().unwrap_or_default().contains("three chime tones"));

        let arrival_view = parsed
            .graph
            .views
            .get(&ElementId::new("System Behavior::Visitor Arrival"))
            .expect("Visitor Arrival view");
        assert_eq!(arrival_view.kind, ViewKind::ActionFlow);
        assert_eq!(parsed.graph.trace_links.len(), 2);
    }

    #[test]
    fn parses_full_clause7_constructs_cleanly() {
        let mut files = BTreeMap::new();
        files.insert(
            "clause7.sysml".into(),
            r#"
package Clause7Demo {
    import ScalarValues::*;
    import StandardViewDefinitions::*;

    item def SignalPacket;
    attribute def MassKG;
    enum def ModeEnum { enum idle; enum active; }

    abstract part def BaseController {
        attribute mass : MassKG;
    }

    part controller : BaseController {
        part subA {
            out item sigOut : SignalPacket;
        }
        part subB {
            in item sigIn : SignalPacket;
        }
        flow of SignalPacket from subA.sigOut to subB.sigIn;
        bind subA = subB;
    }

    state def ControllerStates {
        first Off;
        state Off;
        state Active;
        transition first Off accept startCmd if true then Active;
    }

    requirement <'R-1'> SafetyReq {
        doc /* Must stay safe. */
    }
    constraint def SafeMargin {
        doc /* margin > 0 */
    }
    use case def OperateSystem;
    analysis def PowerAnalysis;
    verification def SafetyCheck {
        objective {
            verify SafetyReq;
        }
    }

    dependency from controller to BaseController;
    allocate controller.subA to controller.subB;
    comment note1 /* Clause 7 note */
    view stateView : StateTransitionView {
        expose Clause7Demo::**;
    }
}
"#
            .into(),
        );

        let parsed = SysmlEngine::parse_workspace(&files);
        let errors: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .collect();
        assert!(errors.is_empty(), "unexpected errors: {:?}", errors);
        assert!(parsed.graph.resolve_state(&ElementId::new("ControllerStates")).is_some());
        assert_eq!(parsed.graph.transitions.len(), 2);
        assert!(parsed
            .graph
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Flow));
        assert!(parsed
            .graph
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Allocate));
        assert!(parsed
            .graph
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Dependency));
        assert!(parsed
            .graph
            .trace_links
            .iter()
            .any(|l| l.kind == RelationshipKind::Verify));
        assert!(parsed
            .graph
            .element_modifiers
            .get(&ElementId::new("Clause7Demo::BaseController"))
            .is_some_and(|m| m.is_abstract));
        assert_eq!(
            parsed
                .graph
                .views
                .get(&ElementId::new("Clause7Demo::stateView"))
                .map(|v| v.kind),
            Some(ViewKind::StateTransition)
        );
    }

    #[test]
    fn parses_ptc_25_04_31_simple_vehicle_model_against_stdlib() {
        let src = include_str!("../../../docs/ptc-25-04-31.sysml");
        assert!(
            parse_source(src).diagnostics.is_empty(),
            "expected 0 syntax parse errors on ptc-25-04-31.sysml"
        );
        let mut files = BTreeMap::new();
        files.insert("ptc-25-04-31.sysml".into(), src.into());
        let parsed = SysmlEngine::parse_workspace(&files);
        assert!(
            parsed.graph.diagnostics.len() <= 30,
            "expected <= 30 genuine model diagnostics after stdlib load (down from 252), got {}",
            parsed.graph.diagnostics.len()
        );
        for pkg in [
            "ISQ",
            "SI",
            "Quantities",
            "Views",
            "ModelingMetadata",
            "ShapeItems",
            "TradeStudies",
            "VerificationCases",
            "RiskMetadata",
            "Time::DateTime",
        ] {
            let needle = format!("unresolved reference `{pkg}");
            assert!(
                !parsed
                    .graph
                    .diagnostics
                    .iter()
                    .any(|d| d.message.contains(&needle)),
                "unexpected unresolved stdlib reference to {pkg}"
            );
        }
        assert!(!parsed.graph.part_defs.is_empty());
        assert!(parsed.graph.top_level_parts.keys().any(|id| id.short_name() == "vehicle_b"));
        assert!(parsed.graph.states.keys().any(|id| id.short_name() == "vehicleStates"));
        assert!(parsed
            .graph
            .views
            .keys()
            .any(|id| id.short_name() == "vehiclePartsTree_Safety"));
        assert!(!parsed.graph.requirements.is_empty());
    }

    #[test]
    fn extracts_nested_part_connections_and_explicit_port_directions() {
        let mut files = BTreeMap::new();
        files.insert(
            "m.sysml".into(),
            r#"package RoverPkg {
    port def PowerPort { out item power; }
    part def Battery {
        out port supply : PowerPort;
    }
    part def Distribution {
        in port input : PowerPort;
    }
    part def InspectionRover {
        part energy {
            part battery : Battery;
            part distribution : Distribution;
            connection batterySupply connect battery.supply to distribution.input;
        }
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        assert!(
            parsed
                .graph
                .connections
                .iter()
                .any(|c| c.name.as_deref() == Some("batterySupply")
                    && c.source_path == "battery.supply"
                    && c.target_path == "distribution.input"),
            "expected nested batterySupply connection inside part energy, got {:?}",
            parsed.graph.connections
        );
        let dist = parsed
            .graph
            .resolve_part_def(&ElementId::new("RoverPkg::Distribution"))
            .expect("Distribution part def");
        let input_port = dist
            .ports
            .iter()
            .find(|p| p.name == "input")
            .expect("input port");
        assert_eq!(
            input_port.direction,
            PortDirection::In,
            "explicit `in port` must keep PortDirection::In"
        );
    }

    #[test]
    fn extracts_state_entry_initial_transition_and_transition_names() {
        let mut files = BTreeMap::new();
        files.insert(
            "behavior.sysml".into(),
            r#"package RoverBehavior {
    state def OperatingMode {
        entry; then docked;
        state docked;
        state patrolling;
        transition dispatch first docked then patrolling;
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        assert!(
            parsed
                .graph
                .transitions
                .iter()
                .any(|t| t.source == "start" && t.target == "docked"),
            "expected initial transition start -> docked from `entry; then docked;`, got {:?}",
            parsed.graph.transitions
        );
        assert!(
            parsed.graph.transitions.iter().any(|t| {
                t.source == "docked"
                    && t.target == "patrolling"
                    && t.name.as_deref() == Some("dispatch")
            }),
            "expected named transition `dispatch`, got {:?}",
            parsed.graph.transitions
        );
    }

    #[test]
    fn resolves_custom_view_def_specialization_and_view_usage_typing() {
        let mut files = BTreeMap::new();
        files.insert(
            "views.sysml".into(),
            r#"package CompressorViews {
    private import StandardViewDefinitions::*;
    view overview : Structure { expose CompressorSystem::WorkshopContext; }
    view maintenance : Actions { expose CompressorBehavior::ServiceCompressor; }
    view states : States { expose CompressorBehavior::OperatingMode; }
    view def Structure :> InterconnectionView;
    view def Actions :> ActionFlowView;
    view def States :> StateTransitionView;
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        assert_eq!(
            parsed.graph.views[&ElementId::new("CompressorViews::overview")].kind,
            ViewKind::Interconnection
        );
        assert_eq!(
            parsed.graph.views[&ElementId::new("CompressorViews::maintenance")].kind,
            ViewKind::ActionFlow
        );
        assert_eq!(
            parsed.graph.views[&ElementId::new("CompressorViews::states")].kind,
            ViewKind::StateTransition
        );
        assert_eq!(
            parsed.graph.views[&ElementId::new("CompressorViews::Structure")].kind,
            ViewKind::Interconnection
        );
    }

    #[test]
    fn extracts_action_def_params_typed_usages_and_item_flows() {
        let mut files = BTreeMap::new();
        files.insert(
            "behavior.sysml".into(),
            r#"package CompressorBehavior {
    item def PressureReading;
    item def ControlCommand;
    action def SensePressure {
        out item reading : PressureReading;
    }
    action def ControlMotor {
        in item reading : PressureReading;
        out item command : ControlCommand;
    }
    action def CompressAir {
        action sense : SensePressure;
        action control : ControlMotor;
        first start then sense;
        first sense then control;
        first control then done;
        flow from sense.reading to control.reading;
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        let sense_def = &parsed.graph.actions[&ElementId::new("CompressorBehavior::SensePressure")];
        assert!(sense_def.is_def);
        assert_eq!(sense_def.params.len(), 1);
        assert_eq!(sense_def.params[0].name, "reading");
        assert_eq!(sense_def.params[0].direction, PortDirection::Out);

        let control_def = &parsed.graph.actions[&ElementId::new("CompressorBehavior::ControlMotor")];
        assert_eq!(control_def.params.len(), 2);
        assert_eq!(control_def.params[0].direction, PortDirection::In);
        assert_eq!(control_def.params[1].direction, PortDirection::Out);

        let compress = &parsed.graph.actions[&ElementId::new("CompressorBehavior::CompressAir")];
        assert!(compress.is_def);
        let sense_child = compress.children.iter().find(|c| c.name == "sense").unwrap();
        assert!(!sense_child.is_def);
        assert_eq!(
            sense_child.type_def.as_ref().map(|t| t.as_str()),
            Some("SensePressure")
        );

        let flows: Vec<_> = parsed
            .graph
            .connections
            .iter()
            .filter(|c| {
                c.owner_scope == compress.id && c.kind == RelationshipKind::Flow
            })
            .collect();
        assert_eq!(flows.len(), 1);
        assert_eq!(flows[0].source_path, "sense.reading");
        assert_eq!(flows[0].target_path, "control.reading");
    }

    #[test]
    fn extracts_nested_requirements_subjects_and_attributes() {
        let mut files = BTreeMap::new();
        files.insert(
            "reqs.sysml".into(),
            r#"package CompressorRequirements {
    private import ScalarValues::*;
    part def Tank;
    part def Compressor;
    requirement def <'COMP-001'> SafePressure {
        doc /* Tank pressure shall not exceed 800000 Pa. */
        subject tank : Tank;
        attribute maximum : Real default = 800000.0;
    }
    requirement workshopSpecification {
        doc /* Bounds and declared trace links. */
        subject compressor : Compressor;
        requirement pressure : SafePressure { subject tank = compressor; }
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        let safe_p = &parsed.graph.requirements[&ElementId::new("CompressorRequirements::SafePressure")];
        assert!(!safe_p.is_usage);
        assert_eq!(safe_p.short_id.as_deref(), Some("COMP-001"));
        assert_eq!(
            safe_p.subject.as_ref().map(|s| s.name.as_str()),
            Some("tank")
        );
        assert_eq!(
            safe_p
                .subject
                .as_ref()
                .and_then(|s| s.type_def.as_ref())
                .map(|t| t.as_str()),
            Some("Tank")
        );
        assert_eq!(safe_p.attributes.len(), 1);
        assert_eq!(safe_p.attributes[0].name, "maximum");

        let spec = &parsed.graph.requirements
            [&ElementId::new("CompressorRequirements::workshopSpecification")];
        assert_eq!(spec.children.len(), 1);
        assert_eq!(
            spec.children[0].as_str(),
            "CompressorRequirements::workshopSpecification::pressure"
        );
        let nested_p = &parsed.graph.requirements[&spec.children[0]];
        assert_eq!(nested_p.type_def.as_ref().map(|t| t.as_str()), Some("SafePressure"));
        assert_eq!(
            nested_p.subject.as_ref().and_then(|s| s.value_expr.as_deref()),
            Some("compressor")
        );
    }

    #[test]
    fn extracts_sequence_views_lifelines_messages_and_orders() {
        let mut files = BTreeMap::new();
        files.insert(
            "seq_model.sysml".into(),
            include_str!("../../../examples/sysml_view_editor/sequences/model.sysml").into(),
        );
        files.insert(
            "seq_views.sysml".into(),
            include_str!("../../../examples/sysml_view_editor/sequences/views.sysml").into(),
        );
        files.insert(
            "ac_seq.sysml".into(),
            include_str!("../../../examples/sysml_view_editor/air-compressor/sequence.sysml")
                .into(),
        );
        files.insert(
            "ac_views.sysml".into(),
            include_str!("../../../examples/sysml_view_editor/air-compressor/views.sysml").into(),
        );

        let parsed = SysmlEngine::parse_workspace(&files).graph;
        assert_eq!(
            parsed.views[&ElementId::new("InteractionViews::exchange")].kind,
            ViewKind::Sequence
        );
        assert_eq!(
            parsed.views[&ElementId::new("CompressorViews::startupSequence")].kind,
            ViewKind::Sequence
        );

        let exchange = parsed
            .sequences
            .get(&ElementId::new("SequenceExample::Exchange"))
            .expect("Exchange SequenceNode");
        assert!(exchange.is_def);
        assert_eq!(exchange.lifelines.len(), 2);
        assert_eq!(exchange.lifelines[0].name, "client");
        assert_eq!(exchange.lifelines[0].events.len(), 2);
        assert_eq!(exchange.lifelines[1].name, "server");
        assert_eq!(exchange.lifelines[1].events.len(), 2);
        assert_eq!(exchange.messages.len(), 2);
        assert_eq!(exchange.messages[0].name.as_deref(), Some("request"));
        assert_eq!(exchange.messages[0].payload.as_deref(), Some("Request"));
        assert_eq!(exchange.messages[0].source, "client.sent");
        assert_eq!(exchange.messages[0].target, "server.received");
        assert_eq!(exchange.messages[1].name.as_deref(), Some("reply"));
        assert_eq!(exchange.messages[1].payload.as_deref(), Some("Reply"));
        assert_eq!(exchange.orders.len(), 1);
        assert_eq!(exchange.orders[0].before, "server.received");
        assert_eq!(exchange.orders[0].after, "server.sent");

        let startup = parsed
            .sequences
            .get(&ElementId::new("CompressorSequence::Startup"))
            .expect("Startup SequenceNode");
        assert_eq!(startup.lifelines.len(), 5);
        assert_eq!(startup.messages.len(), 7);
        assert!(
            !startup.orders.is_empty(),
            "expected then event occurrence ordering inside Startup lifelines"
        );
    }

    #[test]
    fn extracts_library_package_flags_and_all_standard_view_definitions() {
        let mut files = BTreeMap::new();
        files.insert(
            "libs.sysml".into(),
            r#"library package CustomLib {
    private import StandardViewDefinitions::*;
    part def Sensor;
}
standard library package FakeStd {
    part def Actuator;
}
package UserViews {
    private import StandardViewDefinitions::*;
    view v1 : gv;
    view v2 : iv;
    view v3 : afv;
    view v4 : stv;
    view v5 : sv;
    view v6 : gev;
    view v7 : grv;
    view v8 : bv;
    view def TreeView :> GeneralView;
    view treeV : TreeView;
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files).graph;
        let custom_lib = &parsed.packages[&ElementId::new("CustomLib")];
        assert!(custom_lib.is_library);
        assert!(!custom_lib.is_standard);
        assert_eq!(custom_lib.stereotype(), "«library»");

        let fake_std = &parsed.packages[&ElementId::new("FakeStd")];
        assert!(fake_std.is_library);
        assert!(fake_std.is_standard);
        assert_eq!(fake_std.stereotype(), "«standard library»");

        assert_eq!(parsed.views[&ElementId::new("UserViews::v1")].kind, ViewKind::General);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v2")].kind, ViewKind::Interconnection);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v3")].kind, ViewKind::ActionFlow);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v4")].kind, ViewKind::StateTransition);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v5")].kind, ViewKind::Sequence);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v6")].kind, ViewKind::Geometry);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v7")].kind, ViewKind::Grid);
        assert_eq!(parsed.views[&ElementId::new("UserViews::v8")].kind, ViewKind::Browser);
        assert_eq!(parsed.views[&ElementId::new("UserViews::treeV")].kind, ViewKind::General);
    }

    #[test]
    fn extracts_ptc_25_04_31_domain_libraries_and_causation() {
        let mut files = BTreeMap::new();
        files.insert(
            "ptc-25-04-31.sysml".into(),
            include_str!("../../../docs/ptc-25-04-31.sysml").into(),
        );
        files.insert(
            "cause.sysml".into(),
            r#"package HazardModel {
    private import CauseAndEffect::*;
    occurrence powerLoss;
    occurrence controllerBrownout;
    #causation connection {
        end #cause ::> powerLoss;
        end #effect ::> controllerBrownout;
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files).graph;

        // §9.7 Geometry (ShapeItems::Box on vehicle_b: 4800 x 1840 x 1350 mm)
        let box_geom = parsed
            .geometry_items
            .values()
            .find(|g| g.shape_kind == ShapeKind::Box && g.length_um == Some(4_800_000))
            .expect("expected 4800 mm Box geometry on vehicle_b");
        assert_eq!(box_geom.width_um, Some(1_840_000));
        assert_eq!(box_geom.height_um, Some(1_350_000));

        // §9.3 Metadata (@Risk, @StatusInfo, @Rationale, #mop, #moe)
        assert!(
            parsed
                .metadata_annotations
                .iter()
                .any(|m| m.metaclass == "Risk" && !m.properties.is_empty()),
            "expected @Risk metadata annotation with properties"
        );
        assert!(
            parsed
                .metadata_annotations
                .iter()
                .any(|m| m.metaclass == "StatusInfo" && m.properties.contains_key("status")),
            "expected @StatusInfo metadata annotation"
        );
        assert!(
            parsed
                .metadata_annotations
                .iter()
                .any(|m| m.metaclass == "Rationale" && m.properties.contains_key("text")),
            "expected @Rationale metadata annotation"
        );
        assert!(
            parsed
                .metadata_annotations
                .iter()
                .any(|m| m.is_prefix && m.metaclass == "mop"),
            "expected #mop prefix metadata"
        );

        // §9.5 Cause & Effect + §9.6 Requirement Derivation + #refinement
        assert!(
            parsed
                .connections
                .iter()
                .any(|c| c.kind == RelationshipKind::Derivation),
            "expected #derivation connection in ptc-25-04-31"
        );
        assert!(
            parsed
                .connections
                .iter()
                .any(|c| c.kind == RelationshipKind::Refinement),
            "expected #refinement dependency in ptc-25-04-31"
        );
        assert!(
            parsed
                .connections
                .iter()
                .any(|c| c.kind == RelationshipKind::Causation
                    && c.source_path == "powerLoss"
                    && c.target_path == "controllerBrownout"),
            "expected #causation connection powerLoss -> controllerBrownout"
        );

        // §9.4 TradeStudies::TradeStudy
        let ts = parsed
            .trade_studies
            .values()
            .find(|t| t.name == "engineTradeOffAnalysis")
            .expect("expected engineTradeOffAnalysis TradeStudy");
        assert_eq!(ts.alternatives.len(), 2);
        assert!(ts
            .alternatives
            .iter()
            .any(|a| a.name == "vehicle_b_engine4cyl" && a.attributes.contains_key("engine.mass")));
    }

    #[test]
    fn stdlib_catalog_external_libs_units_and_interchange_round_trip() {
        // Catalog covers all 94 files
        let catalog = stdlib_catalog();
        assert_eq!(catalog.len(), 94, "expected 94 bundled stdlib files");
        let risk_src = stdlib_source("RiskMetadata").expect("RiskMetadata stdlib source");
        let syms = parse_library_symbols("RiskMetadata", risk_src, LibraryCategory::Domain);
        assert!(
            syms.iter().any(|s| s.name == "Risk"
                && s.normative_uuid
                    == interchange::normative_library_uuid("RiskMetadata::Risk", false)),
            "expected normative OMG UUID v5 for RiskMetadata::Risk"
        );

        // External custom library mounting resolves user imports cleanly
        let mut ext = BTreeMap::new();
        ext.insert(
            "company_lib.sysml".into(),
            "library package CompanyLib { part def TelemetryRadio; }".into(),
        );
        let mut user = BTreeMap::new();
        user.insert(
            "robot.sysml".into(),
            r#"package MyRobot {
    private import CompanyLib::*;
    part def Robot {
        part radio : TelemetryRadio;
    }
}"#
            .into(),
        );
        let res = SysmlEngine::parse_workspace_with_libraries(&user, &ext);
        let errors: Vec<_> = res
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .collect();
        assert!(errors.is_empty(), "expected 0 errors with external lib: {errors:?}");

        // §9.8 Unit conversion helpers
        assert_eq!(units::parse_length_to_micrometers("4800 [mm]"), Some(4_800_000));
        assert_eq!(units::parse_quantity_to_si_hint("4800 [mm]").as_deref(), Some("4.8 m"));
        assert_eq!(units::parse_quantity_to_si_hint("100 [degC]").as_deref(), Some("373.15 K"));

        // §9.1 Compact JSON, Full JSON, XMI, and .kpar ZIP round-trip
        let compact = interchange::export_compact_json(&user, &ext).expect("compact json");
        assert!(compact.contains("TelemetryRadio") || compact.contains("@type"));
        let lifted = interchange::import_interchange_json(&compact).expect("import json");
        assert!(!lifted.is_empty());

        let full = interchange::export_full_json(&user, &ext).expect("full json");
        assert!(full.contains("PartDefinition") || full.contains("@id"));

        let xmi = interchange::export_xmi(&user, &ext).expect("xmi export");
        assert!(xmi.contains("<xmi:XMI") && xmi.contains("xmi:id="));

        let kpar_bytes = interchange::export_kpar("my-robot", &user, &ext).expect("kpar export");
        let kpar_back = interchange::import_kpar(&kpar_bytes).expect("kpar import");
        assert_eq!(kpar_back.project_name, "my-robot");
        assert!(kpar_back.files.iter().any(|(n, _)| n == "robot.sysml"));
        assert!(kpar_back.files.iter().any(|(n, _)| n == "company_lib.sysml"));
        assert_eq!(
            kpar_back.metadata_index.get("MyRobot").map(String::as_str),
            Some("robot.sysml")
        );
    }

    #[test]
    fn evaluates_ptc_25_04_31_package_and_view_metadata_filters() {
        let mut files = BTreeMap::new();
        files.insert(
            "ptc-25-04-31.sysml".into(),
            include_str!("../../../docs/ptc-25-04-31.sysml").into(),
        );
        files.insert(
            "bracketed.sysml".into(),
            r#"package BracketedDemo {
    metadata def Safety { attribute isMandatory : ScalarValues::Boolean; }
    metadata def Security;
    package Src {
        part fender { @Safety { isMandatory = true; } }
        part lock { @Security; }
    }
    package OnlySafety {
        import Src::**[@Safety];
    }
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;

        let safety_group = graph
            .packages
            .iter()
            .find(|(id, _)| id.short_name() == "SafetyGroup")
            .map(|(_, p)| p)
            .expect("SafetyGroup package");
        assert!(safety_group.filtered_members.iter().any(|m| m.short_name() == "bumper"));
        assert!(safety_group.filtered_members.iter().any(|m| m.short_name() == "seatBelt"));
        assert!(safety_group.filtered_members.iter().any(|m| m.short_name() == "driverAirBag"));
        assert!(!safety_group.filtered_members.iter().any(|m| m.short_name() == "keylessEntry"));
        assert!(!safety_group.filtered_members.iter().any(|m| m.short_name() == "alarm"));

        let sec_group = graph
            .packages
            .iter()
            .find(|(id, _)| id.short_name() == "SecurityGroup")
            .map(|(_, p)| p)
            .expect("SecurityGroup package");
        assert!(sec_group.filtered_members.iter().any(|m| m.short_name() == "keylessEntry"));
        assert!(sec_group.filtered_members.iter().any(|m| m.short_name() == "alarm"));
        assert!(!sec_group.filtered_members.iter().any(|m| m.short_name() == "bumper"));

        let both_group = graph
            .packages
            .iter()
            .find(|(id, _)| id.short_name() == "SafetyandSecurityGroup")
            .map(|(_, p)| p)
            .expect("SafetyandSecurityGroup package");
        for expected in ["bumper", "keylessEntry", "alarm", "seatBelt", "driverAirBag"] {
            assert!(
                both_group.filtered_members.iter().any(|m| m.short_name() == expected),
                "expected {expected} in SafetyandSecurityGroup, got {:?}",
                both_group.filtered_members
            );
        }

        let mandatory_group = graph
            .packages
            .iter()
            .find(|(id, _)| id.short_name() == "MandatorySafetyGroup")
            .map(|(_, p)| p)
            .expect("MandatorySafetyGroup package");
        assert!(mandatory_group.filtered_members.iter().any(|m| m.short_name() == "bumper"));
        assert!(mandatory_group.filtered_members.iter().any(|m| m.short_name() == "seatBelt"));
        assert!(!mandatory_group.filtered_members.iter().any(|m| m.short_name() == "driverAirBag"));
        assert!(!mandatory_group.filtered_members.iter().any(|m| m.short_name() == "alarm"));

        let only_safety = graph
            .packages
            .get(&ElementId::new("BracketedDemo::OnlySafety"))
            .expect("OnlySafety package");
        assert!(only_safety.filtered_members.iter().any(|m| m.short_name() == "fender"));
        assert!(!only_safety.filtered_members.iter().any(|m| m.short_name() == "lock"));

        let safety_view = graph
            .views
            .values()
            .find(|v| v.name == "vehiclePartsTree_Safety")
            .expect("vehiclePartsTree_Safety view");
        assert!(
            safety_view.element_filters.iter().any(|f| f.contains("PartUsage")),
            "expected inherited PartUsage filter: {:?}",
            safety_view.element_filters
        );
        assert!(
            safety_view.filter_exprs.len() >= 2,
            "expected inherited PartUsage + @Safety filter_exprs: {:?}",
            safety_view.filter_exprs
        );
    }

    #[test]
    fn extracts_view_render_clauses_and_inherits_rendering() {
        let mut files = BTreeMap::new();
        files.insert(
            "ptc-25-04-31.sysml".into(),
            include_str!("../../../docs/ptc-25-04-31.sysml").into(),
        );
        files.insert(
            "render_views.sysml".into(),
            r#"package RenderDemo {
    private import Views::*;
    view customIc {
        render asInterconnectionDiagram;
    }
    view customTable {
        render asElementTable;
    }
    view customText {
        render asTextualNotation;
    }
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;

        let tree_view = graph
            .views
            .values()
            .find(|v| v.name == "TreeView")
            .expect("TreeView");
        assert_eq!(tree_view.kind, ViewKind::General);
        assert!(tree_view
            .rendering
            .as_deref()
            .is_some_and(|r| r.ends_with("asTreeDiagram")));

        let parts_tree_view = graph
            .views
            .values()
            .find(|v| v.name == "PartsTreeView")
            .expect("PartsTreeView");
        assert_eq!(parts_tree_view.kind, ViewKind::General);
        assert!(parts_tree_view
            .rendering
            .as_deref()
            .is_some_and(|r| r.ends_with("asTreeDiagram")));

        let safety_view = graph
            .views
            .values()
            .find(|v| v.name == "vehiclePartsTree_Safety")
            .expect("vehiclePartsTree_Safety");
        assert_eq!(safety_view.kind, ViewKind::General);
        assert!(safety_view
            .rendering
            .as_deref()
            .is_some_and(|r| r.ends_with("asTreeDiagram")));

        let ic = &graph.views[&ElementId::new("RenderDemo::customIc")];
        assert_eq!(ic.kind, ViewKind::Interconnection);
        assert!(ic.rendering.as_deref().is_some_and(|r| r.ends_with("asInterconnectionDiagram")));

        let tbl = &graph.views[&ElementId::new("RenderDemo::customTable")];
        assert_eq!(tbl.kind, ViewKind::Grid);
        assert!(tbl.rendering.as_deref().is_some_and(|r| r.ends_with("asElementTable")));

        let txt = &graph.views[&ElementId::new("RenderDemo::customText")];
        assert!(txt.rendering.as_deref().is_some_and(|r| r.ends_with("asTextualNotation")));
    }

    #[test]
    fn resolves_standalone_semantic_metadata_user_defined_keywords() {
        let mut files = BTreeMap::new();
        files.insert(
            "sem.sysml".into(),
            r#"package SituationPkg {
    private import Metaobjects::SemanticMetadata;
    occurrence situations[*] nonunique;
    metadata def situation :> SemanticMetadata {
        :>> baseType = situations meta SysML::Usage;
    }
    #situation def Failure;
    #situation batteryLow : Failure;
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;

        let sm = graph
            .semantic_metadata_defs
            .get(&ElementId::new("SituationPkg::situation"))
            .expect("SemanticMetadataDef SituationPkg::situation");
        assert!(
            sm.base_type.as_deref().is_some_and(|b| b.contains("SysML::Usage")),
            "expected base_type to include SysML::Usage, got {:?}",
            sm.base_type
        );

        let failure = graph
            .generic_elements
            .get(&ElementId::new("SituationPkg::Failure"))
            .expect("#situation def Failure");
        assert!(failure.is_def);
        assert_eq!(failure.custom_keyword.as_deref(), Some("situation"));

        let bat = graph
            .generic_elements
            .get(&ElementId::new("SituationPkg::batteryLow"))
            .expect("#situation batteryLow");
        assert!(!bat.is_def);
        assert_eq!(bat.custom_keyword.as_deref(), Some("situation"));
        assert_eq!(
            bat.type_ref.as_ref().map(|t| t.short_name()),
            Some("Failure")
        );
    }

    #[test]
    fn extracts_action_behavioral_nodes_and_succession_flows() {
        let mut files = BTreeMap::new();
        files.insert(
            "actions_full.sysml".into(),
            r#"package ActionFlowFull {
    private import ScalarValues::*;
    item def Ping;
    action def SubStep;
    action def Orchestrate {
        in x : Integer;
        perform sub : SubStep;
        accept p : Ping;
        send p to sub;
        assign x := x + 1;
        if x > 0 {
            action posBranch;
        } else {
            action negBranch;
        }
        while x < 10 {
            action stepLoop;
        }
        for i in (1, 2) {
            action eachItem;
        }
        succession flow from sub to p;
        return res : Integer;
    }
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;
        let orch = graph
            .actions
            .get(&ElementId::new("ActionFlowFull::Orchestrate"))
            .expect("Orchestrate action def");
        let kinds: Vec<ActionNodeKind> = orch.children.iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&ActionNodeKind::Perform), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::Accept), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::Send), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::Assign), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::If), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::WhileLoop), "kinds: {kinds:?}");
        assert!(kinds.contains(&ActionNodeKind::ForLoop), "kinds: {kinds:?}");

        let assign_node = orch
            .children
            .iter()
            .find(|c| c.kind == ActionNodeKind::Assign)
            .expect("Assign node");
        assert!(
            assign_node
                .detail
                .as_deref()
                .is_some_and(|d| d.starts_with("assign ")),
            "detail: {:?}",
            assign_node.detail
        );
        let if_node = orch
            .children
            .iter()
            .find(|c| c.kind == ActionNodeKind::If)
            .expect("If node");
        assert!(if_node.children.iter().any(|c| c.name == "posBranch"));
        assert!(if_node.children.iter().any(|c| c.name == "negBranch"));
        assert!(
            orch.return_param
                .as_deref()
                .is_some_and(|r| r.contains("res")),
            "return_param: {:?}",
            orch.return_param
        );
        assert!(graph
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::SuccessionFlow));
    }

    #[test]
    fn extracts_state_subactions_parallel_regions_and_bodyless_exhibit() {
        let mut files = BTreeMap::new();
        files.insert(
            "states_full.sysml".into(),
            r#"package StateFull {
    state def Machine parallel {
        state idle {
            entry action boot;
            do action monitor;
            exit action shutdown;
        }
        state active;
        transition first idle then active;
    }
    part controller {
        exhibit state m : Machine;
    }
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;
        let machine = graph
            .states
            .get(&ElementId::new("StateFull::Machine"))
            .expect("Machine state def");
        assert!(machine.is_parallel);
        let idle = machine
            .children
            .iter()
            .find(|c| c.name == "idle")
            .expect("idle state");
        assert!(idle.entry_action.as_deref().is_some_and(|s| s.contains("boot")));
        assert!(idle.do_action.as_deref().is_some_and(|s| s.contains("monitor")));
        assert!(idle.exit_action.as_deref().is_some_and(|s| s.contains("shutdown")));

        let exhibited = graph
            .states
            .get(&ElementId::new("StateFull::controller::m"))
            .expect("bodyless exhibited state");
        assert_eq!(
            exhibited.type_def.as_ref().map(|t| t.short_name()),
            Some("Machine")
        );
    }

    #[test]
    fn extracts_requirements_constraints_calcs_enums_ports_and_part_features() {
        let mut files = BTreeMap::new();
        files.insert(
            "all_ch7.sysml".into(),
            r#"package Ch7Full {
    private import ScalarValues::*;
    enum def Color { red; green; blue; }
    calc def TotalMass {
        in m1 : Real;
        in m2 : Real;
        return sum : Real;
        m1 + m2
    }
    constraint def MassLimit {
        in m : Real;
        m <= 1000
    }
    port def MultiBus {
        in item cmd : Integer;
        out item telemetry : Real;
        attribute baudRate : Integer;
    }
    concern def SafetyConcern;
    part def Operator;
    requirement def <'R1'> MassReq {
        actor op : Operator;
        stakeholder eng : Operator;
        frame sc : SafetyConcern;
        assume constraint { 1 == 1 }
        require constraint maxCheck : MassLimit;
    }
    part def Wheel;
    part def Chassis {
        ref driver : Operator;
        item payload : Real;
        attribute count : Integer;
        ref snapshot snap0 : Chassis;
        variation part def WheelVar {
            variant part heavyWheel : Wheel;
        }
        assert constraint limit : MassLimit;
        part w1 : Wheel;
        part w2 : Wheel;
        part w3 : Wheel;
        connect (w1, w2, w3);
    }
    alias ChassisAlias for Chassis;
    view compositeView {
        view subView {
            expose Ch7Full::ChassisAlias;
        }
    }
}"#
            .into(),
        );
        let graph = SysmlEngine::parse_workspace(&files).graph;

        let color = &graph.generic_elements[&ElementId::new("Ch7Full::Color")];
        assert!(color.members.contains(&"red".to_string()));
        assert!(color.members.contains(&"blue".to_string()));

        let calc = &graph.generic_elements[&ElementId::new("Ch7Full::TotalMass")];
        assert!(calc.members.iter().any(|m| m.contains("in m1")));
        assert!(calc.members.iter().any(|m| m.starts_with("return ")));
        assert!(calc.result_expr.as_deref().is_some_and(|r| r.contains("m1 + m2")));

        let cstr = &graph.generic_elements[&ElementId::new("Ch7Full::MassLimit")];
        assert!(cstr.members.iter().any(|m| m.contains("in m")));
        assert!(cstr.result_expr.as_deref().is_some_and(|r| r.contains("1000")));

        let bus = &graph.port_defs[&ElementId::new("Ch7Full::MultiBus")];
        assert!(bus.features.len() >= 3, "port features: {:?}", bus.features);

        let req = &graph.requirements[&ElementId::new("Ch7Full::MassReq")];
        assert!(req.actors.iter().any(|a| a.contains("op")));
        assert!(req.stakeholders.iter().any(|s| s.contains("eng")));
        assert!(!req.framed_concerns.is_empty());
        assert!(!req.assume_constraints.is_empty());
        assert!(!req.require_constraints.is_empty());

        let chassis = &graph.part_defs[&ElementId::new("Ch7Full::Chassis")];
        assert!(chassis.owned_features.iter().any(|f| f.contains("driver")));
        assert!(chassis.owned_features.iter().any(|f| f.contains("payload")));
        assert!(chassis.owned_features.iter().any(|f| f.contains("assert constraint limit")));
        let conn_edges: Vec<_> = graph
            .connections
            .iter()
            .filter(|c| c.owner_scope == ElementId::new("Ch7Full::Chassis"))
            .collect();
        assert!(conn_edges.len() >= 2, "n-ary connector edges: {conn_edges:?}");

        assert_eq!(
            graph
                .resolve_part_def(&ElementId::new("ChassisAlias"))
                .map(|p| p.id.as_str()),
            Some("Ch7Full::Chassis")
        );

        let comp = &graph.views[&ElementId::new("Ch7Full::compositeView")];
        assert_eq!(
            comp.child_views,
            vec![ElementId::new("Ch7Full::compositeView::subView")]
        );
    }

    #[test]
    fn extracts_ch8_metadata_bodies_about_targets_and_universal_annotations() {
        let mut files = BTreeMap::new();
        files.insert(
            "ch8.sysml".into(),
            r#"package Ch8Meta {
    abstract metadata def BaseRisk {
        attribute totalRisk : Integer;
    }
    metadata def Risk :> BaseRisk {
        attribute likelihood : Integer;
    }
    metadata def kw1 {
        attribute level : Integer;
    }
    metadata def kw2 {
        attribute tag : String;
    }
    metadata def CustomExt :> SemanticMetadata {
        :>> baseType = ItemUsage meta SysML::ItemUsage;
        :>> annotatedElement : SysML::ItemUsage;
    }
    #kw1 #kw2 metadata def TaggedMeta {
        attribute weight : Real;
    }
    #CustomExt #kw2 item multiTagged;
    part def Engine;
    part engine : Engine;
    @Risk about engine {
        totalRisk = 3;
        likelihood = 2;
    }
    metadata m : Risk about engine {
        totalRisk = 4;
    }
    action act {
        #kw1 action step {
            @Risk { totalRisk = 1; }
        }
        @Risk { likelihood = 5; }
    }
    state st {
        state sub {
            @Risk { totalRisk = 2; }
        }
        @Risk { likelihood = 6; }
    }
    port def BusPort {
        #kw1 port subPort;
        @Risk { totalRisk = 7; }
    }
    view myView {
        @Risk { totalRisk = 8; }
    }
    calc c {
        @Risk { totalRisk = 9; }
        in x : Real;
        return y : Real;
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        let errors: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
            .collect();
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
        let graph = &parsed.graph;

        let base_risk = &graph.generic_elements[&ElementId::new("Ch8Meta::BaseRisk")];
        assert!(base_risk.is_def);
        assert!(graph
            .element_modifiers
            .get(&base_risk.id)
            .is_some_and(|m| m.is_abstract));
        assert!(
            base_risk.members.iter().any(|m| m.contains("totalRisk : Integer")),
            "BaseRisk members: {:?}",
            base_risk.members
        );
        let risk = &graph.generic_elements[&ElementId::new("Ch8Meta::Risk")];
        assert!(
            risk.members.iter().any(|m| m.contains("likelihood : Integer")),
            "Risk members: {:?}",
            risk.members
        );

        let custom_ext = &graph.semantic_metadata_defs[&ElementId::new("Ch8Meta::CustomExt")];
        assert!(
            custom_ext
                .annotated_element_types
                .iter()
                .any(|t| t.contains("ItemUsage")),
            "annotated_element_types: {:?}",
            custom_ext.annotated_element_types
        );

        let tagged_meta = &graph.generic_elements[&ElementId::new("Ch8Meta::TaggedMeta")];
        assert_eq!(tagged_meta.kind, SysmlElementKind::Metadata);
        assert_eq!(tagged_meta.custom_keywords, vec!["kw1", "kw2"]);
        assert!(tagged_meta
            .members
            .iter()
            .any(|m| m.contains("weight : Real")));

        let multi = &graph.generic_elements[&ElementId::new("Ch8Meta::multiTagged")];
        assert_eq!(multi.custom_keywords, vec!["CustomExt", "kw2"]);
        assert_eq!(multi.kind, SysmlElementKind::Item);

        let anon_risk = graph
            .generic_elements
            .values()
            .find(|e| e.kind == SysmlElementKind::Metadata && !e.is_def && e.is_anonymous)
            .expect("expected anonymous @Risk about engine element");
        assert!(anon_risk
            .annotated_elements
            .iter()
            .any(|t| t.short_name() == "engine"));
        assert!(anon_risk.members.contains(&"totalRisk = 3".to_string()));
        assert!(anon_risk.members.contains(&"likelihood = 2".to_string()));

        let named_m = &graph.generic_elements[&ElementId::new("Ch8Meta::m")];
        assert!(!named_m.is_anonymous);
        assert!(named_m
            .annotated_elements
            .iter()
            .any(|t| t.short_name() == "engine"));
        assert!(named_m.members.contains(&"totalRisk = 4".to_string()));

        for (target, key, expected) in [
            ("Ch8Meta::act", "likelihood", "5"),
            ("Ch8Meta::act::step", "totalRisk", "1"),
            ("Ch8Meta::st", "likelihood", "6"),
            ("Ch8Meta::st::sub", "totalRisk", "2"),
            ("Ch8Meta::BusPort", "totalRisk", "7"),
            ("Ch8Meta::myView", "totalRisk", "8"),
            ("Ch8Meta::c", "totalRisk", "9"),
        ] {
            let tid = ElementId::new(target);
            let anns: Vec<_> = graph
                .metadata_annotations
                .iter()
                .filter(|a| a.target == tid && a.properties.get(key).map(String::as_str) == Some(expected))
                .collect();
            assert!(
                !anns.is_empty(),
                "expected @Risk({key}={expected}) on {target}, got: {:?}",
                graph
                    .metadata_annotations
                    .iter()
                    .filter(|a| a.target == tid)
                    .collect::<Vec<_>>()
            );
        }

        assert!(graph.metadata_annotations.iter().any(|a| {
            a.target == ElementId::new("Ch8Meta::act::step") && a.is_prefix && a.metaclass == "kw1"
        }));
        assert!(graph.metadata_annotations.iter().any(|a| {
            a.target == ElementId::new("Ch8Meta::BusPort::subPort")
                && a.is_prefix
                && a.metaclass == "kw1"
        }));
    }

    #[test]
    fn evaluates_chained_metadata_access_filter_expr() {
        let mut files = BTreeMap::new();
        files.insert(
            "ch8_filter.sysml".into(),
            r#"package Ch8Filter {
    metadata def Risk {
        attribute totalRisk : Integer;
    }
    part engine {
        @Risk { totalRisk = 3; }
    }
    part chassis {
        @Risk { totalRisk = 1; }
    }
    view highRiskView {
        expose Ch8Filter::*;
        filter (engine @@ Risk).totalRisk == 3;
    }
    view wildcardRiskView {
        expose Ch8Filter::*;
        filter engine.metadata.totalRisk == 3;
    }
    view lowRiskView {
        expose Ch8Filter::*;
        filter (engine @@ Risk).totalRisk == 99;
    }
}"#
            .into(),
        );
        let parsed = SysmlEngine::parse_workspace(&files);
        let errors: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
            .collect();
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
        let graph = &parsed.graph;

        let high = &graph.views[&ElementId::new("Ch8Filter::highRiskView")];
        assert!(
            high.filter_exprs.iter().any(|fe| matches!(
                fe,
                FilterExpr::ChainedPropertyCheck {
                    target,
                    metaclass,
                    property,
                    op: Some(FilterCmpOp::Eq),
                    expected: Some(exp),
                } if target == "engine" && metaclass == "Risk" && property == "totalRisk" && exp == "3"
            )),
            "expected ChainedPropertyCheck on highRiskView, got: {:?}",
            high.filter_exprs
        );
        let vf_high = ViewFilter {
            expose_patterns: high.expose_patterns.clone(),
            filter_exprs: high.filter_exprs.clone(),
            ..ViewFilter::default()
        };
        assert!(vf_high.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

        let wild = &graph.views[&ElementId::new("Ch8Filter::wildcardRiskView")];
        let vf_wild = ViewFilter {
            expose_patterns: wild.expose_patterns.clone(),
            filter_exprs: wild.filter_exprs.clone(),
            ..ViewFilter::default()
        };
        assert!(vf_wild.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

        let low = &graph.views[&ElementId::new("Ch8Filter::lowRiskView")];
        let vf_low = ViewFilter {
            expose_patterns: low.expose_patterns.clone(),
            filter_exprs: low.filter_exprs.clone(),
            ..ViewFilter::default()
        };
        assert!(!vf_low.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));
    }
}

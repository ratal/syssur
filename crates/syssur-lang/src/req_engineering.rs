//! Requirements Engineering: automatic hierarchical numbering (`@IdScheme`),
//! active uniqueness enforcement (`req-duplicate-id`), hybrid SysML v2 glossary
//! (`@GlossaryTerm` + model index), bilingual EN/FR INCOSE quality analysis,
//! and one-click constraint formalization (`require constraint { ... }`).

use crate::safety::clean_value_token;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, DiagnosticFix, DiagnosticItem, DiagnosticSeverity, DiagnosticTextEdit,
    ElementId, RequirementNode, Span,
};

/// Active requirement numbering scheme resolved from `@IdScheme` or package domain context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdSchemeConfig {
    pub prefix: String,
    pub pad_width: usize,
    pub separator: String,
    pub hierarchical: bool,
}

impl Default for IdSchemeConfig {
    fn default() -> Self {
        Self {
            prefix: "REQ".to_string(),
            pad_width: 3,
            separator: "-".to_string(),
            hierarchical: true,
        }
    }
}

/// Uniqueness state of a requirement's `short_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdUniquenessStatus {
    Unique,
    Duplicate,
    Missing,
}

impl IdUniquenessStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unique => "Unique",
            Self::Duplicate => "Duplicate",
            Self::Missing => "Missing",
        }
    }
}

/// Group of requirements sharing the same duplicate `short_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateIdGroup {
    pub short_id: String,
    pub requirement_ids: Vec<ElementId>,
}

/// Origin of a glossary entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlossarySource {
    Metadata,
    ModelElement,
}

impl GlossarySource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Metadata => "@GlossaryTerm",
            Self::ModelElement => "Model Index",
        }
    }
}

/// Canonical domain glossary entry extracted from `@GlossaryTerm` or auto-indexed from the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub term: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub definition: String,
    #[serde(default)]
    pub binds_to: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub category: String,
    pub source: GlossarySource,
    pub element_id: Option<ElementId>,
}

/// INCOSE / EARS textual quality finding category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityFindingKind {
    MissingDoc,
    MissingModalVerb,
    AmbiguousTerm,
    NonAtomic,
    UnformalizedThreshold,
}

impl QualityFindingKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::MissingDoc => "Missing doc",
            Self::MissingModalVerb => "Missing modal verb",
            Self::AmbiguousTerm => "Ambiguous term",
            Self::NonAtomic => "Non-atomic",
            Self::UnformalizedThreshold => "Unformalized threshold",
        }
    }
}

/// Single quality finding detected on a requirement's textual specification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityFinding {
    pub kind: QualityFindingKind,
    pub message: String,
    pub matched_text: Option<String>,
}

/// Candidate SysML v2 `require constraint` synthesized from textual analysis + glossary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormalizationSuggestion {
    pub summary: String,
    pub lhs: String,
    pub operator: String,
    pub value_expr: String,
    pub unit: Option<String>,
    pub sysml_snippet: String,
    pub matched_term: Option<String>,
    pub confidence_pct: u8,
}

/// Full per-requirement analysis record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementAnalysisItem {
    pub id: ElementId,
    pub name: String,
    pub short_id: Option<String>,
    pub id_status: IdUniquenessStatus,
    pub suggested_id: Option<String>,
    pub quality_score: u8,
    pub findings: Vec<QualityFinding>,
    pub matched_glossary_terms: Vec<String>,
    pub suggestions: Vec<FormalizationSuggestion>,
    pub has_formal_constraint: bool,
    pub doc: Option<String>,
    pub file: String,
    pub span: Span,
}

/// Workspace-wide Requirements Engineering & Glossary analysis report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementsEngineeringReport {
    pub items: Vec<RequirementAnalysisItem>,
    pub duplicates: Vec<DuplicateIdGroup>,
    pub missing_id_count: usize,
    pub duplicate_id_count: usize,
    pub avg_quality_score: u8,
    pub formalizable_count: usize,
    pub glossary: Vec<GlossaryEntry>,
}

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

fn find_id_scheme_annotation(graph: &DefinitionGraph, pkg_qn: &str) -> Option<IdSchemeConfig> {
    let pkg_short = pkg_qn.rsplit("::").next().unwrap_or(pkg_qn);
    let ann = graph.metadata_annotations.iter().find(|a| {
        a.metaclass.rsplit("::").next() == Some("IdScheme")
            && (a.target.as_str() == pkg_qn || a.target.short_name() == pkg_short)
    })?;
    Some(parse_id_scheme(ann))
}

fn parse_id_scheme(ann: &syssur_model::MetadataAnnotation) -> IdSchemeConfig {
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

fn owning_package_of(graph: &DefinitionGraph, id: &ElementId) -> Option<ElementId> {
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

fn parent_requirement_of<'a>(
    graph: &'a DefinitionGraph,
    req_id: &ElementId,
) -> Option<&'a RequirementNode> {
    let parent_str = req_id.as_str().rsplit_once("::").map(|(p, _)| p)?;
    let parent_id = ElementId::new(parent_str);
    graph.requirements.get(&parent_id)
}

fn collect_used_ids_upper(graph: &DefinitionGraph) -> BTreeSet<String> {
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

fn next_requirement_id_with_reserved(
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

// ---------------------------------------------------------------------------
// Hybrid Glossary Extraction (@GlossaryTerm + Model Index)
// ---------------------------------------------------------------------------

/// Extracts all explicit `@GlossaryTerm` entries and auto-indexes model attributes.
pub fn extract_glossary(graph: &DefinitionGraph) -> Vec<GlossaryEntry> {
    let mut out = Vec::new();
    let mut seen_keys = BTreeSet::new();

    // 1. Explicit `@GlossaryTerm` annotations (highest priority)
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "GlossaryTerm" {
            continue;
        }
        let term = ann
            .properties
            .get("termName")
            .or_else(|| ann.properties.get("term"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        if term.is_empty() {
            continue;
        }
        let aliases: Vec<String> = ann
            .properties
            .get("aliases")
            .map(|raw| {
                clean_value_token(raw)
                    .split([',', ';'])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let definition = ann
            .properties
            .get("termDefinition")
            .or_else(|| ann.properties.get("definition"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let binds_to = ann
            .properties
            .get("bindsTo")
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let unit = ann
            .properties
            .get("unitSymbol")
            .or_else(|| ann.properties.get("unit"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let category = ann
            .properties
            .get("category")
            .map(|s| clean_value_token(s))
            .unwrap_or_else(|| "Domain".to_string());

        let key = (term.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
        if seen_keys.insert(key) {
            out.push(GlossaryEntry {
                term,
                aliases,
                definition,
                binds_to,
                unit,
                category,
                source: GlossarySource::Metadata,
                element_id: Some(ann.target.clone()),
            });
        }
    }

    // 2. Auto-indexed PartDef attributes
    for def in graph.part_defs.values() {
        if def.span.file.is_empty() {
            continue;
        }
        for attr in &def.attribute_usages {
            let human = split_camel_to_phrase(&attr.name);
            let unit = infer_unit_from_ident(&attr.name).unwrap_or_default();
            let binds_to = attr.name.clone();
            let key = (human.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
            if seen_keys.insert(key) {
                let mut aliases = Vec::new();
                if !attr.name.eq_ignore_ascii_case(&human) {
                    aliases.push(attr.name.clone());
                }
                if let Some(stem) = strip_unit_suffix_phrase(&human, &unit) {
                    if stem.len() >= 3 && !aliases.iter().any(|a| a.eq_ignore_ascii_case(&stem)) {
                        aliases.push(stem);
                    }
                }
                out.push(GlossaryEntry {
                    term: human,
                    aliases,
                    definition: format!("Attribute `{}` on part def `{}`", attr.name, def.name),
                    binds_to,
                    unit,
                    category: def.name.clone(),
                    source: GlossarySource::ModelElement,
                    element_id: Some(def.id.clone()),
                });
            }
        }
    }

    // 3. Auto-indexed requirement attributes
    for req in graph.requirements.values() {
        if req.span.file.is_empty() {
            continue;
        }
        for attr in &req.attributes {
            let human = split_camel_to_phrase(&attr.name);
            let unit = infer_unit_from_ident(&attr.name).unwrap_or_default();
            let binds_to = attr.name.clone();
            let key = (human.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
            if seen_keys.insert(key) {
                let mut aliases = Vec::new();
                if !attr.name.eq_ignore_ascii_case(&human) {
                    aliases.push(attr.name.clone());
                }
                out.push(GlossaryEntry {
                    term: human,
                    aliases,
                    definition: format!("Attribute `{}` on requirement `{}`", attr.name, req.name),
                    binds_to,
                    unit,
                    category: "Requirement".to_string(),
                    source: GlossarySource::ModelElement,
                    element_id: Some(req.id.clone()),
                });
            }
        }
    }

    out.sort_by(|a, b| {
        let rank = |s: GlossarySource| match s {
            GlossarySource::Metadata => 0u8,
            GlossarySource::ModelElement => 1u8,
        };
        rank(a.source).cmp(&rank(b.source)).then_with(|| {
            a.term
                .to_ascii_lowercase()
                .cmp(&b.term.to_ascii_lowercase())
        })
    });
    out
}

fn split_camel_to_phrase(ident: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = ident.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        if i > 0
            && c.is_uppercase()
            && (chars[i - 1].is_lowercase()
                || (i + 1 < chars.len()
                    && chars[i + 1].is_lowercase()
                    && chars[i - 1].is_uppercase()))
        {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out.trim().to_string()
}

fn infer_unit_from_ident(ident: &str) -> Option<String> {
    let low = ident.to_ascii_lowercase();
    let suffixes = [
        ("kwh", "kWh"),
        ("kw", "kW"),
        ("khz", "kHz"),
        ("hz", "Hz"),
        ("ms", "ms"),
        ("km", "km"),
        ("kg", "kg"),
        ("nm", "Nm"),
        ("bar", "bar"),
        ("pct", "%"),
        ("percent", "%"),
        ("degc", "°C"),
        ("celsius", "°C"),
        ("volt", "V"),
        ("amp", "A"),
        ("watt", "W"),
        ("sec", "s"),
    ];
    for (suf, unit) in suffixes {
        if low.ends_with(suf) && low.len() > suf.len() {
            return Some(unit.to_string());
        }
    }
    None
}

fn strip_unit_suffix_phrase(phrase: &str, unit: &str) -> Option<String> {
    if unit.is_empty() {
        return None;
    }
    let u_low = unit.to_ascii_lowercase();
    let trimmed = phrase.trim();
    if let Some(head) = trimmed.strip_suffix(&format!(" {u_low}")) {
        let h = head.trim();
        if !h.is_empty() {
            return Some(h.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Bilingual EN + FR Textual Quality Analysis & Quantitative Formalization
// ---------------------------------------------------------------------------

const MODAL_VERBS: &[&str] = &[
    "shall", "must", "will", "doit", "devra", "doivent", "devront",
];

const AMBIGUOUS_TERMS: &[(&str, &str)] = &[
    (
        "as much as possible",
        "Quantify the target limit instead of 'as much as possible'.",
    ),
    (
        "autant que possible",
        "Quantifiez la limite au lieu de 'autant que possible'.",
    ),
    (
        "if possible",
        "Avoid conditional vagueness ('if possible').",
    ),
    (
        "si possible",
        "Évitez l'ambiguïté conditionnelle ('si possible').",
    ),
    (
        "to be determined",
        "Replace 'to be determined' with a concrete value.",
    ),
    (
        "à déterminer",
        "Remplacez 'à déterminer' par une valeur mesurable.",
    ),
    (
        "user-friendly",
        "Replace 'user-friendly' with measurable usability criteria.",
    ),
    (
        "convivial",
        "Remplacez 'convivial' par un critère d'ergonomie mesurable.",
    ),
    (
        "and/or",
        "Split 'and/or' into explicit, unambiguous conditions.",
    ),
    ("fast", "Quantify response time/speed instead of 'fast'."),
    (
        "quickly",
        "Quantify latency/time bound instead of 'quickly'.",
    ),
    (
        "rapide",
        "Quantifiez le temps de réponse ou la vitesse au lieu de 'rapide'.",
    ),
    (
        "rapidement",
        "Quantifiez le délai maximal au lieu de 'rapidement'.",
    ),
    (
        "sufficient",
        "Define an explicit threshold instead of 'sufficient'.",
    ),
    (
        "sufficiently",
        "Define an explicit threshold instead of 'sufficiently'.",
    ),
    (
        "suffisant",
        "Définissez un seuil explicite au lieu de 'suffisant'.",
    ),
    (
        "suffisamment",
        "Définissez un seuil explicite au lieu de 'suffisamment'.",
    ),
    (
        "adequate",
        "Define measurable acceptance criteria instead of 'adequate'.",
    ),
    (
        "adéquat",
        "Définissez un critère d'acceptation mesurable au lieu de 'adéquat'.",
    ),
    (
        "approximately",
        "Replace 'approximately' with an explicit tolerance range.",
    ),
    (
        "environ",
        "Remplacez 'environ' par une tolérance explicite (min/max).",
    ),
    (
        "roughly",
        "Replace 'roughly' with an explicit tolerance range.",
    ),
    (
        "should",
        "Use mandatory 'shall'/'must' instead of non-binding 'should'.",
    ),
    (
        "devrait",
        "Utilisez l'impératif 'doit' au lieu de 'devrait'.",
    ),
    (
        "could",
        "Avoid optional 'could' in verifiable requirements.",
    ),
    (
        "pourrait",
        "Évitez le conditionnel 'pourrait' dans une exigence vérifiable.",
    ),
    (
        "optimal",
        "Specify the optimization objective or bound instead of 'optimal'.",
    ),
    (
        "flexible",
        "Specify explicit configurability/extension bounds instead of 'flexible'.",
    ),
    ("easy", "Specify measurable effort/time instead of 'easy'."),
    (
        "facile",
        "Spécifiez un effort ou temps mesurable au lieu de 'facile'.",
    ),
    ("etc.", "Enumerate all items explicitly instead of 'etc.'."),
    ("tbd", "Replace 'TBD' with a verified requirement value."),
];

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

fn analyze_single_requirement_text(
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

fn count_modal_verbs(doc_lower: &str) -> usize {
    doc_lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| MODAL_VERBS.contains(w))
        .count()
}

fn contains_phrase(haystack: &str, needle: &str) -> bool {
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

fn entry_matches_text(entry: &GlossaryEntry, doc_lower: &str) -> bool {
    let term_low = entry.term.to_ascii_lowercase();
    if term_low.len() >= 3 && contains_phrase(doc_lower, &term_low) {
        return true;
    }
    entry.aliases.iter().any(|a| {
        let al = a.to_ascii_lowercase();
        al.len() >= 3 && contains_phrase(doc_lower, &al)
    })
}

const KNOWN_UNITS: &[&str] = &[
    "kWh", "kW", "MW", "W", "kHz", "MHz", "Hz", "ms", "km/h", "m/s", "km", "mm", "cm", "m", "kg",
    "g", "Nm", "N", "bar", "Pa", "kPa", "MPa", "°C", "C", "K", "V", "mV", "A", "mA", "%", "s", "h",
    "min",
];

fn extract_formalization_suggestions(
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

fn parse_leading_number_and_unit(raw: &str) -> Option<(String, Option<String>)> {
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

fn resolve_constraint_lhs(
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

fn find_subject_attr_path(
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

fn lhs_exists_in_req_scope(graph: &DefinitionGraph, req: &RequirementNode, lhs: &str) -> bool {
    if lhs.contains('.') {
        let root = lhs.split('.').next().unwrap_or("");
        if req.subject.as_ref().is_some_and(|s| s.name == root) {
            return true;
        }
        return graph.top_level_parts.values().any(|p| p.name == root);
    }
    req.attributes.iter().any(|a| a.name == lhs)
}

// ---------------------------------------------------------------------------
// Active Lint & Quick-Fix Integration
// ---------------------------------------------------------------------------

/// Runs active uniqueness control (`req-duplicate-id` Error + Quick-Fix) and optional
/// informational quality/numbering rules (`req-missing-id`, `req-ambiguous-text`).
pub fn run_req_engineering_lint(
    graph: &DefinitionGraph,
    files: &BTreeMap<String, String>,
    include_info: bool,
) -> Vec<DiagnosticItem> {
    let report = analyze_requirements(graph);
    let mut diags = Vec::new();

    for item in &report.items {
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let src = files.get(&item.file).map(String::as_str);

        if item.id_status == IdUniquenessStatus::Duplicate {
            if let Some(ref next_id) = item.suggested_id {
                let mut fixes = Vec::new();
                if let Some(text) = src {
                    if let Some(te) = plan_single_short_id_edit(&item.file, text, req, next_id) {
                        fixes.push(DiagnosticFix {
                            label: format!("Renumber duplicate to <'{next_id}'>"),
                            deletes: false,
                            semantic: false,
                            edits: vec![te],
                        });
                    }
                }
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "Duplicate requirement ID <'{}'> on `{}` (must be unique across workspace)",
                        item.short_id.as_deref().unwrap_or(""),
                        item.name
                    ),
                    span: item.span.clone(),
                    rule: Some("req-duplicate-id".to_string()),
                    is_lint: true,
                    fixes,
                });
            }
        }

        if include_info && item.id_status == IdUniquenessStatus::Missing {
            if let Some(ref next_id) = item.suggested_id {
                let mut fixes = Vec::new();
                if let Some(text) = src {
                    if let Some(te) = plan_single_short_id_edit(&item.file, text, req, next_id) {
                        fixes.push(DiagnosticFix {
                            label: format!("Assign ID <'{next_id}'>"),
                            deletes: false,
                            semantic: false,
                            edits: vec![te],
                        });
                    }
                }
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Info,
                    message: format!(
                        "Requirement `{}` has no short ID (suggested: <'{next_id}'>)",
                        item.name
                    ),
                    span: item.span.clone(),
                    rule: Some("req-missing-id".to_string()),
                    is_lint: true,
                    fixes,
                });
            }
        }

        if include_info {
            let amb_terms: Vec<&str> = item
                .findings
                .iter()
                .filter(|f| f.kind == QualityFindingKind::AmbiguousTerm)
                .filter_map(|f| f.matched_text.as_deref())
                .collect();
            if !amb_terms.is_empty() {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Info,
                    message: format!(
                        "Requirement `{}` contains ambiguous INCOSE term(s): {} (quality {}/100)",
                        item.name,
                        amb_terms.join(", "),
                        item.quality_score
                    ),
                    span: item.span.clone(),
                    rule: Some("req-ambiguous-text".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

// ---------------------------------------------------------------------------
// Deterministic In-Source Edit Planners (Undo/Redo Friendly)
// ---------------------------------------------------------------------------

fn plan_single_short_id_edit(
    file: &str,
    src: &str,
    req: &RequirementNode,
    new_id: &str,
) -> Option<DiagnosticTextEdit> {
    let start = req.span.start.min(src.len());
    let end = req.span.end.min(src.len());
    if start >= end {
        return None;
    }
    let slice = &src[start..end];
    let header_end = slice.find(['{', ';']).unwrap_or(slice.len());
    let header = &slice[..header_end];

    // If an existing `<...>` short_id exists in the header, replace it in place.
    if let (Some(open), Some(close)) = (header.find('<'), header.find('>')) {
        if close > open {
            return Some(DiagnosticTextEdit {
                file: file.to_string(),
                start: start + open,
                end: start + close + 1,
                replacement: format!("<'{new_id}'>"),
            });
        }
    }

    // Otherwise insert `<'new_id'> ` right after `requirement` (and optional `def`).
    let req_kw_pos = header.find("requirement")?;
    let mut pos = req_kw_pos + "requirement".len();
    while pos < header.len() && header.as_bytes()[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if header[pos..].starts_with("def")
        && header[pos + 3..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
    {
        pos += 3;
        while pos < header.len() && header.as_bytes()[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    Some(DiagnosticTextEdit {
        file: file.to_string(),
        start: start + pos,
        end: start + pos,
        replacement: format!("<'{new_id}'> "),
    })
}

fn apply_diag_edits(
    files: &BTreeMap<String, String>,
    edits: Vec<DiagnosticTextEdit>,
) -> BTreeMap<String, String> {
    let mut per_file: BTreeMap<String, Vec<DiagnosticTextEdit>> = BTreeMap::new();
    for e in edits {
        per_file.entry(e.file.clone()).or_default().push(e);
    }
    let mut updated = BTreeMap::new();
    for (file, mut list) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        list.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
        let mut out = src.clone();
        let mut last_start = usize::MAX;
        for e in list {
            if e.end > out.len() || e.start > e.end || e.end > last_start {
                continue;
            }
            out.replace_range(e.start..e.end, &e.replacement);
            last_start = e.start;
        }
        if out != *src {
            updated.insert(file, out);
        }
    }
    updated
}

/// Assigns unique IDs ONLY to requirements that have no `short_id` (preserves all existing IDs).
pub fn plan_assign_missing_ids(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
) -> BTreeMap<String, String> {
    let report = analyze_requirements(graph);
    let mut edits = Vec::new();
    for item in &report.items {
        if item.id_status != IdUniquenessStatus::Missing {
            continue;
        }
        let Some(ref next_id) = item.suggested_id else {
            continue;
        };
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let Some(src) = files.get(&item.file) else {
            continue;
        };
        if let Some(te) = plan_single_short_id_edit(&item.file, src, req, next_id) {
            edits.push(te);
        }
    }
    apply_diag_edits(files, edits)
}

/// Preserves the first occurrence of each duplicated `short_id` and renumbers subsequent duplicates.
pub fn plan_fix_duplicate_ids(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
) -> BTreeMap<String, String> {
    let report = analyze_requirements(graph);
    let mut edits = Vec::new();
    for item in &report.items {
        if item.id_status != IdUniquenessStatus::Duplicate {
            continue;
        }
        let Some(ref next_id) = item.suggested_id else {
            continue;
        };
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let Some(src) = files.get(&item.file) else {
            continue;
        };
        if let Some(te) = plan_single_short_id_edit(&item.file, src, req, next_id) {
            edits.push(te);
        }
    }
    apply_diag_edits(files, edits)
}

/// Inserts a new `@GlossaryTerm` annotation into `pkg_id` (ensuring `Requirements::Engineering::*` import).
pub fn plan_add_glossary_term(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    pkg_id: &ElementId,
    entry: &GlossaryEntry,
) -> BTreeMap<String, String> {
    let Some(pkg) = graph
        .packages
        .get(pkg_id)
        .or_else(|| graph.packages.values().next())
    else {
        return BTreeMap::new();
    };
    let file = &pkg.span.file;
    let Some(src) = files.get(file) else {
        return BTreeMap::new();
    };
    let start = pkg.span.start.min(src.len());
    let end = pkg.span.end.min(src.len());
    let Some(brace_rel) = src[start..end].find('{') else {
        return BTreeMap::new();
    };
    let insert_pos = start + brace_rel + 1;
    let outer_indent = line_indent_at(src, start);
    let indent = format!("{outer_indent}    ");

    let mut lines = Vec::new();
    if !src.contains("RequirementsEngineering") {
        lines.push(format!(
            "{indent}private import RequirementsEngineering::*;"
        ));
    }
    let mut block = format!(
        "{indent}@GlossaryTerm {{\n{indent}    termName = \"{}\";\n",
        escape_str(&entry.term)
    );
    if !entry.aliases.is_empty() {
        block.push_str(&format!(
            "{indent}    aliases = \"{}\";\n",
            escape_str(&entry.aliases.join(", "))
        ));
    }
    if !entry.definition.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    termDefinition = \"{}\";\n",
            escape_str(entry.definition.trim())
        ));
    }
    if !entry.binds_to.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    bindsTo = \"{}\";\n",
            escape_str(entry.binds_to.trim())
        ));
    }
    if !entry.unit.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    unitSymbol = \"{}\";\n",
            escape_str(entry.unit.trim())
        ));
    }
    if !entry.category.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    category = \"{}\";\n",
            escape_str(entry.category.trim())
        ));
    }
    block.push_str(&format!("{indent}}}"));
    lines.push(block);

    let edit = DiagnosticTextEdit {
        file: file.clone(),
        start: insert_pos,
        end: insert_pos,
        replacement: format!("\n{}", lines.join("\n")),
    };
    apply_diag_edits(files, vec![edit])
}

/// Inserts a synthesized `require constraint { ... }` snippet cleanly inside `req_id`.
pub fn plan_insert_formalized_constraint(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    req_id: &ElementId,
    suggestion: &FormalizationSuggestion,
) -> BTreeMap<String, String> {
    let Some(req) = graph.requirements.get(req_id) else {
        return BTreeMap::new();
    };
    let file = &req.span.file;
    let Some(src) = files.get(file) else {
        return BTreeMap::new();
    };
    let start = req.span.start.min(src.len());
    let end = req.span.end.min(src.len());
    if start >= end {
        return BTreeMap::new();
    }
    let slice = &src[start..end];
    let outer_indent = line_indent_at(src, start);
    let inner_indent = format!("{outer_indent}    ");
    let indented_snippet = suggestion
        .sysml_snippet
        .lines()
        .map(|l| format!("{inner_indent}{l}"))
        .collect::<Vec<_>>()
        .join("\n");

    let edit = if let Some(rel_close) = slice.rfind('}') {
        let pos = start + rel_close;
        let needs_nl = !src[..pos].ends_with('\n');
        let prefix = if needs_nl { "\n" } else { "" };
        DiagnosticTextEdit {
            file: file.clone(),
            start: pos,
            end: pos,
            replacement: format!("{prefix}{indented_snippet}\n{outer_indent}"),
        }
    } else if let Some(rel_semi) = slice.rfind(';') {
        let pos = start + rel_semi;
        DiagnosticTextEdit {
            file: file.clone(),
            start: pos,
            end: pos + 1,
            replacement: format!(" {{\n{indented_snippet}\n{outer_indent}}}"),
        }
    } else {
        return BTreeMap::new();
    };

    apply_diag_edits(files, vec![edit])
}

fn line_indent_at(src: &str, byte_offset: usize) -> String {
    let safe = byte_offset.min(src.len());
    let line_start = src[..safe].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..safe]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn escape_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "'")
        .replace(['\n', '\r'], " ")
}

// ---------------------------------------------------------------------------
// Exports (CSV & Markdown)
// ---------------------------------------------------------------------------

pub fn format_req_analysis_csv(report: &RequirementsEngineeringReport) -> String {
    let mut out = String::from(
        "Requirement,ShortId,IdStatus,SuggestedId,QualityScore,GlossaryTerms,Findings,SuggestedConstraint\n",
    );
    for it in &report.items {
        let findings: Vec<String> = it
            .findings
            .iter()
            .map(|f| format!("{}: {}", f.kind.label(), f.message))
            .collect();
        let sug = it
            .suggestions
            .first()
            .map(|s| s.sysml_snippet.replace('\n', " "))
            .unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(&it.name),
            csv_escape(it.short_id.as_deref().unwrap_or("")),
            it.id_status.label(),
            csv_escape(it.suggested_id.as_deref().unwrap_or("")),
            it.quality_score,
            csv_escape(&it.matched_glossary_terms.join("; ")),
            csv_escape(&findings.join(" | ")),
            csv_escape(&sug),
        ));
    }
    out
}

pub fn format_req_analysis_markdown(report: &RequirementsEngineeringReport) -> String {
    let mut out = format!(
        "### Requirements Engineering & Glossary Analysis\n\n\
         - **Requirements:** {}\n\
         - **Duplicate IDs:** {}\n\
         - **Missing IDs:** {}\n\
         - **Average Quality Score:** {}/100\n\
         - **Formalizable Requirements:** {}\n\
         - **Glossary Entries:** {}\n\n\
         | ID | Status | Requirement | Quality | Glossary Terms | Suggested Constraint |\n\
         |---|---|---|---|---|---|\n",
        report.items.len(),
        report.duplicate_id_count,
        report.missing_id_count,
        report.avg_quality_score,
        report.formalizable_count,
        report.glossary.len(),
    );
    for it in &report.items {
        let terms = if it.matched_glossary_terms.is_empty() {
            "—".to_string()
        } else {
            it.matched_glossary_terms.join(", ")
        };
        let sug = it
            .suggestions
            .first()
            .map(|s| format!("`{}`", s.sysml_snippet.replace('\n', " ")))
            .unwrap_or_else(|| "—".to_string());
        out.push_str(&format!(
            "| {} | {} | {} | {}/100 | {} | {} |\n",
            it.short_id.as_deref().unwrap_or("—").replace('|', "\\|"),
            it.id_status.label(),
            it.name.replace('|', "\\|"),
            it.quality_score,
            terms.replace('|', "\\|"),
            sug.replace('|', "\\|"),
        ));
    }
    out
}

fn csv_escape(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_string()
    }
}

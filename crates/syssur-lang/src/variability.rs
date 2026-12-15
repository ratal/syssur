//! Model-Based Product Line Engineering (MBPLE) variability extraction,
//! real-time CSP/SAT inter-variation solving, Z3 integration, SysML v2
//! configuration materialization, and CSV/Markdown exports.

use crate::safety::{asil_from_annotations, clean_value_token};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ActionNode, AttributeUsage, DefinitionGraph, ElementId, FeatureOrigin, MetadataAnnotation,
    PartUsage, Span, StateNode, SysmlElementKind,
};

/// Engineering discipline bucket displayed in the MBPLE Configuration Matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum VariationDiscipline {
    Architecture,
    Behavior,
    Requirements,
    SafetyCyber,
    Parameters,
}

impl VariationDiscipline {
    pub const fn all() -> &'static [Self] {
        &[
            Self::Architecture,
            Self::Behavior,
            Self::Requirements,
            Self::SafetyCyber,
            Self::Parameters,
        ]
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Architecture => "architecture",
            Self::Behavior => "behavior",
            Self::Requirements => "requirements",
            Self::SafetyCyber => "safety_cyber",
            Self::Parameters => "parameters",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Architecture => "Architecture",
            Self::Behavior => "Behavior",
            Self::Requirements => "Requirements",
            Self::SafetyCyber => "Safety & Cyber",
            Self::Parameters => "Parameters",
        }
    }

    fn from_metadata(raw: &str) -> Option<Self> {
        let low = clean_value_token(raw).to_ascii_lowercase();
        if low.contains("behav") || low.contains("action") || low.contains("state") {
            Some(Self::Behavior)
        } else if low.contains("req") {
            Some(Self::Requirements)
        } else if low.contains("safe")
            || low.contains("cyber")
            || low.contains("hara")
            || low.contains("tara")
            || low.contains("asil")
        {
            Some(Self::SafetyCyber)
        } else if low.contains("param") || low.contains("attr") {
            Some(Self::Parameters)
        } else if low.contains("arch") || low.contains("struct") || low.contains("part") {
            Some(Self::Architecture)
        } else {
            None
        }
    }
}

/// One selectable variant inside a `VariationPoint`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantOption {
    pub id: ElementId,
    pub name: String,
    pub type_name: Option<String>,
    pub value_expr: Option<String>,
    pub doc: Option<String>,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub safety_level: Option<String>,
    pub span: Span,
}

/// Extracted SysML v2 `variation` point with its candidate `variant` choices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariationPoint {
    pub id: ElementId,
    pub qualified_name: String,
    pub name: String,
    pub owner_context: String,
    pub discipline: VariationDiscipline,
    pub is_definition: bool,
    pub type_name: Option<String>,
    pub min_select: usize,
    pub max_select: Option<usize>,
    pub variants: Vec<VariantOption>,
    pub doc: Option<String>,
    pub span: Span,
}

/// Classification of an inter-variation constraint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VariabilityConstraintKind {
    Requires,
    Excludes,
    AssertExpression,
}

impl VariabilityConstraintKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Requires => "@Requires",
            Self::Excludes => "@Excludes",
            Self::AssertExpression => "assert constraint",
        }
    }
}

/// Cross-point variability rule extracted from `@Requires`, `@Excludes`, or `assert constraint`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariabilityConstraint {
    pub id: String,
    pub name: String,
    pub kind: VariabilityConstraintKind,
    pub expression: String,
    pub source_element: ElementId,
    pub file: String,
    pub rationale: Option<String>,
    pub span: Span,
}

/// Named vehicle / system configuration found in the SysML v2 workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedConfiguration {
    pub id: ElementId,
    pub name: String,
    pub base_def: Option<String>,
    pub doc: Option<String>,
    pub selections: BTreeMap<String, String>,
    pub span: Span,
}

/// Complete extracted product line variability model.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariabilityModel {
    pub points: Vec<VariationPoint>,
    pub constraints: Vec<VariabilityConstraint>,
    pub configurations: Vec<NamedConfiguration>,
}

/// Variant option blocked by one or more active selections/constraints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedChoice {
    pub point_name: String,
    pub variant_name: String,
    pub reasons: Vec<String>,
    pub conflicting_constraints: Vec<String>,
}

/// Evaluation verdict for one constraint under a (partial or complete) configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstraintEvalStatus {
    Satisfied,
    Violated,
    Undecided,
}

impl ConstraintEvalStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Satisfied => "Satisfied",
            Self::Violated => "Violated",
            Self::Undecided => "Undecided",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintEvalOutcome {
    pub id: String,
    pub name: String,
    pub kind: VariabilityConstraintKind,
    pub expression: String,
    pub status: ConstraintEvalStatus,
    pub rationale: Option<String>,
}

/// Full real-time CSP/SAT evaluation report for the current selections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigurationEvalResult {
    pub is_consistent: bool,
    pub is_complete: bool,
    pub outcomes: Vec<ConstraintEvalOutcome>,
    pub blocked_choices: Vec<BlockedChoice>,
    pub witness_completion: BTreeMap<String, String>,
    pub unsat_core: Vec<String>,
}

/// Native Z3 + interval verification report for a configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Z3VariabilityCheckResult {
    pub z3_available: bool,
    pub engine: String,
    pub z3_version: Option<String>,
    pub sat_status: String,
    pub witness: BTreeMap<String, String>,
    pub unsat_reasons: Vec<String>,
    pub smt_report: Option<crate::eval::SmtVerifyResponse>,
}

/// Fast check used by the GUI to auto-open the Variability tab.
pub fn workspace_has_variability(graph: &DefinitionGraph) -> bool {
    graph
        .element_modifiers
        .values()
        .any(|m| m.is_variation || m.is_variant)
        || graph.metadata_annotations.iter().any(|a| {
            let tail = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
            matches!(tail, "Requires" | "Excludes" | "VariantGroup")
        })
}

/// Extracts all variation points, inter-variation constraints, and named configurations.
pub fn extract_variability_model(graph: &DefinitionGraph) -> VariabilityModel {
    let mut ctx = ExtractCtx::new(graph);
    ctx.collect_from_part_defs();
    ctx.collect_from_top_level_parts();
    ctx.collect_from_actions();
    ctx.collect_from_states();
    ctx.collect_from_requirements();
    ctx.collect_from_generic_elements();
    ctx.dedup_and_enrich_points();

    let points = ctx.points;
    let constraints = extract_constraints(graph, &points);
    let configurations = extract_named_configurations(graph, &points);
    VariabilityModel {
        points,
        constraints,
        configurations,
    }
}

struct ExtractCtx<'a> {
    graph: &'a DefinitionGraph,
    points: Vec<VariationPoint>,
    seen_ids: BTreeSet<String>,
}

impl<'a> ExtractCtx<'a> {
    fn new(graph: &'a DefinitionGraph) -> Self {
        Self {
            graph,
            points: Vec::new(),
            seen_ids: BTreeSet::new(),
        }
    }

    fn is_variation(&self, id: &ElementId) -> bool {
        self.graph
            .element_modifiers
            .get(id)
            .is_some_and(|m| m.is_variation)
    }

    fn is_variant(&self, id: &ElementId) -> bool {
        self.graph
            .element_modifiers
            .get(id)
            .is_some_and(|m| m.is_variant)
    }

    fn safety_label(&self, id: &ElementId) -> Option<String> {
        if let Some(asil) = asil_from_annotations(self.graph, id) {
            return Some(asil.short_label().to_string());
        }
        for ann in &self.graph.metadata_annotations {
            if &ann.target != id {
                continue;
            }
            for k in ["asil", "cal", "riskLevel", "safetyLevel"] {
                if let Some(v) = ann.properties.get(k) {
                    let cleaned = clean_value_token(v);
                    if !cleaned.is_empty() {
                        return Some(cleaned);
                    }
                }
            }
        }
        None
    }

    fn infer_discipline(
        &self,
        id: &ElementId,
        default: VariationDiscipline,
    ) -> VariationDiscipline {
        for ann in &self.graph.metadata_annotations {
            let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
            if tail == "VariantGroup" && &ann.target == id {
                if let Some(raw) = ann.properties.get("discipline") {
                    if let Some(parsed) = VariationDiscipline::from_metadata(raw) {
                        return parsed;
                    }
                }
            }
        }
        let qn = id.as_str().to_ascii_lowercase();
        let has_safety_ann = self.graph.metadata_annotations.iter().any(|ann| {
            let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
            (&ann.target == id
                || ann
                    .target
                    .as_str()
                    .starts_with(&format!("{}::", id.as_str())))
                && matches!(
                    tail,
                    "Hazard" | "HazardousEvent" | "Risk" | "ThreatScenario" | "Asset" | "CyberRisk"
                )
        });
        if has_safety_ann
            || qn.contains("safety")
            || qn.contains("cyber")
            || qn.contains("hara")
            || qn.contains("tara")
            || qn.contains("security")
            || qn.contains("asil")
        {
            return VariationDiscipline::SafetyCyber;
        }
        default
    }

    fn group_cardinality(&self, id: &ElementId) -> (usize, Option<usize>) {
        for ann in &self.graph.metadata_annotations {
            let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
            if tail == "VariantGroup" && &ann.target == id {
                let min_s = ann
                    .properties
                    .get("minSelect")
                    .and_then(|s| clean_value_token(s).parse::<usize>().ok())
                    .unwrap_or(1);
                let max_s = ann
                    .properties
                    .get("maxSelect")
                    .and_then(|s| clean_value_token(s).parse::<usize>().ok())
                    .or(Some(1));
                return (min_s, max_s);
            }
        }
        (1, Some(1))
    }

    fn push_point(&mut self, mut point: VariationPoint) {
        let key = point.id.as_str().to_string();
        if !self.seen_ids.insert(key) {
            return;
        }
        // Remove duplicate variant names preserving order.
        let mut seen_v = BTreeSet::new();
        point.variants.retain(|v| seen_v.insert(v.name.clone()));
        self.points.push(point);
    }

    fn collect_from_part_defs(&mut self) {
        for def in self.graph.part_defs.values() {
            let owner = owner_context_of(&def.id);
            if self.is_variation(&def.id) {
                let mut variants = Vec::new();
                for p in &def.parts {
                    if self.is_variant(&p.id) || def.parts.iter().all(|c| !self.is_variation(&c.id))
                    {
                        variants.push(self.variant_from_part(p));
                    }
                }
                self.append_generic_variants(&def.id, &mut variants);
                let (min_select, max_select) = self.group_cardinality(&def.id);
                let discipline = self.infer_discipline(&def.id, VariationDiscipline::Architecture);
                self.push_point(VariationPoint {
                    id: def.id.clone(),
                    qualified_name: def.id.as_str().to_string(),
                    name: def.name.clone(),
                    owner_context: owner.clone(),
                    discipline,
                    is_definition: true,
                    type_name: None,
                    min_select,
                    max_select,
                    variants,
                    doc: self
                        .graph
                        .generic_elements
                        .get(&def.id)
                        .and_then(|e| e.doc.clone()),
                    span: def.span.clone(),
                });
            }
            for p in &def.parts {
                self.walk_part_usage(p, &def.name);
            }
            for a in &def.attribute_usages {
                self.check_attribute_variation(a, &def.name);
            }
        }
    }

    fn collect_from_top_level_parts(&mut self) {
        for part in self.graph.top_level_parts.values() {
            let owner = owner_context_of(&part.id);
            self.walk_part_usage(part, &owner);
        }
    }

    fn walk_part_usage(&mut self, part: &PartUsage, owner: &str) {
        if self.is_variation(&part.id) {
            let mut variants = Vec::new();
            for child in &part.nested_parts {
                if self.is_variant(&child.id) || !self.is_variation(&child.id) {
                    variants.push(self.variant_from_part(child));
                }
            }
            if variants.is_empty() {
                if let Some(ref td) = part.type_def {
                    if let Some(tdef) = self.graph.resolve_part_def(td) {
                        for p in &tdef.parts {
                            variants.push(self.variant_from_part(p));
                        }
                    }
                }
            }
            self.append_generic_variants(&part.id, &mut variants);
            let (min_select, max_select) = self.group_cardinality(&part.id);
            let discipline = self.infer_discipline(&part.id, VariationDiscipline::Architecture);
            self.push_point(VariationPoint {
                id: part.id.clone(),
                qualified_name: part.id.as_str().to_string(),
                name: part.name.clone(),
                owner_context: owner.to_string(),
                discipline,
                is_definition: false,
                type_name: part.type_def.as_ref().map(|d| d.short_name().to_string()),
                min_select,
                max_select,
                variants,
                doc: self
                    .graph
                    .generic_elements
                    .get(&part.id)
                    .and_then(|e| e.doc.clone()),
                span: part.span.clone(),
            });
        }
        for child in &part.nested_parts {
            self.walk_part_usage(child, &part.name);
        }
        for attr in &part.attributes {
            self.check_attribute_variation(attr, &part.name);
        }
    }

    fn check_attribute_variation(&mut self, attr: &AttributeUsage, owner: &str) {
        if !self.is_variation(&attr.id) {
            return;
        }
        let mut variants = Vec::new();
        self.append_generic_variants(&attr.id, &mut variants);
        if variants.is_empty() {
            if let Some(ref ty_name) = attr.type_name {
                let target_id = ElementId::new(ty_name);
                if let Some(enum_el) = self.graph.generic_elements.get(&target_id).or_else(|| {
                    self.graph.generic_elements.values().find(|e| {
                        e.name == target_id.short_name() && matches!(e.kind, SysmlElementKind::Enum)
                    })
                }) {
                    for member in &enum_el.members {
                        variants.push(VariantOption {
                            id: enum_el.id.child(member),
                            name: member.clone(),
                            type_name: Some(enum_el.name.clone()),
                            value_expr: None,
                            doc: None,
                            attributes: BTreeMap::new(),
                            safety_level: None,
                            span: enum_el.span.clone(),
                        });
                    }
                }
            }
        }
        let (min_select, max_select) = self.group_cardinality(&attr.id);
        let discipline = self.infer_discipline(&attr.id, VariationDiscipline::Parameters);
        self.push_point(VariationPoint {
            id: attr.id.clone(),
            qualified_name: attr.id.as_str().to_string(),
            name: attr.name.clone(),
            owner_context: owner.to_string(),
            discipline,
            is_definition: false,
            type_name: attr.type_name.clone(),
            min_select,
            max_select,
            variants,
            doc: self
                .graph
                .generic_elements
                .get(&attr.id)
                .and_then(|e| e.doc.clone()),
            span: attr.span.clone(),
        });
    }

    fn collect_from_actions(&mut self) {
        for act in self.graph.actions.values() {
            let owner = owner_context_of(&act.id);
            self.walk_action(act, &owner);
        }
    }

    fn walk_action(&mut self, act: &ActionNode, owner: &str) {
        if self.is_variation(&act.id) {
            let mut variants: Vec<VariantOption> = act
                .children
                .iter()
                .filter(|c| self.is_variant(&c.id) || !self.is_variation(&c.id))
                .map(|c| VariantOption {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    type_name: c.type_def.as_ref().map(|d| d.short_name().to_string()),
                    value_expr: c.detail.clone(),
                    doc: c.doc.clone(),
                    attributes: BTreeMap::new(),
                    safety_level: self.safety_label(&c.id),
                    span: c.span.clone(),
                })
                .collect();
            self.append_generic_variants(&act.id, &mut variants);
            let (min_select, max_select) = self.group_cardinality(&act.id);
            let discipline = self.infer_discipline(&act.id, VariationDiscipline::Behavior);
            self.push_point(VariationPoint {
                id: act.id.clone(),
                qualified_name: act.id.as_str().to_string(),
                name: act.name.clone(),
                owner_context: owner.to_string(),
                discipline,
                is_definition: act.is_def,
                type_name: act.type_def.as_ref().map(|d| d.short_name().to_string()),
                min_select,
                max_select,
                variants,
                doc: act.doc.clone(),
                span: act.span.clone(),
            });
        }
        for child in &act.children {
            self.walk_action(child, &act.name);
        }
    }

    fn collect_from_states(&mut self) {
        for st in self.graph.states.values() {
            let owner = owner_context_of(&st.id);
            self.walk_state(st, &owner);
        }
    }

    fn walk_state(&mut self, st: &StateNode, owner: &str) {
        if self.is_variation(&st.id) {
            let mut variants: Vec<VariantOption> = st
                .children
                .iter()
                .filter(|c| self.is_variant(&c.id) || !self.is_variation(&c.id))
                .map(|c| VariantOption {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    type_name: c.type_def.as_ref().map(|d| d.short_name().to_string()),
                    value_expr: c.do_action.clone(),
                    doc: c.doc.clone(),
                    attributes: BTreeMap::new(),
                    safety_level: self.safety_label(&c.id),
                    span: c.span.clone(),
                })
                .collect();
            self.append_generic_variants(&st.id, &mut variants);
            let (min_select, max_select) = self.group_cardinality(&st.id);
            let discipline = self.infer_discipline(&st.id, VariationDiscipline::Behavior);
            self.push_point(VariationPoint {
                id: st.id.clone(),
                qualified_name: st.id.as_str().to_string(),
                name: st.name.clone(),
                owner_context: owner.to_string(),
                discipline,
                is_definition: st.is_def,
                type_name: st.type_def.as_ref().map(|d| d.short_name().to_string()),
                min_select,
                max_select,
                variants,
                doc: st.doc.clone(),
                span: st.span.clone(),
            });
        }
        for child in &st.children {
            self.walk_state(child, &st.name);
        }
    }

    fn collect_from_requirements(&mut self) {
        for req in self.graph.requirements.values() {
            if !self.is_variation(&req.id) {
                continue;
            }
            let mut variants = Vec::new();
            for child_id in &req.children {
                if let Some(child_req) = self.graph.requirements.get(child_id) {
                    if self.is_variant(child_id) || !self.is_variation(child_id) {
                        let mut attrs = BTreeMap::new();
                        for a in &child_req.attributes {
                            if let Some(ref v) = a.value_expr {
                                attrs.insert(a.name.clone(), clean_value_token(v));
                            }
                        }
                        variants.push(VariantOption {
                            id: child_req.id.clone(),
                            name: child_req.name.clone(),
                            type_name: child_req
                                .type_def
                                .as_ref()
                                .map(|d| d.short_name().to_string()),
                            value_expr: child_req.require_constraints.first().cloned(),
                            doc: child_req.doc.clone(),
                            attributes: attrs,
                            safety_level: self.safety_label(&child_req.id),
                            span: child_req.span.clone(),
                        });
                    }
                }
            }
            self.append_generic_variants(&req.id, &mut variants);
            let (min_select, max_select) = self.group_cardinality(&req.id);
            let discipline = self.infer_discipline(&req.id, VariationDiscipline::Requirements);
            self.push_point(VariationPoint {
                id: req.id.clone(),
                qualified_name: req.id.as_str().to_string(),
                name: req.name.clone(),
                owner_context: owner_context_of(&req.id),
                discipline,
                is_definition: !req.is_usage,
                type_name: req.type_def.as_ref().map(|d| d.short_name().to_string()),
                min_select,
                max_select,
                variants,
                doc: req.doc.clone(),
                span: req.span.clone(),
            });
        }
    }

    fn collect_from_generic_elements(&mut self) {
        let var_ids: Vec<ElementId> = self
            .graph
            .element_modifiers
            .iter()
            .filter(|(id, m)| m.is_variation && !self.seen_ids.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();

        for id in var_ids {
            let Some(el) = self.graph.generic_elements.get(&id) else {
                continue;
            };
            let mut variants = Vec::new();
            self.append_generic_variants(&id, &mut variants);
            if variants.is_empty() && matches!(el.kind, SysmlElementKind::Enum) {
                for m in &el.members {
                    variants.push(VariantOption {
                        id: id.child(m),
                        name: m.clone(),
                        type_name: Some(el.name.clone()),
                        value_expr: None,
                        doc: None,
                        attributes: BTreeMap::new(),
                        safety_level: None,
                        span: el.span.clone(),
                    });
                }
            }
            let default_disc = match el.kind {
                SysmlElementKind::Concern
                | SysmlElementKind::Case
                | SysmlElementKind::UseCase
                | SysmlElementKind::VerificationCase => VariationDiscipline::Requirements,
                SysmlElementKind::Attribute | SysmlElementKind::Calc | SysmlElementKind::Enum => {
                    VariationDiscipline::Parameters
                }
                _ => VariationDiscipline::Architecture,
            };
            let (min_select, max_select) = self.group_cardinality(&id);
            let discipline = self.infer_discipline(&id, default_disc);
            self.push_point(VariationPoint {
                id: id.clone(),
                qualified_name: id.as_str().to_string(),
                name: el.name.clone(),
                owner_context: owner_context_of(&id),
                discipline,
                is_definition: el.is_def,
                type_name: el.type_ref.as_ref().map(|d| d.short_name().to_string()),
                min_select,
                max_select,
                variants,
                doc: el.doc.clone(),
                span: el.span.clone(),
            });
        }
    }

    fn append_generic_variants(&self, parent_id: &ElementId, out: &mut Vec<VariantOption>) {
        let prefix = format!("{}::", parent_id.as_str());
        for (id, mods) in &self.graph.element_modifiers {
            if !mods.is_variant {
                continue;
            }
            let raw = id.as_str();
            let Some(rest) = raw.strip_prefix(&prefix) else {
                continue;
            };
            if rest.contains("::") {
                continue;
            }
            if out.iter().any(|v| v.id == *id || v.name == rest) {
                continue;
            }
            if let Some(el) = self.graph.generic_elements.get(id) {
                let mut attrs = BTreeMap::new();
                if let Some(ref val) = mods.value_expr {
                    attrs.insert("value".to_string(), clean_value_token(val));
                }
                out.push(VariantOption {
                    id: id.clone(),
                    name: el.name.clone(),
                    type_name: el.type_ref.as_ref().map(|d| d.short_name().to_string()),
                    value_expr: mods.value_expr.clone(),
                    doc: el.doc.clone(),
                    attributes: attrs,
                    safety_level: self.safety_label(id),
                    span: el.span.clone(),
                });
            }
        }
    }

    fn variant_from_part(&self, part: &PartUsage) -> VariantOption {
        let mut attrs = BTreeMap::new();
        // Pull default attributes from type definition first, then override with usage attributes.
        if let Some(ref td) = part.type_def {
            if let Some(def) = self.graph.resolve_part_def(td) {
                for a in &def.attribute_usages {
                    if let Some(ref v) = a.value_expr {
                        attrs.insert(a.name.clone(), clean_value_token(v));
                    }
                }
            }
        }
        for a in &part.attributes {
            if let Some(ref v) = a.value_expr {
                attrs.insert(a.name.clone(), clean_value_token(v));
            }
        }
        let doc = self
            .graph
            .generic_elements
            .get(&part.id)
            .and_then(|e| e.doc.clone())
            .or_else(|| {
                part.type_def
                    .as_ref()
                    .and_then(|d| self.graph.generic_elements.get(d))
                    .and_then(|e| e.doc.clone())
            });
        VariantOption {
            id: part.id.clone(),
            name: part.name.clone(),
            type_name: part.type_def.as_ref().map(|d| d.short_name().to_string()),
            value_expr: self
                .graph
                .element_modifiers
                .get(&part.id)
                .and_then(|m| m.value_expr.clone()),
            doc,
            attributes: attrs,
            safety_level: self
                .safety_label(&part.id)
                .or_else(|| part.type_def.as_ref().and_then(|td| self.safety_label(td))),
            span: part.span.clone(),
        }
    }

    fn dedup_and_enrich_points(&mut self) {
        // Stable deterministic ordering by discipline, then name.
        self.points.sort_by(|a, b| {
            a.discipline
                .cmp(&b.discipline)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.qualified_name.cmp(&b.qualified_name))
        });
    }
}

fn owner_context_of(id: &ElementId) -> String {
    let raw = id.as_str();
    match raw.rsplit_once("::") {
        Some((parent, _)) => parent.to_string(),
        None => "Workspace".to_string(),
    }
}

fn extract_constraints(
    graph: &DefinitionGraph,
    points: &[VariationPoint],
) -> Vec<VariabilityConstraint> {
    let mut out = Vec::new();
    let mut idx = 0usize;

    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        match tail {
            "Requires" => {
                idx += 1;
                if let Some(c) = build_requires_constraint(ann, points, idx) {
                    out.push(c);
                }
            }
            "Excludes" => {
                idx += 1;
                if let Some(c) = build_excludes_constraint(ann, points, idx) {
                    out.push(c);
                }
            }
            _ => {}
        }
    }

    for def in graph.part_defs.values() {
        for feat in &def.owned_features {
            if let Some((cname, expr)) = parse_assert_constraint_feature(feat) {
                if expr_mentions_variability(&expr, points) {
                    idx += 1;
                    out.push(VariabilityConstraint {
                        id: format!("vc_{idx}"),
                        name: cname,
                        kind: VariabilityConstraintKind::AssertExpression,
                        expression: expr,
                        source_element: def.id.clone(),
                        file: def.span.file.clone(),
                        rationale: None,
                        span: def.span.clone(),
                    });
                }
            }
        }
    }

    for part in graph.top_level_parts.values() {
        for feat in &part.owned_features {
            if let Some((cname, expr)) = parse_assert_constraint_feature(feat) {
                if expr_mentions_variability(&expr, points) {
                    idx += 1;
                    out.push(VariabilityConstraint {
                        id: format!("vc_{idx}"),
                        name: cname,
                        kind: VariabilityConstraintKind::AssertExpression,
                        expression: expr,
                        source_element: part.id.clone(),
                        file: part.span.file.clone(),
                        rationale: None,
                        span: part.span.clone(),
                    });
                }
            }
        }
    }

    out
}

fn build_requires_constraint(
    ann: &MetadataAnnotation,
    points: &[VariationPoint],
    idx: usize,
) -> Option<VariabilityConstraint> {
    let (default_p, default_v) = infer_target_point_variant(&ann.target, points);
    let when_p = ann
        .properties
        .get("whenPoint")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())
        .or(default_p)?;
    let when_v = ann
        .properties
        .get("whenVariant")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())
        .or(default_v)?;
    let req_p = ann
        .properties
        .get("requirePoint")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())?;
    let req_v = ann
        .properties
        .get("requireVariant")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())?;
    let rationale = ann
        .properties
        .get("rationale")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty());

    Some(VariabilityConstraint {
        id: format!("vc_{idx}"),
        name: format!("Requires({when_p}={when_v} => {req_p}={req_v})"),
        kind: VariabilityConstraintKind::Requires,
        expression: format!("{when_p} == {when_v} implies {req_p} == {req_v}"),
        source_element: ann.target.clone(),
        file: ann.span.file.clone(),
        rationale,
        span: ann.span.clone(),
    })
}

fn build_excludes_constraint(
    ann: &MetadataAnnotation,
    points: &[VariationPoint],
    idx: usize,
) -> Option<VariabilityConstraint> {
    let (default_p, default_v) = infer_target_point_variant(&ann.target, points);
    let pa = ann
        .properties
        .get("pointA")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())
        .or(default_p)?;
    let va = ann
        .properties
        .get("variantA")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())
        .or(default_v)?;
    let pb = ann
        .properties
        .get("pointB")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())?;
    let vb = ann
        .properties
        .get("variantB")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty())?;
    let rationale = ann
        .properties
        .get("rationale")
        .map(|s| clean_value_token(s))
        .filter(|s| !s.is_empty());

    Some(VariabilityConstraint {
        id: format!("vc_{idx}"),
        name: format!("Excludes({pa}={va}, {pb}={vb})"),
        kind: VariabilityConstraintKind::Excludes,
        expression: format!("not ({pa} == {va} and {pb} == {vb})"),
        source_element: ann.target.clone(),
        file: ann.span.file.clone(),
        rationale,
        span: ann.span.clone(),
    })
}

fn infer_target_point_variant(
    target: &ElementId,
    points: &[VariationPoint],
) -> (Option<String>, Option<String>) {
    let raw = target.as_str();
    if let Some((parent, child)) = raw.rsplit_once("::") {
        if let Some(p) = points.iter().find(|p| {
            p.qualified_name == parent || p.name == parent.rsplit("::").next().unwrap_or(parent)
        }) {
            return (Some(p.name.clone()), Some(child.to_string()));
        }
    }
    (None, None)
}

fn parse_assert_constraint_feature(feat: &str) -> Option<(String, String)> {
    let trimmed = feat.trim();
    let rest = trimmed.strip_prefix("assert constraint")?.trim();
    let (brace_open, brace_close) = (rest.find('{')?, rest.rfind('}')?);
    if brace_close <= brace_open {
        return None;
    }
    let name_part = rest[..brace_open].trim();
    let body = rest[brace_open + 1..brace_close].trim();
    if body.is_empty() {
        return None;
    }
    let cname = if name_part.is_empty() {
        "unnamed_assert".to_string()
    } else {
        name_part.to_string()
    };
    Some((cname, body.to_string()))
}

fn expr_mentions_variability(expr: &str, points: &[VariationPoint]) -> bool {
    if points.is_empty() {
        return false;
    }
    let tokens: BTreeSet<String> = expr
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    points
        .iter()
        .any(|p| tokens.contains(&p.name) || p.variants.iter().any(|v| tokens.contains(&v.name)))
}

fn extract_named_configurations(
    graph: &DefinitionGraph,
    points: &[VariationPoint],
) -> Vec<NamedConfiguration> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut configs = Vec::new();
    let point_by_name: BTreeMap<String, &VariationPoint> =
        points.iter().map(|p| (p.name.clone(), p)).collect();

    for part in graph.top_level_parts.values() {
        let is_var = graph
            .element_modifiers
            .get(&part.id)
            .is_some_and(|m| m.is_variation || m.is_variant);
        if is_var {
            continue;
        }
        let mut selections = BTreeMap::new();

        // 1. Nested part redefinitions or matches: `part :>> powertrain : ElectricDrive;` or `part :>> powertrain = electricDrive;`
        for nested in &part.nested_parts {
            let candidate_key = match &nested.origin {
                FeatureOrigin::Redefined(orig) => orig.short_name(),
                FeatureOrigin::Subsetted(orig) => orig.short_name(),
                _ => nested.name.as_str(),
            };
            if let Some(point) = point_by_name
                .get(candidate_key)
                .or_else(|| point_by_name.get(&nested.name))
            {
                if let Some(matched) = match_variant_from_nested(graph, nested, point) {
                    selections.insert(point.name.clone(), matched);
                }
            }
        }

        // 2. Attribute redefinitions / values (`attribute :>> driveMode = "Eco";` or `driveMode = ...`)
        for attr in &part.attributes {
            let candidate_key = match &attr.origin {
                FeatureOrigin::Redefined(orig) => orig.short_name(),
                FeatureOrigin::Subsetted(orig) => orig.short_name(),
                _ => attr.name.as_str(),
            };
            if let Some(point) = point_by_name
                .get(candidate_key)
                .or_else(|| point_by_name.get(&attr.name))
            {
                if let Some(ref val) = attr.value_expr {
                    let cleaned = clean_value_token(val);
                    if let Some(matched) = match_variant_name(&cleaned, point) {
                        selections.insert(point.name.clone(), matched);
                    }
                }
            }
        }

        // 3. Raw owned features like `:>> powertrain = electricDrive` or `powertrain = ...`
        for feat in &part.owned_features {
            if let Some((lhs, rhs)) = parse_redef_assignment(feat) {
                if let Some(point) = point_by_name.get(lhs) {
                    if let Some(matched) = match_variant_name(rhs, point) {
                        selections.entry(point.name.clone()).or_insert(matched);
                    }
                }
            }
        }

        if !selections.is_empty() {
            configs.push(NamedConfiguration {
                id: part.id.clone(),
                name: part.name.clone(),
                base_def: part.type_def.as_ref().map(|d| d.short_name().to_string()),
                doc: graph
                    .generic_elements
                    .get(&part.id)
                    .and_then(|e| e.doc.clone()),
                selections,
                span: part.span.clone(),
            });
        }
    }

    configs
}

fn match_variant_from_nested(
    graph: &DefinitionGraph,
    nested: &PartUsage,
    point: &VariationPoint,
) -> Option<String> {
    if let Some(ref td) = nested.type_def {
        let short_td = td.short_name();
        if let Some(v) = point
            .variants
            .iter()
            .find(|v| v.name == short_td || v.type_name.as_deref() == Some(short_td))
        {
            return Some(v.name.clone());
        }
    }
    if let Some(val) = graph
        .element_modifiers
        .get(&nested.id)
        .and_then(|m| m.value_expr.as_ref())
    {
        let cleaned = clean_value_token(val);
        if let Some(m) = match_variant_name(&cleaned, point) {
            return Some(m);
        }
    }
    match_variant_name(&nested.name, point)
}

fn match_variant_name(raw: &str, point: &VariationPoint) -> Option<String> {
    let tail = raw
        .trim()
        .trim_matches('"')
        .rsplit(['.', ':'])
        .next()
        .unwrap_or(raw)
        .trim();
    point
        .variants
        .iter()
        .find(|v| {
            v.name.eq_ignore_ascii_case(tail)
                || v.type_name
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(tail))
        })
        .map(|v| v.name.clone())
}

fn parse_redef_assignment(raw: &str) -> Option<(&str, &str)> {
    let (lhs_raw, rhs_raw) = raw.split_once('=')?;
    let lhs = lhs_raw
        .trim()
        .rsplit([' ', ':'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let rhs = rhs_raw
        .trim()
        .trim_end_matches(';')
        .trim()
        .trim_matches('"');
    if rhs.is_empty() {
        None
    } else {
        Some((lhs, rhs))
    }
}

// ---------------------------------------------------------------------------
// Tri-Valued Variability Constraint Evaluator & Backtracking CSP/SAT Solver
// ---------------------------------------------------------------------------

/// Evaluates the active configuration and identifies every incompatible variant choice.
pub fn evaluate_configuration(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> ConfigurationEvalResult {
    let norm = normalize_selections(model, selections);
    let mut outcomes = Vec::with_capacity(model.constraints.len());
    let mut direct_violated = Vec::new();

    for c in &model.constraints {
        let status = eval_constraint_tristate(&c.expression, model, &norm);
        if status == ConstraintEvalStatus::Violated {
            direct_violated.push(c.name.clone());
        }
        outcomes.push(ConstraintEvalOutcome {
            id: c.id.clone(),
            name: c.name.clone(),
            kind: c.kind,
            expression: c.expression.clone(),
            status,
            rationale: c.rationale.clone(),
        });
    }

    let witness_opt = if direct_violated.is_empty() {
        find_valid_completion(model, &norm)
    } else {
        None
    };

    let is_consistent = direct_violated.is_empty() && witness_opt.is_some();
    let is_complete = model
        .points
        .iter()
        .filter(|p| p.min_select > 0 && !p.variants.is_empty())
        .all(|p| norm.contains_key(&p.name));

    let mut blocked_choices = Vec::new();
    for point in &model.points {
        for variant in &point.variants {
            if norm.get(&point.name) == Some(&variant.name) {
                continue;
            }
            let mut trial = norm.clone();
            trial.insert(point.name.clone(), variant.name.clone());

            let mut reasons = Vec::new();
            let mut conflicting = Vec::new();
            for c in &model.constraints {
                if eval_constraint_tristate(&c.expression, model, &trial)
                    == ConstraintEvalStatus::Violated
                {
                    conflicting.push(c.name.clone());
                    let msg = if let Some(ref rat) = c.rationale {
                        format!("{}: {rat}", c.name)
                    } else {
                        c.expression.clone()
                    };
                    reasons.push(msg);
                }
            }
            if conflicting.is_empty() && find_valid_completion(model, &trial).is_none() {
                reasons.push(format!(
                    "Selecting `{}` renders the remaining variation points unsatisfiable",
                    variant.name
                ));
                conflicting.push("CSP/SAT joint unsatisfiability".to_string());
            }
            if !reasons.is_empty() {
                blocked_choices.push(BlockedChoice {
                    point_name: point.name.clone(),
                    variant_name: variant.name.clone(),
                    reasons,
                    conflicting_constraints: conflicting,
                });
            }
        }
    }

    let unsat_core = if !direct_violated.is_empty() {
        direct_violated
    } else if !is_consistent {
        vec!["No valid global completion satisfies all constraints simultaneously.".to_string()]
    } else {
        Vec::new()
    };

    ConfigurationEvalResult {
        is_consistent,
        is_complete,
        outcomes,
        blocked_choices,
        witness_completion: witness_opt.unwrap_or_default(),
        unsat_core,
    }
}

/// Completes partial selections into a valid configuration using the CSP/SAT solver.
pub fn autocomplete_configuration(
    model: &VariabilityModel,
    partial: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let norm = normalize_selections(model, partial);
    find_valid_completion(model, &norm)
}

fn normalize_selections(
    model: &VariabilityModel,
    raw: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut norm = BTreeMap::new();
    for (k, v) in raw {
        let trimmed_v = clean_value_token(v);
        if trimmed_v.is_empty() {
            continue;
        }
        if let Some(point) = model.points.iter().find(|p| {
            p.name == *k || p.qualified_name == *k || k.rsplit("::").next() == Some(p.name.as_str())
        }) {
            let matched = match_variant_name(&trimmed_v, point).unwrap_or(trimmed_v);
            norm.insert(point.name.clone(), matched);
        }
    }
    norm
}

fn find_valid_completion(
    model: &VariabilityModel,
    fixed: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut current = fixed.clone();
    // Immediate consistency check
    if any_constraint_violated(model, &current) {
        return None;
    }
    let mut unassigned: Vec<&VariationPoint> = model
        .points
        .iter()
        .filter(|p| !p.variants.is_empty() && !current.contains_key(&p.name))
        .collect();
    // Minimum Remaining Values heuristic for fast CSP pruning
    unassigned.sort_by_key(|p| p.variants.len());
    backtrack_csp(model, &unassigned, 0, &mut current)
}

fn backtrack_csp(
    model: &VariabilityModel,
    vars: &[&VariationPoint],
    idx: usize,
    current: &mut BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    if idx >= vars.len() {
        let all_sat = model.constraints.iter().all(|c| {
            eval_constraint_tristate(&c.expression, model, current)
                != ConstraintEvalStatus::Violated
        });
        return if all_sat { Some(current.clone()) } else { None };
    }
    let vp = vars[idx];
    for variant in &vp.variants {
        current.insert(vp.name.clone(), variant.name.clone());
        if !any_constraint_violated(model, current) {
            if let Some(found) = backtrack_csp(model, vars, idx + 1, current) {
                return Some(found);
            }
        }
        current.remove(&vp.name);
    }
    None
}

fn any_constraint_violated(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> bool {
    model.constraints.iter().any(|c| {
        eval_constraint_tristate(&c.expression, model, selections) == ConstraintEvalStatus::Violated
    })
}

#[derive(Clone, Debug, PartialEq)]
enum ExprVal {
    Bool(Option<bool>),
    Num(Option<f64>),
    Str(Option<String>),
}

impl ExprVal {
    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => *b,
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    LParen,
    RParen,
    And,
    Or,
    Xor,
    Implies,
    Iff,
    Not,
    Eq,
    Ne,
    Le,
    Ge,
    Lt,
    Gt,
    Plus,
    Minus,
    Mul,
    Div,
    Bool(bool),
    Num(f64),
    Str(String),
    Ident(String),
}

fn tokenize_expr(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Mul);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Div);
                i += 1;
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ne);
                    i += 2;
                } else {
                    tokens.push(Token::Not);
                    i += 1;
                }
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Eq);
                    i += 2;
                } else if i + 1 < chars.len() && chars[i + 1] == '>' {
                    tokens.push(Token::Implies);
                    i += 2;
                } else {
                    tokens.push(Token::Eq);
                    i += 1;
                }
            }
            '<' => {
                if i + 2 < chars.len() && chars[i + 1] == '=' && chars[i + 2] == '>' {
                    tokens.push(Token::Iff);
                    i += 3;
                } else if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Le);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                tokens.push(Token::And);
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                tokens.push(Token::Or);
                i += 2;
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != quote {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                tokens.push(Token::Str(s));
                if i < chars.len() {
                    i += 1;
                }
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                if let Ok(v) = num_str.parse::<f64>() {
                    tokens.push(Token::Num(v));
                }
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | ':'))
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.to_ascii_lowercase().as_str() {
                    "and" => tokens.push(Token::And),
                    "or" => tokens.push(Token::Or),
                    "xor" => tokens.push(Token::Xor),
                    "implies" => tokens.push(Token::Implies),
                    "iff" => tokens.push(Token::Iff),
                    "not" => tokens.push(Token::Not),
                    "true" => tokens.push(Token::Bool(true)),
                    "false" => tokens.push(Token::Bool(false)),
                    _ => tokens.push(Token::Ident(word)),
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    tokens
}

pub(crate) fn eval_constraint_tristate(
    expr: &str,
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> ConstraintEvalStatus {
    let tokens = tokenize_expr(expr);
    if tokens.is_empty() {
        return ConstraintEvalStatus::Undecided;
    }
    let mut parser = ExprParser {
        tokens: &tokens,
        pos: 0,
        model,
        selections,
    };
    match parser.parse_iff().as_bool() {
        Some(true) => ConstraintEvalStatus::Satisfied,
        Some(false) => ConstraintEvalStatus::Violated,
        None => ConstraintEvalStatus::Undecided,
    }
}

struct ExprParser<'a> {
    tokens: &'a [Token],
    pos: usize,
    model: &'a VariabilityModel,
    selections: &'a BTreeMap<String, String>,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_iff(&mut self) -> ExprVal {
        let mut lhs = self.parse_implies();
        while matches!(self.peek(), Some(Token::Iff)) {
            self.next();
            let rhs = self.parse_implies();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(a), Some(b)) => Some(a == b),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_implies(&mut self) -> ExprVal {
        let lhs = self.parse_or();
        if matches!(self.peek(), Some(Token::Implies)) {
            self.next();
            let rhs = self.parse_implies();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(false), _) => Some(true),
                (_, Some(true)) => Some(true),
                (Some(true), Some(false)) => Some(false),
                _ => None,
            };
            return ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_or(&mut self) -> ExprVal {
        let mut lhs = self.parse_xor();
        while matches!(self.peek(), Some(Token::Or)) {
            self.next();
            let rhs = self.parse_xor();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_xor(&mut self) -> ExprVal {
        let mut lhs = self.parse_and();
        while matches!(self.peek(), Some(Token::Xor)) {
            self.next();
            let rhs = self.parse_and();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(a), Some(b)) => Some(a ^ b),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_and(&mut self) -> ExprVal {
        let mut lhs = self.parse_not();
        while matches!(self.peek(), Some(Token::And)) {
            self.next();
            let rhs = self.parse_not();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_not(&mut self) -> ExprVal {
        if matches!(self.peek(), Some(Token::Not)) {
            self.next();
            let inner = self.parse_not();
            return ExprVal::Bool(inner.as_bool().map(|b| !b));
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> ExprVal {
        let lhs = self.parse_add();
        let Some(op) = self.peek().cloned() else {
            return lhs;
        };
        if matches!(
            op,
            Token::Eq | Token::Ne | Token::Le | Token::Ge | Token::Lt | Token::Gt
        ) {
            self.next();
            let rhs = self.parse_add();
            return ExprVal::Bool(compare_vals(&lhs, &rhs, &op));
        }
        lhs
    }

    fn parse_add(&mut self) -> ExprVal {
        let mut lhs = self.parse_mul();
        while let Some(op @ (Token::Plus | Token::Minus)) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_mul();
            lhs = match (to_f64(&lhs), to_f64(&rhs)) {
                (Some(a), Some(b)) => ExprVal::Num(Some(match op {
                    Token::Plus => a + b,
                    _ => a - b,
                })),
                _ => ExprVal::Num(None),
            };
        }
        lhs
    }

    fn parse_mul(&mut self) -> ExprVal {
        let mut lhs = self.parse_atom();
        while let Some(op @ (Token::Mul | Token::Div)) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_atom();
            lhs = match (to_f64(&lhs), to_f64(&rhs)) {
                (Some(a), Some(b)) => ExprVal::Num(match op {
                    Token::Mul => Some(a * b),
                    _ if b.abs() > f64::EPSILON => Some(a / b),
                    _ => None,
                }),
                _ => ExprVal::Num(None),
            };
        }
        lhs
    }

    fn parse_atom(&mut self) -> ExprVal {
        let Some(tok) = self.next().cloned() else {
            return ExprVal::Bool(None);
        };
        match tok {
            Token::LParen => {
                let inner = self.parse_iff();
                if matches!(self.peek(), Some(Token::RParen)) {
                    self.next();
                }
                inner
            }
            Token::Bool(b) => ExprVal::Bool(Some(b)),
            Token::Num(n) => ExprVal::Num(Some(n)),
            Token::Str(s) => ExprVal::Str(Some(s)),
            Token::Ident(ident) => self.resolve_ident(&ident),
            _ => ExprVal::Bool(None),
        }
    }

    fn resolve_ident(&self, ident: &str) -> ExprVal {
        let tail = ident.rsplit(['.', ':']).next().unwrap_or(ident);
        // 1. Direct variation point reference (`powertrain` or `Vehicle::powertrain`)
        if let Some(point) = self.model.points.iter().find(|p| {
            p.name.eq_ignore_ascii_case(ident)
                || p.name.eq_ignore_ascii_case(tail)
                || p.qualified_name.eq_ignore_ascii_case(ident)
        }) {
            return match self.selections.get(&point.name) {
                Some(sel) => {
                    // Check if the variant has a numeric value expression / literal
                    if let Ok(n) = sel.parse::<f64>() {
                        ExprVal::Num(Some(n))
                    } else if sel.eq_ignore_ascii_case("true") {
                        ExprVal::Bool(Some(true))
                    } else if sel.eq_ignore_ascii_case("false") {
                        ExprVal::Bool(Some(false))
                    } else {
                        ExprVal::Str(Some(sel.clone()))
                    }
                }
                None => ExprVal::Str(None),
            };
        }

        // 2. Dotted attribute on a variation point (`powertrain.massKg` or `energyStorage.capacityKwh`)
        if let Some((p_part, attr_part)) = ident.rsplit_once(['.', ':']) {
            let p_short = p_part.rsplit(['.', ':']).next().unwrap_or(p_part);
            if let Some(point) = self
                .model
                .points
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(p_short))
            {
                if let Some(variant_ref) = point
                    .variants
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(attr_part))
                {
                    return ExprVal::Str(Some(variant_ref.name.clone()));
                }
                let Some(sel_name) = self.selections.get(&point.name) else {
                    return ExprVal::Num(None);
                };
                if let Some(variant) = point.variants.iter().find(|v| &v.name == sel_name) {
                    if let Some(raw_attr) = variant.attributes.get(attr_part) {
                        if let Ok(n) = raw_attr.parse::<f64>() {
                            return ExprVal::Num(Some(n));
                        }
                        if raw_attr.eq_ignore_ascii_case("true") {
                            return ExprVal::Bool(Some(true));
                        }
                        if raw_attr.eq_ignore_ascii_case("false") {
                            return ExprVal::Bool(Some(false));
                        }
                        return ExprVal::Str(Some(raw_attr.clone()));
                    }
                }
                return ExprVal::Num(None);
            }
        }

        // 3. Variant literal identifier (`electricDrive`, `fuelTank`, `ElectricDrive`, ...)
        ExprVal::Str(Some(tail.to_string()))
    }
}

fn to_f64(val: &ExprVal) -> Option<f64> {
    match val {
        ExprVal::Num(n) => *n,
        ExprVal::Str(Some(s)) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn compare_vals(lhs: &ExprVal, rhs: &ExprVal, op: &Token) -> Option<bool> {
    match op {
        Token::Eq | Token::Ne => {
            let eq_opt = match (lhs, rhs) {
                (ExprVal::Str(Some(a)), ExprVal::Str(Some(b))) => Some(a.eq_ignore_ascii_case(b)),
                (ExprVal::Bool(Some(a)), ExprVal::Bool(Some(b))) => Some(a == b),
                (ExprVal::Num(Some(a)), ExprVal::Num(Some(b))) => Some((*a - *b).abs() <= 1e-9),
                _ => match (to_f64(lhs), to_f64(rhs)) {
                    (Some(a), Some(b)) => Some((a - b).abs() <= 1e-9),
                    _ => None,
                },
            };
            eq_opt.map(|eq| if matches!(op, Token::Eq) { eq } else { !eq })
        }
        Token::Lt | Token::Le | Token::Gt | Token::Ge => {
            let (a, b) = (to_f64(lhs)?, to_f64(rhs)?);
            Some(match op {
                Token::Lt => a < b,
                Token::Le => a <= b,
                Token::Gt => a > b,
                Token::Ge => a >= b,
                _ => false,
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Native Z3 / sysmlv2-solve Verification Bridge
// ---------------------------------------------------------------------------

/// Verifies a configuration using `sysmlv2-solve` + Z3 (when installed on PATH)
/// over a synthesized SysML v2 constraint model, combined with our exact CSP/SAT check.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_configuration_with_z3(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> Z3VariabilityCheckResult {
    let csp = evaluate_configuration(model, selections);
    let synth_src = synthesize_variability_smt_sysml(model, selections);
    let mut files = BTreeMap::new();
    files.insert("_variability_z3.sysml".to_string(), synth_src);
    let smt = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), true);

    let smt_violated = smt.violated > 0;
    let sat_status = if !csp.is_consistent || smt_violated {
        "UNSAT".to_string()
    } else if smt.z3_available {
        "SAT (Z3 Verified)".to_string()
    } else {
        "SAT (CSP/Interval Verified)".to_string()
    };

    let mut unsat_reasons = csp.unsat_core.clone();
    if smt_violated {
        for c in &smt.constraints {
            if c.eval_status == "Violated"
                || c.smt_status
                    .as_deref()
                    .is_some_and(|s| s.contains("Violated"))
            {
                unsat_reasons.push(format!("SMT violated: {}", c.name));
            }
        }
    }

    Z3VariabilityCheckResult {
        z3_available: smt.z3_available,
        engine: if smt.z3_available {
            smt.engine.clone()
        } else {
            "Embedded Backtracking CSP/SAT + sysmlv2-solve Interval".to_string()
        },
        z3_version: smt.z3_version.clone(),
        sat_status,
        witness: csp.witness_completion,
        unsat_reasons,
        smt_report: Some(smt),
    }
}

/// Synthesizes a valid SysML v2 constraint package encoding discrete variation points
/// as `Integer` domain indices (`1..=N`) for `sysmlv2-solve` and Z3.
#[cfg(not(target_arch = "wasm32"))]
fn synthesize_variability_smt_sysml(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, selections);
    let mut out = String::from(
        "package _VariabilityZ3Check {\n    private import ScalarValues::*;\n    part def ConfigSpace {\n",
    );
    let mut point_index_map: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for p in &model.points {
        if p.variants.is_empty() {
            continue;
        }
        let mut idx_map = BTreeMap::new();
        for (idx, v) in p.variants.iter().enumerate() {
            idx_map.insert(v.name.to_ascii_lowercase(), idx + 1);
        }
        if let Some(sel) = norm.get(&p.name) {
            if let Some(idx) = idx_map.get(&sel.to_ascii_lowercase()) {
                out.push_str(&format!(
                    "        attribute {} : Integer = {};\n",
                    p.name, idx
                ));
            }
        } else {
            out.push_str(&format!("        attribute {} : Integer;\n", p.name));
            out.push_str(&format!(
                "        assert constraint domain_{} {{ {} >= 1 and {} <= {} }}\n",
                p.name,
                p.name,
                p.name,
                p.variants.len()
            ));
        }
        point_index_map.insert(p.name.clone(), idx_map);
    }

    for (idx, c) in model.constraints.iter().enumerate() {
        if let Some(translated) = translate_constraint_to_sysml_int(&c.expression, &point_index_map)
        {
            out.push_str(&format!(
                "        assert constraint vc_{}_{} {{ {} }}\n",
                idx + 1,
                sanitize_ident(&c.name),
                translated
            ));
        }
    }
    out.push_str("    }\n}\n");
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn translate_constraint_to_sysml_int(
    expr: &str,
    map: &BTreeMap<String, BTreeMap<String, usize>>,
) -> Option<String> {
    let tokens = tokenize_expr(expr);
    let mut parts = Vec::with_capacity(tokens.len());
    let mut i = 0usize;
    while i < tokens.len() {
        // Detect `<point> == <variant>` or `<point> != <variant>` and replace variant with its index.
        if i + 2 < tokens.len() {
            if let (Token::Ident(lhs), op @ (Token::Eq | Token::Ne), Token::Ident(rhs)) =
                (&tokens[i], &tokens[i + 1], &tokens[i + 2])
            {
                let p_short = lhs.rsplit(['.', ':']).next().unwrap_or(lhs);
                let v_short = rhs.rsplit(['.', ':']).next().unwrap_or(rhs);
                if let Some(vmap) = map.get(p_short) {
                    if let Some(&v_idx) = vmap.get(&v_short.to_ascii_lowercase()) {
                        let op_str = if matches!(op, Token::Eq) { "==" } else { "!=" };
                        parts.push(format!("{p_short} {op_str} {v_idx}"));
                        i += 3;
                        continue;
                    }
                }
            }
        }
        let s = match &tokens[i] {
            Token::LParen => "(".to_string(),
            Token::RParen => ")".to_string(),
            Token::And => "and".to_string(),
            Token::Or => "or".to_string(),
            Token::Xor => "xor".to_string(),
            Token::Implies => "implies".to_string(),
            Token::Iff => "==".to_string(),
            Token::Not => "not".to_string(),
            Token::Eq => "==".to_string(),
            Token::Ne => "!=".to_string(),
            Token::Le => "<=".to_string(),
            Token::Ge => ">=".to_string(),
            Token::Lt => "<".to_string(),
            Token::Gt => ">".to_string(),
            Token::Plus => "+".to_string(),
            Token::Minus => "-".to_string(),
            Token::Mul => "*".to_string(),
            Token::Div => "/".to_string(),
            Token::Bool(b) => b.to_string(),
            Token::Num(n) => n.to_string(),
            Token::Str(_) => return None,
            Token::Ident(id) => {
                if id.contains('.') {
                    return None;
                }
                id.clone()
            }
        };
        parts.push(s);
        i += 1;
    }
    Some(parts.join(" "))
}

#[cfg(not(target_arch = "wasm32"))]
fn sanitize_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

// ---------------------------------------------------------------------------
// Materialization & Exports
// ---------------------------------------------------------------------------

/// Generates a clean SysML v2 specialization/configuration block from the chosen variants.
pub fn materialize_configuration_sysml(
    model: &VariabilityModel,
    config_name: &str,
    base_part_def: &str,
    selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, selections);
    let safe_name = config_name.trim();
    let base_clause = if base_part_def.trim().is_empty() {
        String::new()
    } else {
        format!(" : {}", base_part_def.trim())
    };
    let mut out = format!(
        "    part {safe_name}{base_clause} {{\n        doc /* Materialized MBPLE Product Configuration */\n"
    );
    for point in &model.points {
        let Some(chosen) = norm.get(&point.name) else {
            continue;
        };
        let variant = point.variants.iter().find(|v| v.name == *chosen);
        match point.discipline {
            VariationDiscipline::Parameters => {
                let rhs = match point.type_name.as_deref() {
                    Some(ty)
                        if !ty.eq_ignore_ascii_case("String")
                            && !ty.eq_ignore_ascii_case("Real")
                            && !ty.eq_ignore_ascii_case("Integer")
                            && !ty.eq_ignore_ascii_case("Boolean") =>
                    {
                        format!("{ty}::{chosen}")
                    }
                    _ => format!("\"{chosen}\""),
                };
                out.push_str(&format!(
                    "        attribute :>> {} = {};\n",
                    point.name, rhs
                ));
            }
            VariationDiscipline::Requirements => {
                out.push_str(&format!(
                    "        // Selected requirement variant: {} -> {}\n",
                    point.name, chosen
                ));
            }
            VariationDiscipline::Behavior => {
                out.push_str(&format!(
                    "        // Selected behavioral variant: {} -> {}\n",
                    point.name, chosen
                ));
            }
            VariationDiscipline::Architecture | VariationDiscipline::SafetyCyber => {
                if let Some(v) = variant {
                    if let Some(ref td) = v.type_name {
                        out.push_str(&format!("        part :>> {} : {};\n", point.name, td));
                    } else {
                        out.push_str(&format!(
                            "        part {}_variant = {};\n",
                            point.name, v.name
                        ));
                    }
                } else {
                    out.push_str(&format!(
                        "        // Variant selection: {} -> {}\n",
                        point.name, chosen
                    ));
                }
            }
        }
    }
    out.push_str("    }");
    out
}

/// Formats the MBPLE configuration matrix as RFC 4180 CSV.
pub fn format_variability_csv(
    model: &VariabilityModel,
    eval: &ConfigurationEvalResult,
    active_selections: &BTreeMap<String, String>,
) -> String {
    let mut out =
        String::from("Discipline,VariationPoint,Variant,ActiveSelected,Status,BlockedReason");
    for cfg in &model.configurations {
        out.push(',');
        out.push_str(&csv_escape(&cfg.name));
    }
    out.push('\n');

    let norm = normalize_selections(model, active_selections);
    for point in &model.points {
        for variant in &point.variants {
            let active = norm.get(&point.name) == Some(&variant.name);
            let blocked = eval
                .blocked_choices
                .iter()
                .find(|b| b.point_name == point.name && b.variant_name == variant.name);
            let status = if active {
                "Selected"
            } else if blocked.is_some() {
                "Blocked"
            } else {
                "Available"
            };
            let reason = blocked.map(|b| b.reasons.join("; ")).unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{}",
                csv_escape(point.discipline.label()),
                csv_escape(&point.name),
                csv_escape(&variant.name),
                if active { "true" } else { "false" },
                status,
                csv_escape(&reason)
            ));
            for cfg in &model.configurations {
                let mark = if cfg.selections.get(&point.name) == Some(&variant.name) {
                    "X"
                } else {
                    ""
                };
                out.push(',');
                out.push_str(mark);
            }
            out.push('\n');
        }
    }
    out
}

/// Formats the MBPLE configuration matrix & constraint verdicts as GitHub-flavored Markdown.
pub fn format_variability_markdown(
    model: &VariabilityModel,
    eval: &ConfigurationEvalResult,
    active_selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, active_selections);
    let mut out = String::from(
        "### MBPLE Configuration Matrix\n\n| Discipline | Variation Point | Active Selection |",
    );
    for cfg in &model.configurations {
        out.push_str(&format!(" {} |", cfg.name.replace('|', "\\|")));
    }
    out.push_str(" Available / Blocked |\n|---|---|---|");
    for _ in &model.configurations {
        out.push_str("---|");
    }
    out.push_str("---|\n");

    for point in &model.points {
        let active = norm.get(&point.name).map_or("—", String::as_str);
        let opts: Vec<String> = point
            .variants
            .iter()
            .map(|v| {
                if eval
                    .blocked_choices
                    .iter()
                    .any(|b| b.point_name == point.name && b.variant_name == v.name)
                {
                    format!("~~{}~~", v.name)
                } else if Some(&v.name) == norm.get(&point.name) {
                    format!("**{}**", v.name)
                } else {
                    v.name.clone()
                }
            })
            .collect();
        out.push_str(&format!(
            "| {} | {} | {} |",
            point.discipline.label(),
            point.name.replace('|', "\\|"),
            active.replace('|', "\\|"),
        ));
        for cfg in &model.configurations {
            let val = cfg.selections.get(&point.name).map_or("—", String::as_str);
            out.push_str(&format!(" {} |", val.replace('|', "\\|")));
        }
        out.push_str(&format!(" {} |\n", opts.join(", ").replace('|', "\\|")));
    }

    if !eval.outcomes.is_empty() {
        out.push_str("\n### Inter-Variation Constraints\n\n| Constraint | Kind | Expression | Status |\n|---|---|---|---|\n");
        for o in &eval.outcomes {
            out.push_str(&format!(
                "| {} | {} | `{}` | {} |\n",
                o.name.replace('|', "\\|"),
                o.kind.label(),
                o.expression.replace('|', "\\|"),
                o.status.label()
            ));
        }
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

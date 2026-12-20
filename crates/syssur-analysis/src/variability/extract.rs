use super::*;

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

pub(crate) struct ExtractCtx<'a> {
    pub(super) graph: &'a DefinitionGraph,
    pub(super) points: Vec<VariationPoint>,
    pub(super) seen_ids: BTreeSet<String>,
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

pub(crate) fn owner_context_of(id: &ElementId) -> String {
    let raw = id.as_str();
    match raw.rsplit_once("::") {
        Some((parent, _)) => parent.to_string(),
        None => "Workspace".to_string(),
    }
}

pub(crate) fn extract_constraints(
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

pub(crate) fn build_requires_constraint(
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

pub(crate) fn build_excludes_constraint(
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

pub(crate) fn infer_target_point_variant(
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

pub(crate) fn parse_assert_constraint_feature(feat: &str) -> Option<(String, String)> {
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

pub(crate) fn expr_mentions_variability(expr: &str, points: &[VariationPoint]) -> bool {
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

pub(crate) fn extract_named_configurations(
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

pub(crate) fn match_variant_from_nested(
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

pub(crate) fn match_variant_name(raw: &str, point: &VariationPoint) -> Option<String> {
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

pub(crate) fn parse_redef_assignment(raw: &str) -> Option<(&str, &str)> {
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

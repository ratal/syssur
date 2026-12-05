//! RDF / Turtle (`.ttl`) and JSON-LD (`.jsonld`) semantic graph projection
//! for OSLC, knowledge-graph, and linked-data MBSE tooling.

use crate::interchange;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, PartUsage, RelationshipKind, SysmlElementKind,
};

const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const NS_XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const NS_DCTERMS: &str = "http://purl.org/dc/terms/";
const NS_OSLC: &str = "http://open-services.net/ns/core#";
const NS_OSLC_RM: &str = "http://open-services.net/ns/rm#";
const NS_SYSML: &str = "https://www.omg.org/spec/SysML/2.0/";
const NS_SYSSUR: &str = "https://syssur.local/ns#";

#[derive(Clone, Debug)]
enum RdfObject {
    Iri(String),
    Literal(String),
    Bool(bool),
}

#[derive(Clone, Debug)]
struct RdfResource {
    iri: String,
    types: Vec<String>,
    label: Option<String>,
    qualified_name: Option<String>,
    predicates: BTreeMap<String, Vec<RdfObject>>,
}

impl RdfResource {
    fn new(iri: String, primary_type: &str) -> Self {
        Self {
            iri,
            types: vec![primary_type.to_string()],
            label: None,
            qualified_name: None,
            predicates: BTreeMap::new(),
        }
    }

    fn add_type(&mut self, ty: &str) {
        if !self.types.iter().any(|t| t == ty) {
            self.types.push(ty.to_string());
        }
    }

    fn add_obj(&mut self, pred: &str, obj: RdfObject) {
        let entry = self.predicates.entry(pred.to_string()).or_default();
        let dup = entry.iter().any(|existing| match (existing, &obj) {
            (RdfObject::Iri(a), RdfObject::Iri(b)) => a == b,
            (RdfObject::Literal(a), RdfObject::Literal(b)) => a == b,
            (RdfObject::Bool(a), RdfObject::Bool(b)) => a == b,
            _ => false,
        });
        if !dup {
            entry.push(obj);
        }
    }
}

struct RdfProjector<'a> {
    graph: &'a DefinitionGraph,
    base_iri: Option<String>,
    resources: BTreeMap<String, RdfResource>,
    short_index: BTreeMap<String, Vec<ElementId>>,
}

impl<'a> RdfProjector<'a> {
    fn new(graph: &'a DefinitionGraph, base_iri: Option<&str>) -> Self {
        let mut short_index: BTreeMap<String, Vec<ElementId>> = BTreeMap::new();
        let all_ids = graph
            .packages
            .keys()
            .chain(graph.part_defs.keys())
            .chain(graph.port_defs.keys())
            .chain(graph.top_level_parts.keys())
            .chain(graph.actions.keys())
            .chain(graph.states.keys())
            .chain(graph.sequences.keys())
            .chain(graph.requirements.keys())
            .chain(graph.views.keys())
            .chain(graph.generic_elements.keys())
            .chain(graph.trade_studies.keys())
            .chain(graph.geometry_items.keys());

        for id in all_ids {
            short_index
                .entry(id.short_name().to_string())
                .or_default()
                .push(id.clone());
        }

        let cleaned_base = base_iri
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches('/').to_string());

        Self {
            graph,
            base_iri: cleaned_base,
            resources: BTreeMap::new(),
            short_index,
        }
    }

    fn iri_for_id(&self, id: &ElementId) -> String {
        let uuid = self
            .graph
            .element_uuids
            .get(id)
            .cloned()
            .unwrap_or_else(|| interchange::normative_element_uuid(id.as_str(), false, false));
        match &self.base_iri {
            Some(base) => format!("{base}/{uuid}"),
            None => format!("urn:uuid:{uuid}"),
        }
    }

    fn resolve_target_id(&self, raw: &str) -> Option<ElementId> {
        let trimmed = raw.trim().trim_start_matches('~').trim();
        if trimmed.is_empty() {
            return None;
        }
        let candidate = ElementId::new(trimmed);
        let resolved = self.graph.resolve_alias(&candidate);
        if self.has_element(&resolved) {
            return Some(resolved);
        }
        if self.has_element(&candidate) {
            return Some(candidate);
        }
        let short = trimmed.rsplit("::").next().unwrap_or(trimmed);
        self.short_index
            .get(short)
            .filter(|hits| hits.len() == 1)
            .map(|hits| hits[0].clone())
    }

    fn has_element(&self, id: &ElementId) -> bool {
        self.graph.packages.contains_key(id)
            || self.graph.part_defs.contains_key(id)
            || self.graph.port_defs.contains_key(id)
            || self.graph.top_level_parts.contains_key(id)
            || self.graph.actions.contains_key(id)
            || self.graph.states.contains_key(id)
            || self.graph.sequences.contains_key(id)
            || self.graph.requirements.contains_key(id)
            || self.graph.views.contains_key(id)
            || self.graph.generic_elements.contains_key(id)
            || self.graph.trade_studies.contains_key(id)
            || self.graph.geometry_items.contains_key(id)
    }

    fn resolve_iri_or_literal(&self, raw: &str) -> RdfObject {
        if let Some(id) = self.resolve_target_id(raw) {
            RdfObject::Iri(self.iri_for_id(&id))
        } else {
            RdfObject::Literal(raw.to_string())
        }
    }

    fn ensure_resource(&mut self, id: &ElementId, label: &str, primary_type: &str) -> &mut RdfResource {
        let iri = self.iri_for_id(id);
        let res = self
            .resources
            .entry(iri.clone())
            .or_insert_with(|| RdfResource::new(iri, primary_type));
        res.add_type(primary_type);
        if res.label.is_none() && !label.is_empty() {
            res.label = Some(label.to_string());
        }
        if res.qualified_name.is_none() {
            res.qualified_name = Some(id.as_str().to_string());
        }
        res
    }

    fn add_origin_triples(&mut self, subject_id: &ElementId, origin: &FeatureOrigin) {
        let subj_iri = self.iri_for_id(subject_id);
        let target_opt = match origin {
            FeatureOrigin::Owned => None,
            FeatureOrigin::Inherited(id) => Some(("sysml:inherits", id)),
            FeatureOrigin::Subsetted(id) => Some(("sysml:subsets", id)),
            FeatureOrigin::Redefined(id) => Some(("sysml:redefines", id)),
        };
        if let Some((pred, base_id)) = target_opt {
            let obj = self.resolve_iri_or_literal(base_id.as_str());
            if let Some(res) = self.resources.get_mut(&subj_iri) {
                res.add_obj(pred, obj);
            }
        }
    }

    fn project_part_usage(&mut self, part: &PartUsage, owner_id: Option<&ElementId>) {
        let iri = self.iri_for_id(&part.id);
        {
            let res = self.ensure_resource(&part.id, &part.name, "sysml:PartUsage");
            if let Some(m) = part.multiplicity {
                res.add_obj("sysml:multiplicity", RdfObject::Literal(m.to_string()));
            }
            for attr in &part.attributes {
                res.add_obj("sysml:attribute", RdfObject::Literal(attr.display_label()));
            }
            for port in &part.ports {
                res.add_obj("sysml:ownedPort", RdfObject::Literal(port.name.clone()));
            }
        }
        if let Some(ref td) = part.type_def {
            let obj = self.resolve_iri_or_literal(td.as_str());
            if let Some(res) = self.resources.get_mut(&iri) {
                res.add_obj("sysml:typedBy", obj);
            }
        }
        if let Some(owner) = owner_id {
            let owner_iri = self.iri_for_id(owner);
            if let Some(owner_res) = self.resources.get_mut(&owner_iri) {
                owner_res.add_obj("sysml:ownedPart", RdfObject::Iri(iri.clone()));
            }
            if let Some(res) = self.resources.get_mut(&iri) {
                res.add_obj("syssur:owner", RdfObject::Iri(owner_iri));
            }
        }
        self.add_origin_triples(&part.id, &part.origin);
        for nested in &part.nested_parts {
            self.project_part_usage(nested, Some(&part.id));
        }
    }

    fn project_all(mut self) -> Vec<RdfResource> {
        for pkg in self.graph.packages.values() {
            let imports: Vec<String> = pkg.imports.clone();
            let res = self.ensure_resource(&pkg.id, &pkg.name, "sysml:Package");
            res.add_obj("syssur:isLibrary", RdfObject::Bool(pkg.is_library));
            res.add_obj("syssur:isStandard", RdfObject::Bool(pkg.is_standard));
            for imp in imports {
                res.add_obj("sysml:imports", RdfObject::Literal(imp));
            }
        }

        for pd in self.graph.part_defs.values() {
            let specs = pd.specializes.clone();
            let attrs = pd.attributes.clone();
            let attr_usages = pd.attribute_usages.clone();
            let ports = pd.ports.clone();
            let parts = pd.parts.clone();
            {
                let res = self.ensure_resource(&pd.id, &pd.name, "sysml:PartDefinition");
                for a in &attrs {
                    res.add_obj("sysml:attribute", RdfObject::Literal(a.clone()));
                }
                for au in &attr_usages {
                    res.add_obj("sysml:attribute", RdfObject::Literal(au.display_label()));
                }
                for p in &ports {
                    res.add_obj("sysml:ownedPort", RdfObject::Literal(p.name.clone()));
                }
            }
            let pd_iri = self.iri_for_id(&pd.id);
            for sup in specs {
                let obj = self.resolve_iri_or_literal(sup.as_str());
                if let Some(res) = self.resources.get_mut(&pd_iri) {
                    res.add_obj("sysml:specializes", obj);
                }
            }
            for child in &parts {
                self.project_part_usage(child, Some(&pd.id));
            }
        }

        for port_def in self.graph.port_defs.values() {
            let res = self.ensure_resource(&port_def.id, &port_def.name, "sysml:PortDefinition");
            res.add_obj(
                "sysml:direction",
                RdfObject::Literal(format!("{:?}", port_def.direction)),
            );
            if let Some(ref item) = port_def.item_type {
                res.add_obj("sysml:itemType", RdfObject::Literal(item.clone()));
            }
        }

        for part in self.graph.top_level_parts.values() {
            self.project_part_usage(part, None);
        }

        for act in self.graph.actions.values() {
            let ty = if act.is_def {
                "sysml:ActionDefinition"
            } else {
                "sysml:ActionUsage"
            };
            let res = self.ensure_resource(&act.id, &act.name, ty);
            if let Some(ref doc) = act.doc {
                res.add_obj("dcterms:description", RdfObject::Literal(doc.clone()));
            }
            if let Some(ref td) = act.type_def {
                let obj = RdfObject::Literal(td.as_str().to_string());
                res.add_obj("sysml:typedBy", obj);
            }
        }

        for st in self.graph.states.values() {
            let ty = if st.is_def {
                "sysml:StateDefinition"
            } else {
                "sysml:StateUsage"
            };
            let res = self.ensure_resource(&st.id, &st.name, ty);
            if let Some(ref doc) = st.doc {
                res.add_obj("dcterms:description", RdfObject::Literal(doc.clone()));
            }
        }

        for seq in self.graph.sequences.values() {
            let ty = if seq.is_def {
                "sysml:OccurrenceDefinition"
            } else {
                "sysml:OccurrenceUsage"
            };
            let res = self.ensure_resource(&seq.id, &seq.name, ty);
            if let Some(ref doc) = seq.doc {
                res.add_obj("dcterms:description", RdfObject::Literal(doc.clone()));
            }
        }

        for view in self.graph.views.values() {
            let ty = if view.is_usage {
                "sysml:ViewUsage"
            } else {
                "sysml:ViewDefinition"
            };
            let res = self.ensure_resource(&view.id, &view.name, ty);
            res.add_obj(
                "syssur:viewKind",
                RdfObject::Literal(format!("{:?}", view.kind)),
            );
            for pat in &view.expose_patterns {
                res.add_obj("sysml:exposes", RdfObject::Literal(pat.clone()));
            }
        }

        for elem in self.graph.generic_elements.values() {
            let ty = sysml_kind_to_class(elem.kind, elem.is_def);
            let specs = elem.specializes.clone();
            let tr = elem.type_ref.clone();
            let doc = elem.doc.clone();
            let short_id = elem.short_id.clone();
            {
                let res = self.ensure_resource(&elem.id, &elem.name, ty);
                if let Some(sid) = short_id {
                    res.add_obj("dcterms:identifier", RdfObject::Literal(sid));
                }
                if let Some(d) = doc {
                    res.add_obj("dcterms:description", RdfObject::Literal(d));
                }
            }
            let elem_iri = self.iri_for_id(&elem.id);
            if let Some(tref) = tr {
                let obj = self.resolve_iri_or_literal(tref.as_str());
                if let Some(res) = self.resources.get_mut(&elem_iri) {
                    res.add_obj("sysml:typedBy", obj);
                }
            }
            for sup in specs {
                let obj = self.resolve_iri_or_literal(sup.as_str());
                if let Some(res) = self.resources.get_mut(&elem_iri) {
                    res.add_obj("sysml:specializes", obj);
                }
            }
        }

        for req in self.graph.requirements.values() {
            let primary = if req.is_usage {
                "sysml:RequirementUsage"
            } else {
                "sysml:RequirementDefinition"
            };
            let sid = req.short_id.clone();
            let doc = req.doc.clone();
            let td = req.type_def.clone();
            {
                let res = self.ensure_resource(&req.id, &req.name, primary);
                res.add_type("oslc_rm:Requirement");
                if let Some(s) = sid {
                    res.add_obj("dcterms:identifier", RdfObject::Literal(s));
                }
                if let Some(d) = doc {
                    res.add_obj("dcterms:description", RdfObject::Literal(d));
                }
                for rc in &req.require_constraints {
                    res.add_obj("sysml:requireConstraint", RdfObject::Literal(rc.clone()));
                }
            }
            if let Some(tref) = td {
                let req_iri = self.iri_for_id(&req.id);
                let obj = self.resolve_iri_or_literal(tref.as_str());
                if let Some(res) = self.resources.get_mut(&req_iri) {
                    res.add_obj("sysml:typedBy", obj);
                }
            }
        }

        for conn in &self.graph.connections {
            let label = conn
                .name
                .clone()
                .unwrap_or_else(|| format!("{} -> {}", conn.source_path, conn.target_path));
            let cls = match conn.kind {
                RelationshipKind::Interface => "sysml:InterfaceUsage",
                RelationshipKind::Flow | RelationshipKind::SuccessionFlow => "sysml:FlowConnectionUsage",
                _ => "sysml:ConnectionUsage",
            };
            let src_obj = self.resolve_iri_or_literal(&conn.source_path);
            let dst_obj = self.resolve_iri_or_literal(&conn.target_path);
            let iface_obj = conn
                .interface_def
                .as_ref()
                .map(|id| self.resolve_iri_or_literal(id.as_str()));
            let res = self.ensure_resource(&conn.id, &label, cls);
            res.add_obj("sysml:sourceEnd", src_obj);
            res.add_obj("sysml:targetEnd", dst_obj);
            if let Some(iface) = iface_obj {
                res.add_obj("sysml:typedBy", iface);
            }
        }

        // Traceability links (satisfy / verify / allocate) mapped to OSLC-RM + SysML predicates.
        for (idx, link) in self.graph.trace_links.iter().enumerate() {
            let req_id = self
                .resolve_target_id(link.requirement.as_str())
                .unwrap_or_else(|| link.requirement.clone());
            let pred = match link.kind {
                RelationshipKind::Satisfy => "oslc_rm:satisfiedBy",
                RelationshipKind::Verify => "oslc_rm:validatedBy",
                RelationshipKind::Allocate => "sysml:allocatedTo",
                RelationshipKind::Derivation => "dcterms:source",
                RelationshipKind::Refinement => "oslc_rm:elaboratedBy",
                _ => "oslc:trackedResource",
            };
            let target_obj = self.resolve_iri_or_literal(&link.target);
            let req_iri = self.iri_for_id(&req_id);
            let req_res = self
                .resources
                .entry(req_iri.clone())
                .or_insert_with(|| RdfResource::new(req_iri, "oslc_rm:Requirement"));
            req_res.add_obj(pred, target_obj.clone());

            if link.is_negated || link.is_asserted {
                let stmt_id = ElementId::new(format!(
                    "syssur::trace::{}::{}::{idx}",
                    link.requirement, link.target
                ));
                let req_iri_ref = self.iri_for_id(&req_id);
                let stmt_res = self.ensure_resource(
                    &stmt_id,
                    &format!("{:?} {}", link.kind, link.target),
                    "syssur:TraceStatement",
                );
                stmt_res.add_obj("oslc_rm:requirement", RdfObject::Iri(req_iri_ref));
                stmt_res.add_obj(pred, target_obj);
                if link.is_negated {
                    stmt_res.add_obj("syssur:isNegated", RdfObject::Bool(true));
                }
                if link.is_asserted {
                    stmt_res.add_obj("syssur:isAsserted", RdfObject::Bool(true));
                }
            }
        }

        self.resources.into_values().collect()
    }
}

fn sysml_kind_to_class(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Attribute, true) => "sysml:AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "sysml:AttributeUsage",
        (SysmlElementKind::Enum, true) => "sysml:EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "sysml:EnumerationUsage",
        (SysmlElementKind::Item, true) => "sysml:ItemDefinition",
        (SysmlElementKind::Item, false) => "sysml:ItemUsage",
        (SysmlElementKind::Occurrence, true) => "sysml:OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "sysml:OccurrenceUsage",
        (SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint, true) => {
            "sysml:ConstraintDefinition"
        }
        (SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint, false) => {
            "sysml:ConstraintUsage"
        }
        (SysmlElementKind::Calc, true) => "sysml:CalculationDefinition",
        (SysmlElementKind::Calc, false) => "sysml:CalculationUsage",
        (SysmlElementKind::UseCase, true) => "sysml:UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "sysml:UseCaseUsage",
        (SysmlElementKind::AnalysisCase, true) => "sysml:AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "sysml:AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "sysml:VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "sysml:VerificationCaseUsage",
        (SysmlElementKind::Concern, true) => "sysml:ConcernDefinition",
        (SysmlElementKind::Concern, false) => "sysml:ConcernUsage",
        (SysmlElementKind::Viewpoint, true) => "sysml:ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "sysml:ViewpointUsage",
        (SysmlElementKind::Metadata, true) => "sysml:MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "sysml:MetadataUsage",
        (SysmlElementKind::Comment, _) => "sysml:Comment",
        (SysmlElementKind::Alias, _) => "sysml:Alias",
        _ if is_def => "sysml:Definition",
        _ => "sysml:Usage",
    }
}

fn escape_turtle_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn format_turtle_obj(obj: &RdfObject) -> String {
    match obj {
        RdfObject::Iri(iri) => format!("<{iri}>"),
        RdfObject::Literal(s) => format!("\"{}\"", escape_turtle_string(s)),
        RdfObject::Bool(b) => format!("\"{b}\"^^xsd:boolean"),
    }
}

/// Projects the semantic `DefinitionGraph` and OSLC traceability links to W3C RDF/Turtle (`.ttl`).
pub fn export_rdf_turtle(graph: &DefinitionGraph, base_iri: Option<&str>) -> String {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    let mut ttl = String::new();
    ttl.push_str(&format!("@prefix rdf: <{NS_RDF}> .\n"));
    ttl.push_str(&format!("@prefix rdfs: <{NS_RDFS}> .\n"));
    ttl.push_str(&format!("@prefix xsd: <{NS_XSD}> .\n"));
    ttl.push_str(&format!("@prefix dcterms: <{NS_DCTERMS}> .\n"));
    ttl.push_str(&format!("@prefix oslc: <{NS_OSLC}> .\n"));
    ttl.push_str(&format!("@prefix oslc_rm: <{NS_OSLC_RM}> .\n"));
    ttl.push_str(&format!("@prefix sysml: <{NS_SYSML}> .\n"));
    ttl.push_str(&format!("@prefix syssur: <{NS_SYSSUR}> .\n\n"));

    for res in &resources {
        let mut stmts: Vec<(String, String)> = Vec::new();
        if !res.types.is_empty() {
            stmts.push(("a".to_string(), res.types.join(", ")));
        }
        if let Some(ref lbl) = res.label {
            stmts.push((
                "rdfs:label".to_string(),
                format!("\"{}\"", escape_turtle_string(lbl)),
            ));
        }
        if let Some(ref qn) = res.qualified_name {
            stmts.push((
                "sysml:qualifiedName".to_string(),
                format!("\"{}\"", escape_turtle_string(qn)),
            ));
        }
        let mut seen_preds: BTreeSet<&str> = BTreeSet::new();
        for (pred, objs) in &res.predicates {
            if objs.is_empty() || !seen_preds.insert(pred.as_str()) {
                continue;
            }
            let rendered: Vec<String> = objs.iter().map(format_turtle_obj).collect();
            stmts.push((pred.clone(), rendered.join(", ")));
        }

        if stmts.is_empty() {
            continue;
        }
        ttl.push_str(&format!("<{}>\n", res.iri));
        for (idx, (pred, val)) in stmts.iter().enumerate() {
            let term = if idx + 1 == stmts.len() { " ." } else { " ;" };
            ttl.push_str(&format!("    {pred} {val}{term}\n"));
        }
        ttl.push('\n');
    }

    ttl
}

/// Projects the semantic `DefinitionGraph` and OSLC traceability links to W3C JSON-LD (`.jsonld`).
pub fn export_json_ld(graph: &DefinitionGraph, base_iri: Option<&str>) -> String {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    let mut nodes = Vec::with_capacity(resources.len());

    for res in &resources {
        let mut map = Map::new();
        map.insert("@id".to_string(), Value::String(res.iri.clone()));
        if res.types.len() == 1 {
            map.insert("@type".to_string(), Value::String(res.types[0].clone()));
        } else if !res.types.is_empty() {
            map.insert(
                "@type".to_string(),
                Value::Array(res.types.iter().cloned().map(Value::String).collect()),
            );
        }
        if let Some(ref lbl) = res.label {
            map.insert("rdfs:label".to_string(), Value::String(lbl.clone()));
        }
        if let Some(ref qn) = res.qualified_name {
            map.insert(
                "sysml:qualifiedName".to_string(),
                Value::String(qn.clone()),
            );
        }
        for (pred, objs) in &res.predicates {
            if objs.is_empty() {
                continue;
            }
            let vals: Vec<Value> = objs
                .iter()
                .map(|o| match o {
                    RdfObject::Iri(iri) => json!({ "@id": iri }),
                    RdfObject::Literal(s) => Value::String(s.clone()),
                    RdfObject::Bool(b) => Value::Bool(*b),
                })
                .collect();
            if vals.len() == 1 {
                map.insert(pred.clone(), vals.into_iter().next().unwrap());
            } else {
                map.insert(pred.clone(), Value::Array(vals));
            }
        }
        nodes.push(Value::Object(map));
    }

    let doc = json!({
        "@context": {
            "rdf": NS_RDF,
            "rdfs": NS_RDFS,
            "xsd": NS_XSD,
            "dcterms": NS_DCTERMS,
            "oslc": NS_OSLC,
            "oslc_rm": NS_OSLC_RM,
            "sysml": NS_SYSML,
            "syssur": NS_SYSSUR
        },
        "@graph": nodes
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string())
}

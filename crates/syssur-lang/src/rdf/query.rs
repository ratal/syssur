use super::*;

fn find_projected_resource<'a>(
    resources: &'a [RdfResource],
    uuid_or_id: &str,
) -> Option<&'a RdfResource> {
    let target = uuid_or_id.trim();
    let suffix = format!("/{target}");
    resources.iter().find(|r| {
        r.uuid.as_deref() == Some(target)
            || r.iri == target
            || r.iri.ends_with(&suffix)
            || r.qualified_name.as_deref() == Some(target)
    })
}

/// Projects the semantic `DefinitionGraph` and OSLC traceability links to W3C RDF/Turtle (`.ttl`).
pub fn export_rdf_turtle(graph: &DefinitionGraph, base_iri: Option<&str>) -> String {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    format_turtle_doc(&resources)
}

/// Projects the semantic `DefinitionGraph` and OSLC traceability links to W3C JSON-LD (`.jsonld`).
pub fn export_json_ld(graph: &DefinitionGraph, base_iri: Option<&str>) -> String {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    format_jsonld_doc(&resources)
}

/// Projects the semantic `DefinitionGraph` and OSLC traceability links to W3C RDF/XML (`.rdf`).
pub fn export_rdf_xml(graph: &DefinitionGraph, base_iri: Option<&str>) -> String {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    format_rdf_xml_doc(&resources)
}

/// Returns `(uuid, iri)` pairs for all projected resources (used by OSLC TRS base feed).
pub fn list_projected_resource_iris(
    graph: &DefinitionGraph,
    base_iri: Option<&str>,
) -> Vec<(String, String)> {
    RdfProjector::new(graph, base_iri)
        .project_all()
        .into_iter()
        .filter_map(|r| r.uuid.map(|u| (u, r.iri)))
        .collect()
}

/// Serializes a single SysML/OSLC resource identified by UUID, IRI, or qualified name.
pub fn export_single_resource_rdf(
    graph: &DefinitionGraph,
    base_iri: Option<&str>,
    uuid_or_id: &str,
    format: RdfFormat,
) -> Option<String> {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    let res = find_projected_resource(&resources, uuid_or_id)?.clone();
    Some(serialize_resources(&[res], format))
}

/// Builds an OSLC Core Compact Preview document (`application/x-oslc-compact+xml`).
pub fn export_oslc_compact_preview(
    graph: &DefinitionGraph,
    base_iri: Option<&str>,
    uuid_or_id: &str,
) -> Option<String> {
    let resources = RdfProjector::new(graph, base_iri).project_all();
    let res = find_projected_resource(&resources, uuid_or_id)?;
    let title = res
        .label
        .as_deref()
        .or(res.qualified_name.as_deref())
        .unwrap_or("SysML Resource");
    let short_title = res
        .predicates
        .get("dcterms:identifier")
        .and_then(|v| v.first())
        .and_then(|o| match o {
            RdfObject::Literal(s) => Some(s.as_str()),
            _ => None,
        })
        .unwrap_or(title);
    Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rdf:RDF xmlns:rdf=\"{NS_RDF}\" xmlns:dcterms=\"{NS_DCTERMS}\" xmlns:oslc=\"{NS_OSLC}\">\n  \
         <oslc:Compact rdf:about=\"{iri}\">\n    \
           <dcterms:title>{title}</dcterms:title>\n    \
           <oslc:shortTitle>{short}</oslc:shortTitle>\n    \
           <oslc:smallPreview>\n      \
             <oslc:Preview>\n        \
               <oslc:document rdf:resource=\"{iri}\"/>\n        \
               <oslc:hintWidth>420px</oslc:hintWidth>\n        \
               <oslc:hintHeight>180px</oslc:hintHeight>\n      \
             </oslc:Preview>\n    \
           </oslc:smallPreview>\n  \
         </oslc:Compact>\n\
         </rdf:RDF>\n",
        iri = escape_xml(&res.iri),
        title = escape_xml(title),
        short = escape_xml(short_title),
    ))
}

fn resource_matches_clause(res: &RdfResource, clause: &str) -> bool {
    let Some((raw_pred, raw_val)) = clause.split_once('=') else {
        return false;
    };
    let pred = raw_pred.trim();
    let val = raw_val.trim();
    let expected = if val.starts_with('<') && val.ends_with('>') && val.len() >= 2 {
        val[1..val.len() - 1].trim().to_string()
    } else {
        strip_outer_quotes(val)
    };
    if pred == "rdf:type" || pred == "a" {
        let exp_full = curie_to_full_iri(&expected);
        return res
            .types
            .iter()
            .any(|t| t == &expected || curie_to_full_iri(t) == exp_full);
    }
    if pred == "rdfs:label" {
        return res.label.as_deref() == Some(expected.as_str());
    }
    if pred == "sysml:qualifiedName" {
        return res.qualified_name.as_deref() == Some(expected.as_str());
    }
    res.predicates.get(pred).is_some_and(|objs| {
        objs.iter().any(|o| match o {
            RdfObject::Iri(iri) => iri == &expected || iri == &curie_to_full_iri(&expected),
            RdfObject::Literal(lit) => lit == &expected,
            RdfObject::Bool(b) => b.to_string() == expected,
        })
    })
}

fn project_selected_fields(mut res: RdfResource, oslc_select: Option<&str>) -> RdfResource {
    let Some(sel) = oslc_select
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "*")
    else {
        return res;
    };
    let wanted: BTreeSet<&str> = sel
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !wanted.contains("rdfs:label") {
        res.label = None;
    }
    if !wanted.contains("sysml:qualifiedName") {
        res.qualified_name = None;
    }
    res.predicates.retain(|k, _| wanted.contains(k.as_str()));
    res
}

/// Queries projected OSLC resources using OSLC Core `oslc.where` and `oslc.select` parameters.
pub fn query_oslc_resources(
    graph: &DefinitionGraph,
    base_iri: Option<&str>,
    oslc_where: Option<&str>,
    oslc_select: Option<&str>,
    format: RdfFormat,
) -> Result<String, String> {
    let all = RdfProjector::new(graph, base_iri).project_all();
    let mut clauses = Vec::new();
    if let Some(where_expr) = oslc_where.map(str::trim).filter(|s| !s.is_empty()) {
        for part in where_expr.split(" and ") {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !trimmed.contains('=') {
                return Err(format!("Unsupported oslc.where clause: '{trimmed}'"));
            }
            clauses.push(trimmed.to_string());
        }
    }

    let matched: Vec<RdfResource> = all
        .into_iter()
        .filter(|res| clauses.iter().all(|c| resource_matches_clause(res, c)))
        .map(|res| project_selected_fields(res, oslc_select))
        .collect();

    Ok(serialize_resources(&matched, format))
}

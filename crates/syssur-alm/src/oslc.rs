use crate::config::{AlmConnectionProfile, AlmCredentials, TrackerMapping};
#[cfg(not(target_arch = "wasm32"))]
use crate::connector::build_auth_header;
use crate::connector::AlmConnector;
use crate::model::{
    strip_outer_quotes, AlmError, AlmItemKind, AlmProviderKind, AlmRecord, AlmTraceKind,
    AlmTraceRef, AlmTrackerInfo,
};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default)]
pub struct OslcDiscovery {
    pub service_provider_urls: Vec<String>,
    pub query_bases: Vec<(String, String)>,
    pub creation_factories: Vec<(String, String)>,
}

pub struct OslcConnector {
    pub profile: AlmConnectionProfile,
    pub creds: AlmCredentials,
}

impl OslcConnector {
    pub fn new(profile: AlmConnectionProfile, creds: AlmCredentials) -> Result<Self, AlmError> {
        let base = profile
            .oslc_catalog_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(profile.base_url.as_str())
            .trim();
        if base.is_empty() {
            return Err(AlmError::Config(
                "OSLC Catalog / Base URL cannot be empty".into(),
            ));
        }
        Ok(Self { profile, creds })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn catalog_url(&self) -> String {
        self.profile
            .oslc_catalog_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.profile.base_url.trim())
            .to_string()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_rdf(&self, url: &str) -> Result<(String, Option<String>), AlmError> {
        let mut headers = vec![
            (
                "Accept".to_string(),
                "application/ld+json, application/rdf+xml;q=0.9, text/turtle;q=0.8".to_string(),
            ),
            ("OSLC-Core-Version".to_string(), "2.0".to_string()),
        ];
        if let Some((k, v)) = build_auth_header(&self.profile.auth, &self.creds) {
            headers.push((k, v));
        }
        let mut req = ehttp::Request::new(
            ehttp::Method::GET,
            url.to_string(),
            ehttp::Headers { headers },
        );
        req.timeout = Some(std::time::Duration::from_secs(45));
        let (_, body, ctype) = crate::connector::send_ehttp_blocking(req)?;
        Ok((body, ctype))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn discover(&self) -> Result<OslcDiscovery, AlmError> {
        let cat_url = self.catalog_url();
        let (body, ctype) = self.fetch_rdf(&cat_url)?;
        let mut disc = parse_oslc_catalog_and_sp(&body, ctype.as_deref());
        // If the catalog returned serviceProvider links without inline queryBase, fetch first SP
        if disc.query_bases.is_empty() && !disc.service_provider_urls.is_empty() {
            for sp_url in disc.service_provider_urls.clone() {
                if let Ok((sp_body, sp_ctype)) = self.fetch_rdf(&sp_url) {
                    let sp_disc = parse_oslc_catalog_and_sp(&sp_body, sp_ctype.as_deref());
                    disc.query_bases.extend(sp_disc.query_bases);
                    disc.creation_factories.extend(sp_disc.creation_factories);
                }
            }
        }
        Ok(disc)
    }
}

pub fn parse_oslc_catalog_and_sp(body: &str, content_type: Option<&str>) -> OslcDiscovery {
    let mut out = OslcDiscovery::default();
    let trimmed = body.trim();
    let is_xml = trimmed.starts_with('<') || content_type.is_some_and(|ct| ct.contains("xml"));

    if !is_xml && (trimmed.starts_with('{') || trimmed.starts_with('[')) {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            collect_oslc_urls_json(&val, &mut out);
        }
        return out;
    }

    if is_xml {
        if let Ok(doc) = roxmltree::Document::parse(trimmed) {
            for node in doc.descendants().filter(|n| n.is_element()) {
                let local = node.tag_name().name();
                if local == "serviceProvider" || local == "ServiceProvider" {
                    if let Some(res) = node
                        .attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "resource"))
                        .or_else(|| {
                            node.attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "about"))
                        })
                    {
                        if !res.trim().is_empty() {
                            out.service_provider_urls.push(res.trim().to_string());
                        }
                    }
                } else if local == "queryBase" {
                    if let Some(res) = node
                        .attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "resource"))
                        .or_else(|| node.text())
                    {
                        let title = node
                            .parent()
                            .and_then(|p| p.children().find(|c| c.tag_name().name() == "title"))
                            .and_then(|t| t.text())
                            .unwrap_or("OSLC Query");
                        out.query_bases
                            .push((title.to_string(), res.trim().to_string()));
                    }
                } else if local == "creation" {
                    if let Some(res) = node
                        .attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "resource"))
                        .or_else(|| node.text())
                    {
                        let title = node
                            .parent()
                            .and_then(|p| p.children().find(|c| c.tag_name().name() == "title"))
                            .and_then(|t| t.text())
                            .unwrap_or("OSLC Create");
                        out.creation_factories
                            .push((title.to_string(), res.trim().to_string()));
                    }
                }
            }
        }
    }
    out
}

fn collect_oslc_urls_json(val: &Value, out: &mut OslcDiscovery) {
    match val {
        Value::Array(arr) => {
            for item in arr {
                collect_oslc_urls_json(item, out);
            }
        }
        Value::Object(map) => {
            let title = map
                .get("dcterms:title")
                .or_else(|| map.get("title"))
                .and_then(extract_json_str)
                .unwrap_or_else(|| "OSLC Service".to_string());
            if let Some(sp) = map.get("oslc:serviceProvider") {
                for u in extract_json_iris(sp) {
                    if !out.service_provider_urls.contains(&u) {
                        out.service_provider_urls.push(u);
                    }
                }
            }
            if let Some(qb) = map.get("oslc:queryBase") {
                for u in extract_json_iris(qb) {
                    out.query_bases.push((title.clone(), u));
                }
            }
            if let Some(cf) = map.get("oslc:creation") {
                for u in extract_json_iris(cf) {
                    out.creation_factories.push((title.clone(), u));
                }
            }
            for v in map.values() {
                collect_oslc_urls_json(v, out);
            }
        }
        _ => {}
    }
}

pub fn parse_oslc_resources(
    body: &str,
    content_type: Option<&str>,
    tracker_id: &str,
) -> Result<Vec<AlmRecord>, AlmError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let is_json = !trimmed.starts_with('<')
        && (trimmed.starts_with('{')
            || trimmed.starts_with('[')
            || content_type.is_some_and(|ct| ct.contains("json")));

    if is_json {
        return parse_oslc_jsonld(trimmed, tracker_id);
    }
    if trimmed.starts_with('<') || content_type.is_some_and(|ct| ct.contains("xml")) {
        return parse_oslc_rdfxml(trimmed, tracker_id);
    }
    Ok(parse_oslc_turtle_basic(trimmed, tracker_id))
}

fn parse_oslc_jsonld(raw: &str, tracker_id: &str) -> Result<Vec<AlmRecord>, AlmError> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| AlmError::Parse(format!("Invalid OSLC JSON-LD: {e}")))?;
    let mut nodes: Vec<&Value> = Vec::new();
    if let Some(arr) = val.get("@graph").and_then(Value::as_array) {
        nodes.extend(arr.iter());
    } else if let Some(arr) = val.get("rdfs:member").and_then(Value::as_array) {
        nodes.extend(arr.iter());
    } else if let Some(arr) = val.as_array() {
        nodes.extend(arr.iter());
    } else if val.is_object() {
        nodes.push(&val);
    }

    let mut out = Vec::new();
    for n in nodes {
        let Some(obj) = n.as_object() else {
            continue;
        };
        let types: Vec<String> = match obj.get("@type") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        let is_req = types.iter().any(|t| t.contains("Requirement"));
        let is_constraint = types.iter().any(|t| t.contains("Constraint"));
        if !types.is_empty() && !is_req && !is_constraint {
            continue;
        }
        let iri = obj
            .get("@id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if iri.is_empty() {
            continue;
        }
        let title = obj
            .get("dcterms:title")
            .or_else(|| obj.get("rdfs:label"))
            .and_then(extract_json_str)
            .unwrap_or_else(|| iri.rsplit('/').next().unwrap_or(&iri).to_string());
        let key = obj
            .get("dcterms:identifier")
            .and_then(extract_json_str)
            .filter(|s| !s.is_empty());
        let description = obj
            .get("dcterms:description")
            .and_then(extract_json_str)
            .unwrap_or_default();
        let require_constraints = obj
            .get("sysml:requireConstraint")
            .map(extract_json_str_list)
            .unwrap_or_default();
        let assume_constraints = obj
            .get("sysml:assumeConstraint")
            .map(extract_json_str_list)
            .unwrap_or_default();
        let constraint_expr = obj
            .get("sysml:constraintExpression")
            .and_then(extract_json_str);
        let modified_at = obj.get("dcterms:modified").and_then(extract_json_str);
        let status = obj
            .get("syssur:almStatus")
            .or_else(|| obj.get("oslc_rm:status"))
            .and_then(extract_json_str);
        let ext_id = obj
            .get("syssur:almId")
            .and_then(extract_json_str)
            .unwrap_or_else(|| iri.rsplit('/').next().unwrap_or(&iri).to_string());

        let mut traces = Vec::new();
        for (pred, kind) in [
            ("oslc_rm:satisfiedBy", AlmTraceKind::Satisfy),
            ("oslc_rm:validatedBy", AlmTraceKind::Verify),
            ("dcterms:source", AlmTraceKind::Derive),
            ("oslc_rm:elaboratedBy", AlmTraceKind::Refine),
        ] {
            if let Some(tv) = obj.get(pred) {
                for target in extract_json_iris(tv) {
                    traces.push(AlmTraceRef {
                        kind,
                        target_external_id: Some(target.clone()),
                        target_name: target.rsplit('/').next().unwrap_or(&target).to_string(),
                    });
                }
            }
        }

        out.push(AlmRecord {
            external_id: ext_id,
            tracker_id: tracker_id.to_string(),
            key,
            kind: if is_constraint && !is_req {
                AlmItemKind::Constraint
            } else {
                AlmItemKind::Requirement
            },
            title,
            description,
            require_constraints,
            assume_constraints,
            constraint_expr,
            status,
            priority: None,
            parent_external_id: None,
            version: modified_at.clone(),
            modified_at,
            url: Some(iri),
            traces,
            extra_fields: Default::default(),
        });
    }
    Ok(out)
}

fn parse_oslc_rdfxml(raw: &str, tracker_id: &str) -> Result<Vec<AlmRecord>, AlmError> {
    let doc = roxmltree::Document::parse(raw)
        .map_err(|e| AlmError::Parse(format!("Invalid OSLC RDF/XML: {e}")))?;
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let local = node.tag_name().name();
        let is_subject = matches!(
            local,
            "Description" | "Requirement" | "RequirementUsage" | "RequirementDefinition"
        );
        if !is_subject {
            continue;
        }
        let Some(about) = node
            .attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "about"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        let mut is_req = local.contains("Requirement");
        let mut is_constraint = false;
        let mut title = None;
        let mut key = None;
        let mut description = String::new();
        let mut require_constraints = Vec::new();
        let mut assume_constraints = Vec::new();
        let mut constraint_expr = None;
        let mut status = None;
        let mut modified_at = None;
        let mut ext_id = None;
        let mut traces = Vec::new();

        for child in node.children().filter(|c| c.is_element()) {
            let cname = child.tag_name().name();
            let res_attr = child
                .attribute(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "resource"))
                .map(str::trim);
            let txt = child.text().map(str::trim).unwrap_or("");
            match cname {
                "type" => {
                    if let Some(r) = res_attr {
                        if r.contains("Requirement") {
                            is_req = true;
                        } else if r.contains("Constraint") {
                            is_constraint = true;
                        }
                    }
                }
                "title" | "label" => {
                    if !txt.is_empty() {
                        title = Some(txt.to_string());
                    }
                }
                "identifier" => {
                    if !txt.is_empty() {
                        key = Some(txt.to_string());
                    }
                }
                "description" => {
                    if !txt.is_empty() {
                        description = txt.to_string();
                    }
                }
                "requireConstraint" => {
                    if !txt.is_empty() {
                        require_constraints.push(txt.to_string());
                    }
                }
                "assumeConstraint" => {
                    if !txt.is_empty() {
                        assume_constraints.push(txt.to_string());
                    }
                }
                "constraintExpression" => {
                    if !txt.is_empty() {
                        constraint_expr = Some(txt.to_string());
                    }
                }
                "almId" => {
                    if !txt.is_empty() {
                        ext_id = Some(txt.to_string());
                    }
                }
                "almStatus" | "status" => {
                    if !txt.is_empty() {
                        status = Some(txt.to_string());
                    }
                }
                "modified" => {
                    if !txt.is_empty() {
                        modified_at = Some(txt.to_string());
                    }
                }
                "satisfiedBy" | "validatedBy" | "elaboratedBy" => {
                    if let Some(r) = res_attr {
                        let kind = match cname {
                            "validatedBy" => AlmTraceKind::Verify,
                            "elaboratedBy" => AlmTraceKind::Refine,
                            _ => AlmTraceKind::Satisfy,
                        };
                        traces.push(AlmTraceRef {
                            kind,
                            target_external_id: Some(r.to_string()),
                            target_name: r.rsplit('/').next().unwrap_or(r).to_string(),
                        });
                    }
                }
                _ => {}
            }
        }

        if !(is_req || is_constraint) {
            continue;
        }
        let eid = ext_id.unwrap_or_else(|| about.rsplit('/').next().unwrap_or(about).to_string());
        out.push(AlmRecord {
            external_id: eid.clone(),
            tracker_id: tracker_id.to_string(),
            key,
            kind: if is_constraint && !is_req {
                AlmItemKind::Constraint
            } else {
                AlmItemKind::Requirement
            },
            title: title.unwrap_or(eid),
            description,
            require_constraints,
            assume_constraints,
            constraint_expr,
            status,
            priority: None,
            parent_external_id: None,
            version: modified_at.clone(),
            modified_at,
            url: Some(about.to_string()),
            traces,
            extra_fields: Default::default(),
        });
    }
    Ok(out)
}

fn parse_oslc_turtle_basic(raw: &str, tracker_id: &str) -> Vec<AlmRecord> {
    let mut out = Vec::new();
    for block in raw.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("@prefix"))
            .collect();
        if lines.is_empty() || !lines[0].starts_with('<') {
            continue;
        }
        let iri = lines[0].trim_matches(|c| c == '<' || c == '>').to_string();
        let joined = lines[1..].join(" ");
        let is_req = joined.contains("Requirement");
        let is_constraint = joined.contains("Constraint");
        if !(is_req || is_constraint) {
            continue;
        }
        let mut title = None;
        let mut desc = String::new();
        let mut key = None;
        for line in &lines[1..] {
            if let Some(rest) = line
                .strip_prefix("rdfs:label")
                .or_else(|| line.strip_prefix("dcterms:title"))
            {
                title = Some(strip_outer_quotes(rest.trim_end_matches(['.', ';', ' '])));
            } else if let Some(rest) = line.strip_prefix("dcterms:description") {
                desc = strip_outer_quotes(rest.trim_end_matches(['.', ';', ' ']));
            } else if let Some(rest) = line.strip_prefix("dcterms:identifier") {
                key = Some(strip_outer_quotes(rest.trim_end_matches(['.', ';', ' '])));
            }
        }
        let eid = iri.rsplit('/').next().unwrap_or(&iri).to_string();
        out.push(AlmRecord {
            external_id: eid.clone(),
            tracker_id: tracker_id.to_string(),
            key,
            kind: if is_constraint && !is_req {
                AlmItemKind::Constraint
            } else {
                AlmItemKind::Requirement
            },
            title: title.unwrap_or(eid),
            description: desc,
            require_constraints: Vec::new(),
            assume_constraints: Vec::new(),
            constraint_expr: None,
            status: None,
            priority: None,
            parent_external_id: None,
            version: None,
            modified_at: None,
            url: Some(iri),
            traces: Vec::new(),
            extra_fields: Default::default(),
        });
    }
    out
}

pub fn encode_oslc_resource_jsonld(record: &AlmRecord) -> Value {
    let ty = match record.kind {
        AlmItemKind::Requirement => "oslc_rm:Requirement",
        AlmItemKind::Constraint => "sysml:ConstraintDefinition",
    };
    let mut doc = json!({
        "@context": {
            "dcterms": "http://purl.org/dc/terms/",
            "oslc_rm": "http://open-services.net/ns/rm#",
            "sysml": "https://www.omg.org/spec/SysML/2.0/"
        },
        "@type": ty,
        "dcterms:title": record.title,
        "dcterms:description": record.description,
    });
    if let Some(ref k) = record.key {
        doc["dcterms:identifier"] = Value::String(k.clone());
    }
    if !record.require_constraints.is_empty() {
        doc["sysml:requireConstraint"] = json!(record.require_constraints);
    }
    if !record.assume_constraints.is_empty() {
        doc["sysml:assumeConstraint"] = json!(record.assume_constraints);
    }
    if let Some(ref expr) = record.constraint_expr {
        doc["sysml:constraintExpression"] = Value::String(expr.clone());
    }
    doc
}

fn extract_json_str(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_string())
    } else if let Some(obj) = v.as_object() {
        obj.get("@value")
            .or_else(|| obj.get("dcterms:title"))
            .and_then(Value::as_str)
            .map(str::to_string)
    } else {
        None
    }
}

fn extract_json_str_list(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(arr) => arr.iter().filter_map(extract_json_str).collect(),
        _ => extract_json_str(v).into_iter().collect(),
    }
}

fn extract_json_iris(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Object(obj) => obj
            .get("@id")
            .or_else(|| obj.get("rdf:resource"))
            .and_then(Value::as_str)
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        Value::Array(arr) => arr.iter().flat_map(extract_json_iris).collect(),
        _ => Vec::new(),
    }
}

impl AlmConnector for OslcConnector {
    fn provider_kind(&self) -> AlmProviderKind {
        AlmProviderKind::Oslc
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn test_connection(&self) -> Result<String, AlmError> {
        let disc = self.discover()?;
        Ok(format!(
            "Connected to OSLC endpoint ({} service providers, {} query capabilities)",
            disc.service_provider_urls.len(),
            disc.query_bases.len()
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError> {
        let disc = self.discover()?;
        if disc.query_bases.is_empty() {
            return Ok(vec![AlmTrackerInfo {
                id: self.catalog_url(),
                name: "OSLC Query Base".to_string(),
                key: Some("OSLC".to_string()),
                item_kind_hint: AlmItemKind::Requirement,
            }]);
        }
        Ok(disc
            .query_bases
            .into_iter()
            .map(|(name, url)| AlmTrackerInfo {
                id: url,
                name,
                key: Some("OSLC".to_string()),
                item_kind_hint: AlmItemKind::Requirement,
            })
            .collect())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_items(&self, mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError> {
        let query_url = if mapping.tracker_id.starts_with("http://")
            || mapping.tracker_id.starts_with("https://")
        {
            mapping.tracker_id.clone()
        } else {
            let disc = self.discover()?;
            disc.query_bases
                .first()
                .map(|(_, u)| u.clone())
                .unwrap_or_else(|| self.catalog_url())
        };
        let (body, ctype) = self.fetch_rdf(&query_url)?;
        parse_oslc_resources(&body, ctype.as_deref(), &mapping.tracker_id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn create_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        let disc = self.discover()?;
        let cf_url = disc
            .creation_factories
            .first()
            .map(|(_, u)| u.clone())
            .ok_or_else(|| {
                AlmError::Config("OSLC Service Provider exposes no CreationFactory".into())
            })?;
        let mut headers = vec![
            (
                "Content-Type".to_string(),
                "application/ld+json".to_string(),
            ),
            ("Accept".to_string(), "application/ld+json".to_string()),
            ("OSLC-Core-Version".to_string(), "2.0".to_string()),
        ];
        if let Some((k, v)) = build_auth_header(&self.profile.auth, &self.creds) {
            headers.push((k, v));
        }
        let mut req = ehttp::Request::new(ehttp::Method::POST, cf_url, ehttp::Headers { headers });
        req.body = serde_json::to_vec(&encode_oslc_resource_jsonld(record))
            .map_err(|e| AlmError::Parse(format!("Encode OSLC JSON-LD failed: {e}")))?;
        let (_, body, ctype) = crate::connector::send_ehttp_blocking(req)?;
        parse_oslc_resources(&body, ctype.as_deref(), &mapping.tracker_id)?
            .into_iter()
            .next()
            .ok_or_else(|| AlmError::Parse("OSLC create returned no resource".into()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn update_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        let target_url = record
            .url
            .clone()
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .ok_or_else(|| AlmError::Config("OSLC update requires resource URL".into()))?;
        let mut headers = vec![
            (
                "Content-Type".to_string(),
                "application/ld+json".to_string(),
            ),
            ("Accept".to_string(), "application/ld+json".to_string()),
            ("OSLC-Core-Version".to_string(), "2.0".to_string()),
        ];
        if let Some((k, v)) = build_auth_header(&self.profile.auth, &self.creds) {
            headers.push((k, v));
        }
        let mut req =
            ehttp::Request::new(ehttp::Method::PUT, target_url, ehttp::Headers { headers });
        req.body = serde_json::to_vec(&encode_oslc_resource_jsonld(record))
            .map_err(|e| AlmError::Parse(format!("Encode OSLC JSON-LD failed: {e}")))?;
        let (_, body, ctype) = crate::connector::send_ehttp_blocking(req)?;
        if body.trim().is_empty() {
            return Ok(record.clone());
        }
        parse_oslc_resources(&body, ctype.as_deref(), &mapping.tracker_id)
            .map(|mut list| list.pop().unwrap_or_else(|| record.clone()))
    }

    #[cfg(target_arch = "wasm32")]
    fn test_connection(&self) -> Result<String, AlmError> {
        Err(AlmError::Config("Use syssur-server proxy from WASM".into()))
    }
    #[cfg(target_arch = "wasm32")]
    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError> {
        Err(AlmError::Config("Use syssur-server proxy from WASM".into()))
    }
    #[cfg(target_arch = "wasm32")]
    fn fetch_items(&self, _mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError> {
        Err(AlmError::Config("Use syssur-server proxy from WASM".into()))
    }
    #[cfg(target_arch = "wasm32")]
    fn create_item(
        &self,
        _mapping: &TrackerMapping,
        _record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        Err(AlmError::Config("Use syssur-server proxy from WASM".into()))
    }
    #[cfg(target_arch = "wasm32")]
    fn update_item(
        &self,
        _mapping: &TrackerMapping,
        _record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        Err(AlmError::Config("Use syssur-server proxy from WASM".into()))
    }
}

use crate::config::{AlmConnectionProfile, AlmCredentials, TrackerMapping};
#[cfg(not(target_arch = "wasm32"))]
use crate::connector::build_auth_header;
use crate::connector::AlmConnector;
use crate::model::{
    AlmError, AlmFieldInfo, AlmItemKind, AlmProviderKind, AlmRecord, AlmTraceKind, AlmTraceRef,
    AlmTrackerInfo,
};
use serde_json::{json, Value};

pub struct CodebeamerConnector {
    pub profile: AlmConnectionProfile,
    pub creds: AlmCredentials,
}

impl CodebeamerConnector {
    pub fn new(profile: AlmConnectionProfile, creds: AlmCredentials) -> Result<Self, AlmError> {
        let base = profile.base_url.trim();
        if base.is_empty() {
            return Err(AlmError::Config(
                "Codebeamer base URL cannot be empty".into(),
            ));
        }
        Ok(Self { profile, creds })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn base_url(&self) -> String {
        self.profile
            .base_url
            .trim()
            .trim_end_matches('/')
            .to_string()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn make_request(
        &self,
        method: ehttp::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<ehttp::Request, AlmError> {
        let url = if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else {
            format!("{}{}", self.base_url(), path)
        };
        let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
        if let Some((k, v)) = build_auth_header(&self.profile.auth, &self.creds) {
            headers.push((k, v));
        }
        let mut req = ehttp::Request::new(method, url, ehttp::Headers { headers });
        if let Some(val) = body {
            req.headers
                .headers
                .push(("Content-Type".to_string(), "application/json".to_string()));
            req.body = serde_json::to_vec(&val)
                .map_err(|e| AlmError::Parse(format!("Encode Codebeamer JSON failed: {e}")))?;
        }
        req.timeout = Some(std::time::Duration::from_secs(45));
        Ok(req)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn send_json(
        &self,
        method: ehttp::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<String, AlmError> {
        let req = self.make_request(method, path, body)?;
        let (_, resp_body, _) = crate::connector::send_ehttp_blocking(req)?;
        Ok(resp_body)
    }
}

pub fn parse_trackers_json(body: &str) -> Result<Vec<AlmTrackerInfo>, AlmError> {
    let val: Value = serde_json::from_str(body)
        .map_err(|e| AlmError::Parse(format!("Invalid Codebeamer trackers JSON: {e}")))?;
    let arr = val
        .as_array()
        .or_else(|| val.get("trackers").and_then(Value::as_array))
        .or_else(|| val.get("items").and_then(Value::as_array))
        .ok_or_else(|| AlmError::Parse("Expected tracker array in Codebeamer response".into()))?;

    let mut out = Vec::with_capacity(arr.len());
    for (index, item) in arr.iter().enumerate() {
        let id = value_id_string(item.get("id"))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                AlmError::Parse(format!(
                    "Codebeamer tracker at index {index} is missing an id"
                ))
            })?;
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string();
        let key = item
            .get("keyName")
            .or_else(|| item.get("key"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let type_name = item
            .get("type")
            .and_then(|t| t.get("name").or(Some(t)))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let hint = if name.to_ascii_lowercase().contains("constraint")
            || type_name.contains("constraint")
        {
            AlmItemKind::Constraint
        } else {
            AlmItemKind::Requirement
        };
        out.push(AlmTrackerInfo {
            id,
            name,
            key,
            item_kind_hint: hint,
        });
    }
    Ok(out)
}

pub fn parse_tracker_fields_json(body: &str) -> Result<Vec<AlmFieldInfo>, AlmError> {
    let val: Value = serde_json::from_str(body)
        .map_err(|e| AlmError::Parse(format!("Invalid Codebeamer fields JSON: {e}")))?;
    let arr = val
        .as_array()
        .or_else(|| val.get("fields").and_then(Value::as_array))
        .or_else(|| val.get("items").and_then(Value::as_array))
        .ok_or_else(|| AlmError::Parse("Expected field array in Codebeamer response".into()))?;

    let mut out = Vec::with_capacity(arr.len());
    for (index, item) in arr.iter().enumerate() {
        let id = value_id_string(item.get("id"))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                AlmError::Parse(format!(
                    "Codebeamer field at index {index} is missing an id"
                ))
            })?;
        let name = item
            .get("name")
            .or_else(|| item.get("label"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_string();
        let legacy_rest_name = item
            .get("legacyRestName")
            .or_else(|| item.get("trackerItemField"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let field_type = item
            .get("type")
            .and_then(|t| t.get("name").or(Some(t)))
            .or_else(|| item.get("valueModel"))
            .and_then(Value::as_str)
            .unwrap_or("Text")
            .to_string();
        let custom_by_id = id.parse::<u64>().is_ok_and(|n| n >= 1000);
        let custom_by_legacy = legacy_rest_name
            .as_deref()
            .is_some_and(|l| l.starts_with("customField"));
        let custom = item
            .get("custom")
            .or_else(|| item.get("isCustomField"))
            .and_then(Value::as_bool)
            .unwrap_or(custom_by_id || custom_by_legacy);
        let mandatory = item
            .get("mandatory")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(AlmFieldInfo {
            id,
            name,
            legacy_rest_name,
            field_type,
            custom,
            mandatory,
            description,
        });
    }
    Ok(out)
}

pub fn parse_tracker_items_json(
    body: &str,
    base_url: &str,
    mapping: &TrackerMapping,
) -> Result<(Vec<AlmRecord>, Option<usize>), AlmError> {
    let val: Value = serde_json::from_str(body)
        .map_err(|e| AlmError::Parse(format!("Invalid Codebeamer items JSON: {e}")))?;
    let total = val.get("total").and_then(Value::as_u64).map(|n| n as usize);
    let arr = val
        .as_array()
        .or_else(|| val.get("items").and_then(Value::as_array))
        .or_else(|| val.get("itemRefs").and_then(Value::as_array))
        .ok_or_else(|| AlmError::Parse("Expected items array in Codebeamer response".into()))?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(parse_item_value(item, base_url, mapping)?);
    }
    Ok((out, total))
}

pub fn parse_single_item_json(
    body: &str,
    base_url: &str,
    mapping: &TrackerMapping,
) -> Result<AlmRecord, AlmError> {
    let val: Value = serde_json::from_str(body)
        .map_err(|e| AlmError::Parse(format!("Invalid Codebeamer item JSON: {e}")))?;
    parse_item_value(&val, base_url, mapping)
}

fn parse_item_value(
    item: &Value,
    base_url: &str,
    mapping: &TrackerMapping,
) -> Result<AlmRecord, AlmError> {
    let external_id = value_id_string(item.get("id"))
        .ok_or_else(|| AlmError::Parse("Codebeamer item missing id".into()))?;
    let tracker_id = item
        .get("tracker")
        .and_then(|t| value_id_string(t.get("id")))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| mapping.tracker_id.clone());
    let title = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let raw_desc = item
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let cleaned_desc = normalize_cb_description(raw_desc);
    let (description, doc_reqs, doc_assumes, doc_expr) =
        split_description_constraints(&cleaned_desc, mapping.item_kind);

    let custom_sysml_id = mapping
        .sysml_id_field
        .as_deref()
        .and_then(|f| read_custom_field(item, f))
        .filter(|s| !s.trim().is_empty());
    let key = custom_sysml_id.or_else(|| {
        mapping
            .short_id_prefix
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| format!("{p}-{external_id}"))
    });

    let mut require_constraints = mapping
        .require_constraint_field
        .as_deref()
        .and_then(|f| read_custom_field(item, f))
        .map(|s| split_multiline_clauses(&s))
        .unwrap_or_default();
    if require_constraints.is_empty() {
        require_constraints = doc_reqs;
    }

    let mut assume_constraints = mapping
        .assume_constraint_field
        .as_deref()
        .and_then(|f| read_custom_field(item, f))
        .map(|s| split_multiline_clauses(&s))
        .unwrap_or_default();
    if assume_constraints.is_empty() {
        assume_constraints = doc_assumes;
    }

    let constraint_expr = mapping
        .constraint_expr_field
        .as_deref()
        .and_then(|f| read_custom_field(item, f))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or(doc_expr);

    let status = item
        .get("status")
        .and_then(|s| s.get("name").or(Some(s)))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let priority = item
        .get("priority")
        .and_then(|p| p.get("name").or(Some(p)))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let parent_external_id = item
        .get("parent")
        .and_then(|p| value_id_string(p.get("id")));
    let version = item.get("version").and_then(|v| value_id_string(Some(v)));
    let modified_at = item
        .get("modifiedAt")
        .and_then(Value::as_str)
        .map(str::to_string);

    let trimmed_base = base_url.trim().trim_end_matches('/');
    let url = if trimmed_base.is_empty() {
        None
    } else {
        Some(format!("{trimmed_base}/issue/{external_id}"))
    };

    let mut traces = Vec::new();
    if mapping.sync_traces {
        for key_name in ["downstreamReferences", "upstreamReferences"] {
            if let Some(arr) = item.get(key_name).and_then(Value::as_array) {
                for r in arr {
                    let target_ext =
                        value_id_string(r.get("id")).or_else(|| value_id_string(r.get("itemId")));
                    let target_name = r
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| target_ext.clone())
                        .unwrap_or_default();
                    if target_name.is_empty() {
                        continue;
                    }
                    let kind = infer_trace_kind(
                        r.get("type")
                            .or_else(|| r.get("relationshipType"))
                            .and_then(|v| v.get("name").or(Some(v)))
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                        key_name == "upstreamReferences",
                    );
                    traces.push(AlmTraceRef {
                        kind,
                        target_external_id: target_ext,
                        target_name,
                    });
                }
            }
        }
    }

    Ok(AlmRecord {
        external_id,
        tracker_id,
        key,
        kind: mapping.item_kind,
        title,
        description,
        require_constraints,
        assume_constraints,
        constraint_expr,
        status,
        priority,
        parent_external_id,
        version,
        modified_at,
        url,
        traces,
        extra_fields: Default::default(),
    })
}

pub fn encode_create_item_body(record: &AlmRecord, mapping: &TrackerMapping) -> Value {
    encode_item_payload(record, mapping)
}

pub fn encode_update_item_body(record: &AlmRecord, mapping: &TrackerMapping) -> Value {
    encode_item_payload(record, mapping)
}

fn encode_item_payload(record: &AlmRecord, mapping: &TrackerMapping) -> Value {
    let mut custom_fields: Vec<Value> = Vec::new();
    let mut extra_desc_parts: Vec<String> = Vec::new();
    if !record.description.trim().is_empty() {
        extra_desc_parts.push(record.description.trim().to_string());
    }

    if let Some(ref field) = mapping.sysml_id_field {
        if let Some(ref k) = record.key {
            custom_fields.push(json!({ "name": field, "value": k }));
        }
    }

    if !record.require_constraints.is_empty() {
        let joined = record.require_constraints.join("\n");
        if let Some(ref field) = mapping.require_constraint_field {
            custom_fields.push(json!({ "name": field, "value": joined }));
        } else {
            for rc in &record.require_constraints {
                extra_desc_parts.push(format!("[require constraint] {rc}"));
            }
        }
    }

    if !record.assume_constraints.is_empty() {
        let joined = record.assume_constraints.join("\n");
        if let Some(ref field) = mapping.assume_constraint_field {
            custom_fields.push(json!({ "name": field, "value": joined }));
        } else {
            for ac in &record.assume_constraints {
                extra_desc_parts.push(format!("[assume constraint] {ac}"));
            }
        }
    }

    if let Some(ref expr) = record.constraint_expr {
        if !expr.trim().is_empty() {
            if let Some(ref field) = mapping.constraint_expr_field {
                custom_fields.push(json!({ "name": field, "value": expr.trim() }));
            } else {
                extra_desc_parts.push(format!("[constraint] {}", expr.trim()));
            }
        }
    }

    let mut body = json!({
        "name": record.title,
        "description": extra_desc_parts.join("\n"),
        "descriptionFormat": "PlainText",
    });
    if !custom_fields.is_empty() {
        body["customFields"] = Value::Array(custom_fields);
    }
    body
}

fn value_id_string(v: Option<&Value>) -> Option<String> {
    let v = v?;
    if let Some(s) = v.as_str() {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_string())
    } else if let Some(n) = v.as_i64() {
        Some(n.to_string())
    } else {
        v.as_u64().map(|n| n.to_string())
    }
}

fn read_custom_field(item: &Value, field_key: &str) -> Option<String> {
    let arr = item.get("customFields").and_then(Value::as_array)?;
    for cf in arr {
        let matches_name = cf
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| n.eq_ignore_ascii_case(field_key));
        let matches_id = value_id_string(cf.get("fieldId")).as_deref() == Some(field_key);
        if !(matches_name || matches_id) {
            continue;
        }
        if let Some(s) = cf.get("value").and_then(Value::as_str) {
            return Some(s.to_string());
        }
        if let Some(arr_vals) = cf.get("values").and_then(Value::as_array) {
            let parts: Vec<String> = arr_vals
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| v.get("name").and_then(Value::as_str).map(str::to_string))
                })
                .collect();
            if !parts.is_empty() {
                return Some(parts.join("\n"));
            }
        }
    }
    None
}

fn infer_trace_kind(raw_rel: &str, upstream: bool) -> AlmTraceKind {
    let lower = raw_rel.to_ascii_lowercase();
    if lower.contains("verify") || lower.contains("test") || lower.contains("validate") {
        AlmTraceKind::Verify
    } else if lower.contains("derive") || upstream {
        AlmTraceKind::Derive
    } else if lower.contains("refine") {
        AlmTraceKind::Refine
    } else {
        AlmTraceKind::Satisfy
    }
}

fn split_multiline_clauses(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.trim_end_matches(';').trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub(crate) fn normalize_cb_description(raw: &str) -> String {
    let with_breaks = raw
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("</p>", "\n")
        .replace("</li>", "\n");
    let mut out = String::with_capacity(with_breaks.len());
    let mut chars = with_breaks.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == '<' {
            if let Some(&(_, next_ch)) = chars.peek() {
                if next_ch.is_ascii_alphabetic() || matches!(next_ch, '/' | '!' | '?') {
                    if let Some(rel_close) = with_breaks[i + 1..].find('>') {
                        let tag_inner = &with_breaks[i + 1..i + 1 + rel_close];
                        if !tag_inner.contains('<') && !tag_inner.contains('\n') {
                            while let Some(&(j, _)) = chars.peek() {
                                if j <= i + 1 + rel_close {
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                            continue;
                        }
                    }
                }
            }
        }
        out.push(ch);
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_description_constraints(
    cleaned_desc: &str,
    item_kind: AlmItemKind,
) -> (String, Vec<String>, Vec<String>, Option<String>) {
    let mut desc_lines = Vec::new();
    let mut reqs = Vec::new();
    let mut assumes = Vec::new();
    let mut expr = None;

    for line in cleaned_desc.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("[require constraint]") {
            let clause = rest.trim();
            if !clause.is_empty() {
                reqs.push(clause.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("[assume constraint]") {
            let clause = rest.trim();
            if !clause.is_empty() {
                assumes.push(clause.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("[constraint]") {
            let clause = rest.trim();
            if !clause.is_empty() && item_kind == AlmItemKind::Constraint {
                expr = Some(clause.to_string());
            }
        } else {
            desc_lines.push(t.to_string());
        }
    }

    (desc_lines.join("\n"), reqs, assumes, expr)
}

impl AlmConnector for CodebeamerConnector {
    fn provider_kind(&self) -> AlmProviderKind {
        AlmProviderKind::Codebeamer
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn test_connection(&self) -> Result<String, AlmError> {
        let path = match self.profile.project_id.as_deref().map(str::trim) {
            Some(pid) if !pid.is_empty() => format!("/v3/projects/{pid}"),
            _ => "/v3/projects".to_string(),
        };
        let body = self.send_json(ehttp::Method::GET, &path, None)?;
        let val: Value = serde_json::from_str(&body)
            .map_err(|e| AlmError::Parse(format!("Invalid Codebeamer project response: {e}")))?;
        if let Some(name) = val.get("name").and_then(Value::as_str) {
            Ok(format!("Connected to Codebeamer project '{name}'"))
        } else if let Some(arr) = val.as_array() {
            Ok(format!(
                "Connected to Codebeamer ({} projects visible)",
                arr.len()
            ))
        } else {
            Ok("Connected to Codebeamer REST API v3".to_string())
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError> {
        let pid = self
            .profile
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AlmError::Config("Codebeamer Project ID is required to list trackers".into())
            })?;
        let body = self.send_json(
            ehttp::Method::GET,
            &format!("/v3/projects/{pid}/trackers"),
            None,
        )?;
        parse_trackers_json(&body)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn list_tracker_fields(&self, tracker_id: &str) -> Result<Vec<AlmFieldInfo>, AlmError> {
        let tid = tracker_id.trim();
        if tid.is_empty() {
            return Err(AlmError::Config("Tracker ID cannot be empty".into()));
        }
        let body = self.send_json(
            ehttp::Method::GET,
            &format!("/v3/trackers/{tid}/fields"),
            None,
        )?;
        parse_tracker_fields_json(&body)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_items(&self, mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError> {
        let tid = mapping.tracker_id.trim();
        if tid.is_empty() {
            return Err(AlmError::Config("Tracker ID cannot be empty".into()));
        }
        let query_str = match mapping.cbql_filter.as_deref().map(str::trim) {
            Some(flt) if !flt.is_empty() => format!("tracker.id = {tid} AND ({flt})"),
            _ => format!("tracker.id = {tid}"),
        };

        let mut all = Vec::new();
        let mut page = 1usize;
        let page_size = 100usize;
        let mut use_rest_fallback = false;

        loop {
            let body = if !use_rest_fallback {
                let payload = json!({
                    "page": page,
                    "pageSize": page_size,
                    "queryString": query_str,
                });
                match self.send_json(ehttp::Method::POST, "/v3/items/query", Some(payload)) {
                    Ok(b) => b,
                    Err(AlmError::HttpStatus {
                        status: 404 | 405, ..
                    }) => {
                        use_rest_fallback = true;
                        self.send_json(
                            ehttp::Method::GET,
                            &format!("/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"),
                            None,
                        )?
                    }
                    Err(e) => return Err(e),
                }
            } else {
                self.send_json(
                    ehttp::Method::GET,
                    &format!("/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"),
                    None,
                )?
            };

            let (mut batch, total) = parse_tracker_items_json(&body, &self.base_url(), mapping)?;
            let count = batch.len();
            all.append(&mut batch);
            let done_by_total = total.is_some_and(|t| all.len() >= t);
            if count < page_size || done_by_total {
                break;
            }
            page += 1;
        }

        Ok(all)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn create_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        let tid = mapping.tracker_id.trim();
        if tid.is_empty() {
            return Err(AlmError::Config("Tracker ID cannot be empty".into()));
        }
        let payload = encode_create_item_body(record, mapping);
        let resp = self.send_json(
            ehttp::Method::POST,
            &format!("/v3/trackers/{tid}/items"),
            Some(payload),
        )?;
        parse_single_item_json(&resp, &self.base_url(), mapping)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn update_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        let iid = record.external_id.trim();
        if iid.is_empty() {
            return Err(AlmError::Config(
                "Item external_id cannot be empty for update".into(),
            ));
        }
        let payload = encode_update_item_body(record, mapping);
        let resp = self.send_json(
            ehttp::Method::PUT,
            &format!("/v3/items/{iid}"),
            Some(payload),
        )?;
        parse_single_item_json(&resp, &self.base_url(), mapping)
    }

    #[cfg(target_arch = "wasm32")]
    fn test_connection(&self) -> Result<String, AlmError> {
        Err(AlmError::Config(
            "Direct browser HTTP to Codebeamer is disabled by CORS; use the syssur-server proxy"
                .into(),
        ))
    }

    #[cfg(target_arch = "wasm32")]
    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError> {
        Err(AlmError::Config(
            "Direct browser HTTP to Codebeamer is disabled by CORS; use the syssur-server proxy"
                .into(),
        ))
    }

    #[cfg(target_arch = "wasm32")]
    fn fetch_items(&self, _mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError> {
        Err(AlmError::Config(
            "Direct browser HTTP to Codebeamer is disabled by CORS; use the syssur-server proxy"
                .into(),
        ))
    }

    #[cfg(target_arch = "wasm32")]
    fn create_item(
        &self,
        _mapping: &TrackerMapping,
        _record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        Err(AlmError::Config(
            "Direct browser HTTP to Codebeamer is disabled by CORS; use the syssur-server proxy"
                .into(),
        ))
    }

    #[cfg(target_arch = "wasm32")]
    fn update_item(
        &self,
        _mapping: &TrackerMapping,
        _record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        Err(AlmError::Config(
            "Direct browser HTTP to Codebeamer is disabled by CORS; use the syssur-server proxy"
                .into(),
        ))
    }
}

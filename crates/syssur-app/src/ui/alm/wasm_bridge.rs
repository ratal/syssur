#[cfg(target_arch = "wasm32")]
pub(super) mod wasm_vscode_alm {
    use crate::vscode::host_http_fetch;
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use syssur_alm::codebeamer::{
        encode_create_item_body, encode_update_item_body, parse_single_item_json,
        parse_tracker_items_json, parse_trackers_json,
    };
    use syssur_alm::oslc::{
        encode_oslc_resource_jsonld, parse_oslc_catalog_and_sp, parse_oslc_resources, OslcDiscovery,
    };
    use syssur_alm::{
        build_auth_header, parse_tracker_fields_json, plan_sysml_edits, AlmConnectionProfile,
        AlmCredentials, AlmFieldInfo, AlmItemKind, AlmProviderKind, AlmRecord, AlmTrackerInfo,
        AppliedItemUpdate, ConflictResolution, SyncActionKind, SyncExecutionReport, SyncPlan,
        TrackerMapping,
    };
    use syssur_model::DefinitionGraph;

    fn cb_base_url(profile: &AlmConnectionProfile) -> Result<String, String> {
        let base = profile.base_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err("Codebeamer base URL cannot be empty".to_string());
        }
        Ok(base.to_string())
    }

    async fn cb_send_json(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<String, String> {
        let url = if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else {
            format!("{}{}", cb_base_url(profile)?, path)
        };
        let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
        if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
            headers.push((k, v));
        }
        let body_str = match body {
            Some(val) => {
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
                Some(serde_json::to_string(&val).map_err(|e| format!("Encode JSON failed: {e}"))?)
            }
            None => None,
        };
        let (_, resp_body, _) = host_http_fetch(method, &url, headers, body_str).await?;
        Ok(resp_body)
    }

    fn oslc_catalog_url(profile: &AlmConnectionProfile) -> Result<String, String> {
        let cat = profile
            .oslc_catalog_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(profile.base_url.trim());
        if cat.is_empty() {
            return Err("OSLC Catalog / Base URL cannot be empty".to_string());
        }
        Ok(cat.to_string())
    }

    async fn oslc_fetch_rdf(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        url: &str,
    ) -> Result<(String, Option<String>), String> {
        let mut headers = vec![
            (
                "Accept".to_string(),
                "application/ld+json, application/rdf+xml;q=0.9, text/turtle;q=0.8".to_string(),
            ),
            ("OSLC-Core-Version".to_string(), "2.0".to_string()),
        ];
        if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
            headers.push((k, v));
        }
        let (_, body, ctype) = host_http_fetch("GET", url, headers, None).await?;
        Ok((body, ctype))
    }

    async fn oslc_discover(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
    ) -> Result<OslcDiscovery, String> {
        let cat_url = oslc_catalog_url(profile)?;
        let (body, ctype) = oslc_fetch_rdf(profile, creds, &cat_url).await?;
        let mut disc = parse_oslc_catalog_and_sp(&body, ctype.as_deref());
        if disc.query_bases.is_empty() && !disc.service_provider_urls.is_empty() {
            for sp_url in disc.service_provider_urls.clone() {
                if let Ok((sp_body, sp_ctype)) = oslc_fetch_rdf(profile, creds, &sp_url).await {
                    let sp_disc = parse_oslc_catalog_and_sp(&sp_body, sp_ctype.as_deref());
                    disc.query_bases.extend(sp_disc.query_bases);
                    disc.creation_factories.extend(sp_disc.creation_factories);
                }
            }
        }
        Ok(disc)
    }

    pub async fn host_test_connection(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
    ) -> Result<(String, Vec<AlmTrackerInfo>), String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let path = match profile.project_id.as_deref().map(str::trim) {
                    Some(pid) if !pid.is_empty() => format!("/v3/projects/{pid}"),
                    _ => "/v3/projects".to_string(),
                };
                let body = cb_send_json(profile, creds, "GET", &path, None).await?;
                let val: Value = serde_json::from_str(&body)
                    .map_err(|e| format!("Invalid Codebeamer project response: {e}"))?;
                let status = if let Some(name) = val.get("name").and_then(Value::as_str) {
                    format!("Connected to Codebeamer project '{name}'")
                } else if let Some(arr) = val.as_array() {
                    format!("Connected to Codebeamer ({} projects visible)", arr.len())
                } else {
                    "Connected to Codebeamer REST API v3".to_string()
                };
                let trackers = if let Some(pid) = profile
                    .project_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    match cb_send_json(
                        profile,
                        creds,
                        "GET",
                        &format!("/v3/projects/{pid}/trackers"),
                        None,
                    )
                    .await
                    {
                        Ok(tbody) => parse_trackers_json(&tbody).map_err(|e| e.to_string())?,
                        Err(e) => return Err(format!("Failed to load Codebeamer trackers: {e}")),
                    }
                } else {
                    Vec::new()
                };
                Ok((status, trackers))
            }
            AlmProviderKind::Oslc => {
                let disc = oslc_discover(profile, creds).await?;
                let status = format!(
                    "Connected to OSLC endpoint ({} service providers, {} query capabilities)",
                    disc.service_provider_urls.len(),
                    disc.query_bases.len()
                );
                let trackers = if disc.query_bases.is_empty() {
                    vec![AlmTrackerInfo {
                        id: oslc_catalog_url(profile)?,
                        name: "OSLC Query Base".to_string(),
                        key: Some("OSLC".to_string()),
                        item_kind_hint: AlmItemKind::Requirement,
                    }]
                } else {
                    disc.query_bases
                        .into_iter()
                        .map(|(name, url)| AlmTrackerInfo {
                            id: url,
                            name,
                            key: Some("OSLC".to_string()),
                            item_kind_hint: AlmItemKind::Requirement,
                        })
                        .collect()
                };
                Ok((status, trackers))
            }
            AlmProviderKind::ReqIf => {
                Err("ReqIF uses local .reqif/.reqifz file upload rather than HTTP.".to_string())
            }
        }
    }

    pub async fn host_list_tracker_fields(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        tracker_id: &str,
    ) -> Result<Vec<AlmFieldInfo>, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let body = cb_send_json(
                    profile,
                    creds,
                    "GET",
                    &format!("/v3/trackers/{tid}/fields"),
                    None,
                )
                .await?;
                parse_tracker_fields_json(&body).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc | AlmProviderKind::ReqIf => Ok(Vec::new()),
        }
    }

    pub async fn host_fetch_items(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
    ) -> Result<Vec<AlmRecord>, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = mapping.tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let base = cb_base_url(profile)?;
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
                        match cb_send_json(profile, creds, "POST", "/v3/items/query", Some(payload))
                            .await
                        {
                            Ok(b) => b,
                            Err(err)
                                if err.starts_with("HTTP 404:") || err.starts_with("HTTP 405:") =>
                            {
                                use_rest_fallback = true;
                                cb_send_json(
                                    profile,
                                    creds,
                                    "GET",
                                    &format!(
                                        "/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"
                                    ),
                                    None,
                                )
                                .await?
                            }
                            Err(e) => return Err(e),
                        }
                    } else {
                        cb_send_json(
                            profile,
                            creds,
                            "GET",
                            &format!("/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"),
                            None,
                        )
                        .await?
                    };

                    let (mut batch, total) = parse_tracker_items_json(&body, &base, mapping)
                        .map_err(|e| e.to_string())?;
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
            AlmProviderKind::Oslc => {
                let query_url = if mapping.tracker_id.starts_with("http://")
                    || mapping.tracker_id.starts_with("https://")
                {
                    mapping.tracker_id.clone()
                } else {
                    let disc = oslc_discover(profile, creds).await?;
                    match disc.query_bases.first() {
                        Some((_, u)) => u.clone(),
                        None => oslc_catalog_url(profile)?,
                    }
                };
                let (body, ctype) = oslc_fetch_rdf(profile, creds, &query_url).await?;
                parse_oslc_resources(&body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF does not support HTTP fetch.".to_string()),
        }
    }

    async fn host_create_item(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = mapping.tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let base = cb_base_url(profile)?;
                let payload = encode_create_item_body(record, mapping);
                let resp = cb_send_json(
                    profile,
                    creds,
                    "POST",
                    &format!("/v3/trackers/{tid}/items"),
                    Some(payload),
                )
                .await?;
                parse_single_item_json(&resp, &base, mapping).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc => {
                let disc = oslc_discover(profile, creds).await?;
                let cf_url = disc
                    .creation_factories
                    .first()
                    .map(|(_, u)| u.clone())
                    .ok_or_else(|| {
                        "OSLC Service Provider exposes no CreationFactory".to_string()
                    })?;
                let mut headers = vec![
                    (
                        "Content-Type".to_string(),
                        "application/ld+json".to_string(),
                    ),
                    ("Accept".to_string(), "application/ld+json".to_string()),
                    ("OSLC-Core-Version".to_string(), "2.0".to_string()),
                ];
                if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
                    headers.push((k, v));
                }
                let body_str = serde_json::to_string(&encode_oslc_resource_jsonld(record))
                    .map_err(|e| format!("Encode OSLC JSON-LD failed: {e}"))?;
                let (_, resp_body, ctype) =
                    host_http_fetch("POST", &cf_url, headers, Some(body_str)).await?;
                parse_oslc_resources(&resp_body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .next()
                    .ok_or_else(|| "OSLC create returned no resource".to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF create not supported over HTTP".to_string()),
        }
    }

    async fn host_update_item(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let iid = record.external_id.trim();
                if iid.is_empty() {
                    return Err("Item external_id cannot be empty for update".to_string());
                }
                let base = cb_base_url(profile)?;
                let payload = encode_update_item_body(record, mapping);
                let resp = cb_send_json(
                    profile,
                    creds,
                    "PUT",
                    &format!("/v3/items/{iid}"),
                    Some(payload),
                )
                .await?;
                parse_single_item_json(&resp, &base, mapping).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc => {
                let target_url = record
                    .url
                    .clone()
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                    .ok_or_else(|| "OSLC update requires resource URL".to_string())?;
                let mut headers = vec![
                    (
                        "Content-Type".to_string(),
                        "application/ld+json".to_string(),
                    ),
                    ("Accept".to_string(), "application/ld+json".to_string()),
                    ("OSLC-Core-Version".to_string(), "2.0".to_string()),
                ];
                if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
                    headers.push((k, v));
                }
                let body_str = serde_json::to_string(&encode_oslc_resource_jsonld(record))
                    .map_err(|e| format!("Encode OSLC JSON-LD failed: {e}"))?;
                let (_, resp_body, ctype) =
                    host_http_fetch("PUT", &target_url, headers, Some(body_str)).await?;
                parse_oslc_resources(&resp_body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .next()
                    .ok_or_else(|| "OSLC update returned no resource".to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF update not supported over HTTP".to_string()),
        }
    }

    pub async fn host_execute_sync(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        files: &BTreeMap<String, String>,
        graph: &DefinitionGraph,
        mapping: &TrackerMapping,
        plan: &SyncPlan,
    ) -> Result<SyncExecutionReport, String> {
        let mut report = SyncExecutionReport::default();
        let mut local_updates = Vec::new();

        for item in &plan.items {
            if !item.selected || item.action == SyncActionKind::Unchanged {
                continue;
            }
            let effective = match item.action {
                SyncActionKind::Conflict => match item.resolution {
                    ConflictResolution::Skip => {
                        report.skipped += 1;
                        continue;
                    }
                    ConflictResolution::KeepLocal => SyncActionKind::PushUpdate,
                    ConflictResolution::TakeRemote => SyncActionKind::PullUpdate,
                },
                other => other,
            };

            match effective {
                SyncActionKind::PullCreate => {
                    if let Some(ref rem) = item.remote {
                        report.pulled_created += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: None,
                            element_span: None,
                            alm_meta_span: None,
                            is_usage: mapping.is_usage,
                            record: rem.clone(),
                            overwrite_content: true,
                        });
                    }
                }
                SyncActionKind::PullUpdate => {
                    if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                        report.pulled_updated += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: rem.clone(),
                            overwrite_content: true,
                        });
                    }
                }
                SyncActionKind::PushCreate => {
                    if let Some(loc) = &item.local {
                        let created =
                            host_create_item(profile, creds, mapping, &loc.record).await?;
                        report.pushed_created += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: created,
                            overwrite_content: false,
                        });
                    }
                }
                SyncActionKind::PushUpdate => {
                    if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                        let mut to_push = loc.record.clone();
                        to_push.external_id = rem.external_id.clone();
                        to_push.url = rem.url.clone().or(to_push.url);
                        let updated = host_update_item(profile, creds, mapping, &to_push).await?;
                        report.pushed_updated += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: updated,
                            overwrite_content: false,
                        });
                    }
                }
                SyncActionKind::Conflict | SyncActionKind::Unchanged => {}
            }
        }

        if !local_updates.is_empty() {
            report.text_edits =
                plan_sysml_edits(files, graph, mapping, profile.provider, &local_updates)
                    .map_err(|e| e.to_string())?;
        }
        Ok(report)
    }
}

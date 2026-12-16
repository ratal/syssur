use crate::{rbac, with_cors_and_identity, AppState, AuthenticatedUser};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use syssur_auth::{AccessPolicy, UserIdentity, WriteScope};
use syssur_lang::rdf::{
    export_oslc_compact_preview, export_single_resource_rdf, list_projected_resource_iris,
    query_oslc_resources, RdfFormat,
};
use syssur_lang::visibility::policy_filtered_graph;
use syssur_lang::SysmlEngine;
use syssur_model::DefinitionGraph;
use syssur_store::ProjectStore;

#[derive(Clone, Debug)]
pub(crate) enum TrsEventKind {
    Creation,
    Modification,
    Deletion,
}

#[derive(Clone, Debug)]
pub(crate) struct TrsChangeEvent {
    pub(crate) id: String,
    pub(crate) changed_iri: String,
    pub(crate) order: u64,
    pub(crate) kind: TrsEventKind,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TrsState {
    pub(crate) next_order: u64,
    pub(crate) events: Vec<TrsChangeEvent>,
    pub(crate) known_resources: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OslcContentFormat {
    Turtle,
    JsonLd,
    RdfXml,
    CompactXml,
}

fn negotiate_format(headers: &HeaderMap, allow_compact: bool) -> OslcContentFormat {
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if allow_compact && accept.contains("application/x-oslc-compact+xml") {
        return OslcContentFormat::CompactXml;
    }
    if accept.contains("application/ld+json") || accept.contains("application/json") {
        return OslcContentFormat::JsonLd;
    }
    if accept.contains("application/rdf+xml")
        || accept.contains("application/xml")
        || accept.contains("text/xml")
    {
        return OslcContentFormat::RdfXml;
    }
    OslcContentFormat::Turtle
}

fn format_to_rdf(fmt: OslcContentFormat) -> RdfFormat {
    match fmt {
        OslcContentFormat::JsonLd => RdfFormat::JsonLd,
        OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => RdfFormat::RdfXml,
        OslcContentFormat::Turtle => RdfFormat::Turtle,
    }
}

fn base_iri_for(headers: &HeaderMap, project_id: &str) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost:8090");
    format!("http://{host}/oslc/projects/{project_id}/resources")
}

fn origin_for(headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost:8090");
    format!("http://{host}")
}

fn oslc_response(
    status: StatusCode,
    content_type: &'static str,
    body: String,
    user: &crate::UserIdentity,
) -> Response {
    let mut resp = (status, [(header::CONTENT_TYPE, content_type)], body).into_response();
    let h = resp.headers_mut();
    h.insert("oslc-core-version", HeaderValue::from_static("2.0"));
    h.insert(header::VARY, HeaderValue::from_static("Accept"));
    with_cors_and_identity(resp, user)
}

pub(crate) async fn load_project_files(
    state: &AppState,
    project_id: &str,
) -> BTreeMap<String, String> {
    let room_opt = {
        let rooms = state.rooms.lock().await;
        rooms.get(project_id).cloned()
    };
    if let Some(room) = room_opt {
        let collab = room.collab.lock().await;
        collab.snapshot_texts()
    } else if let Ok(snaps) = state.store.list_files(project_id).await {
        snaps
            .into_iter()
            .map(|s| (s.file_path, s.content))
            .collect()
    } else {
        BTreeMap::new()
    }
}

pub(crate) async fn load_project_graph(state: &AppState, project_id: &str) -> DefinitionGraph {
    let files = load_project_files(state, project_id).await;
    SysmlEngine::parse_workspace(&files).graph
}

/// Loads `project_id`'s graph filtered through `user`'s effective RBAC/visibility policy
/// (`Deny` packages omitted, `BlackBox` packages redacted to their public interfaces).
pub(crate) async fn load_project_graph_for_user(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
) -> DefinitionGraph {
    let files = load_project_files(state, project_id).await;
    let raw_graph = SysmlEngine::parse_workspace(&files).graph;
    let policy = rbac::resolve_user_policy(state, project_id, user).await;
    policy_filtered_graph(&files, &BTreeMap::new(), &raw_graph, &policy).into_owned()
}

pub(crate) async fn record_trs_snapshot(
    state: &AppState,
    project_id: &str,
    graph: &DefinitionGraph,
    base_iri: &str,
) {
    let projected = list_projected_resource_iris(graph, Some(base_iri));
    let next_map: BTreeMap<String, String> = projected.into_iter().collect();
    let mut trs_all = state.trs_log.lock().await;
    let entry = trs_all.entry(project_id.to_string()).or_default();

    for (uuid, iri) in &next_map {
        entry.next_order += 1;
        let kind = if entry.known_resources.contains_key(uuid) {
            TrsEventKind::Modification
        } else {
            TrsEventKind::Creation
        };
        entry.events.push(TrsChangeEvent {
            id: format!("urn:syssur:trs:{project_id}:{}", entry.next_order),
            changed_iri: iri.clone(),
            order: entry.next_order,
            kind,
        });
    }
    let old_keys: Vec<(String, String)> = entry
        .known_resources
        .iter()
        .filter(|(u, _)| !next_map.contains_key(*u))
        .map(|(u, i)| (u.clone(), i.clone()))
        .collect();
    for (_uuid, old_iri) in old_keys {
        entry.next_order += 1;
        entry.events.push(TrsChangeEvent {
            id: format!("urn:syssur:trs:{project_id}:{}", entry.next_order),
            changed_iri: old_iri,
            order: entry.next_order,
            kind: TrsEventKind::Deletion,
        });
    }
    entry.known_resources = next_map;
}

pub(crate) async fn get_oslc_catalog(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let origin = origin_for(&headers);
    let mut project_ids: Vec<String> = {
        let rooms = state.rooms.lock().await;
        rooms.keys().cloned().collect()
    };
    if project_ids.is_empty() {
        project_ids.push("default".to_string());
    }
    project_ids.sort();
    project_ids.dedup();

    let fmt = negotiate_format(&headers, false);
    match fmt {
        OslcContentFormat::JsonLd => {
            let sps: Vec<_> = project_ids
                .iter()
                .map(|pid| {
                    json!({
                        "@id": format!("{origin}/oslc/projects/{pid}/sp"),
                        "@type": "oslc:ServiceProvider",
                        "dcterms:title": format!("Syssur SysML v2 Project: {pid}")
                    })
                })
                .collect();
            let doc = json!({
                "@context": {
                    "dcterms": "http://purl.org/dc/terms/",
                    "oslc": "http://open-services.net/ns/core#"
                },
                "@id": format!("{origin}/oslc/catalog"),
                "@type": "oslc:ServiceProviderCatalog",
                "dcterms:title": "Syssur OSLC Service Provider Catalog",
                "oslc:serviceProvider": sps
            });
            oslc_response(
                StatusCode::OK,
                "application/ld+json",
                serde_json::to_string_pretty(&doc).unwrap_or_default(),
                &user,
            )
        }
        OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => {
            let mut xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                 xmlns:dcterms=\"http://purl.org/dc/terms/\" \
                 xmlns:oslc=\"http://open-services.net/ns/core#\">\n  \
                 <oslc:ServiceProviderCatalog rdf:about=\"{origin}/oslc/catalog\">\n    \
                   <dcterms:title>Syssur OSLC Service Provider Catalog</dcterms:title>\n"
            );
            for pid in &project_ids {
                xml.push_str(&format!(
                    "    <oslc:serviceProvider rdf:resource=\"{origin}/oslc/projects/{pid}/sp\"/>\n"
                ));
            }
            xml.push_str("  </oslc:ServiceProviderCatalog>\n</rdf:RDF>\n");
            oslc_response(StatusCode::OK, "application/rdf+xml", xml, &user)
        }
        OslcContentFormat::Turtle => {
            let mut ttl = format!(
                "@prefix dcterms: <http://purl.org/dc/terms/> .\n\
                 @prefix oslc: <http://open-services.net/ns/core#> .\n\n\
                 <{origin}/oslc/catalog>\n    a oslc:ServiceProviderCatalog ;\n    \
                 dcterms:title \"Syssur OSLC Service Provider Catalog\" ;\n"
            );
            let links: Vec<String> = project_ids
                .iter()
                .map(|pid| format!("<{origin}/oslc/projects/{pid}/sp>"))
                .collect();
            ttl.push_str(&format!(
                "    oslc:serviceProvider {} .\n",
                links.join(", ")
            ));
            oslc_response(StatusCode::OK, "text/turtle; charset=utf-8", ttl, &user)
        }
    }
}

pub(crate) async fn get_oslc_service_provider(
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let origin = origin_for(&headers);
    let sp_url = format!("{origin}/oslc/projects/{project_id}/sp");
    let query_url = format!("{origin}/oslc/projects/{project_id}/query");
    let trs_url = format!("{origin}/oslc/projects/{project_id}/trs");
    let select_dlg_url = format!("{origin}/oslc/projects/{project_id}/dialogs/select");
    let create_dlg_url = format!("{origin}/oslc/projects/{project_id}/dialogs/create");

    match negotiate_format(&headers, false) {
        OslcContentFormat::JsonLd => {
            let doc = json!({
                "@context": {
                    "dcterms": "http://purl.org/dc/terms/",
                    "oslc": "http://open-services.net/ns/core#",
                    "oslc_rm": "http://open-services.net/ns/rm#",
                    "oslc_am": "http://open-services.net/ns/am#",
                    "trs": "http://open-services.net/ns/core/trs#"
                },
                "@id": sp_url,
                "@type": "oslc:ServiceProvider",
                "dcterms:title": format!("Syssur Project '{project_id}'"),
                "oslc:service": [
                    {
                        "@type": "oslc:Service",
                        "oslc:domain": { "@id": "http://open-services.net/ns/rm#" },
                        "oslc:queryCapability": {
                            "@type": "oslc:QueryCapability",
                            "dcterms:title": "Requirements & Constraints Query",
                            "oslc:queryBase": { "@id": query_url },
                            "oslc:resourceType": [
                                { "@id": "http://open-services.net/ns/rm#Requirement" },
                                { "@id": "https://www.omg.org/spec/SysML/2.0/ConstraintDefinition" }
                            ]
                        },
                        "oslc:selectionDialog": {
                            "@type": "oslc:Dialog",
                            "dcterms:title": "Select SysML v2 Element",
                            "oslc:dialog": { "@id": select_dlg_url },
                            "oslc:hintWidth": "640px",
                            "oslc:hintHeight": "480px",
                            "oslc:resourceType": [
                                { "@id": "http://open-services.net/ns/rm#Requirement" },
                                { "@id": "https://www.omg.org/spec/SysML/2.0/ConstraintDefinition" },
                                { "@id": "http://open-services.net/ns/am#Resource" }
                            ]
                        },
                        "oslc:creationDialog": {
                            "@type": "oslc:Dialog",
                            "dcterms:title": "Create SysML v2 Requirement / Constraint",
                            "oslc:dialog": { "@id": create_dlg_url },
                            "oslc:hintWidth": "560px",
                            "oslc:hintHeight": "460px",
                            "oslc:resourceType": [
                                { "@id": "http://open-services.net/ns/rm#Requirement" },
                                { "@id": "https://www.omg.org/spec/SysML/2.0/ConstraintDefinition" }
                            ]
                        }
                    },
                    {
                        "@type": "oslc:Service",
                        "oslc:domain": { "@id": "http://open-services.net/ns/am#" },
                        "oslc:queryCapability": {
                            "@type": "oslc:QueryCapability",
                            "dcterms:title": "Architecture & Constraints Query",
                            "oslc:queryBase": { "@id": query_url },
                            "oslc:resourceType": { "@id": "http://open-services.net/ns/am#Resource" }
                        }
                    }
                ],
                "trs:trackedResourceSet": { "@id": trs_url }
            });
            oslc_response(
                StatusCode::OK,
                "application/ld+json",
                serde_json::to_string_pretty(&doc).unwrap_or_default(),
                &user,
            )
        }
        OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => {
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                 xmlns:dcterms=\"http://purl.org/dc/terms/\" \
                 xmlns:oslc=\"http://open-services.net/ns/core#\" \
                 xmlns:trs=\"http://open-services.net/ns/core/trs#\">\n  \
                 <oslc:ServiceProvider rdf:about=\"{sp_url}\">\n    \
                   <dcterms:title>Syssur Project {project_id}</dcterms:title>\n    \
                   <oslc:service><oslc:Service>\n      \
                     <oslc:domain rdf:resource=\"http://open-services.net/ns/rm#\"/>\n      \
                     <oslc:queryCapability><oslc:QueryCapability>\n        \
                       <dcterms:title>Requirements &amp; Constraints Query</dcterms:title>\n        \
                       <oslc:queryBase rdf:resource=\"{query_url}\"/>\n      \
                     </oslc:QueryCapability></oslc:queryCapability>\n      \
                     <oslc:selectionDialog><oslc:Dialog>\n        \
                       <dcterms:title>Select SysML v2 Element</dcterms:title>\n        \
                       <oslc:dialog rdf:resource=\"{select_dlg_url}\"/>\n        \
                       <oslc:hintWidth>640px</oslc:hintWidth>\n        \
                       <oslc:hintHeight>480px</oslc:hintHeight>\n      \
                     </oslc:Dialog></oslc:selectionDialog>\n      \
                     <oslc:creationDialog><oslc:Dialog>\n        \
                       <dcterms:title>Create SysML v2 Requirement / Constraint</dcterms:title>\n        \
                       <oslc:dialog rdf:resource=\"{create_dlg_url}\"/>\n        \
                       <oslc:hintWidth>560px</oslc:hintWidth>\n        \
                       <oslc:hintHeight>460px</oslc:hintHeight>\n      \
                     </oslc:Dialog></oslc:creationDialog>\n    \
                   </oslc:Service></oslc:service>\n    \
                   <trs:trackedResourceSet rdf:resource=\"{trs_url}\"/>\n  \
                 </oslc:ServiceProvider>\n</rdf:RDF>\n"
            );
            oslc_response(StatusCode::OK, "application/rdf+xml", xml, &user)
        }
        OslcContentFormat::Turtle => {
            let ttl = format!(
                "@prefix dcterms: <http://purl.org/dc/terms/> .\n\
                 @prefix oslc: <http://open-services.net/ns/core#> .\n\
                 @prefix trs: <http://open-services.net/ns/core/trs#> .\n\n\
                 <{sp_url}>\n    a oslc:ServiceProvider ;\n    \
                 dcterms:title \"Syssur Project '{project_id}'\" ;\n    \
                 trs:trackedResourceSet <{trs_url}> ;\n    \
                 oslc:service [\n        a oslc:Service ;\n        \
                 oslc:domain <http://open-services.net/ns/rm#> ;\n        \
                 oslc:queryCapability [\n            a oslc:QueryCapability ;\n            \
                 dcterms:title \"Requirements & Constraints Query\" ;\n            \
                 oslc:queryBase <{query_url}> ;\n        ] ;\n        \
                 oslc:selectionDialog [\n            a oslc:Dialog ;\n            \
                 dcterms:title \"Select SysML v2 Element\" ;\n            \
                 oslc:dialog <{select_dlg_url}> ;\n            \
                 oslc:hintWidth \"640px\" ;\n            \
                 oslc:hintHeight \"480px\" ;\n        ] ;\n        \
                 oslc:creationDialog [\n            a oslc:Dialog ;\n            \
                 dcterms:title \"Create SysML v2 Requirement / Constraint\" ;\n            \
                 oslc:dialog <{create_dlg_url}> ;\n            \
                 oslc:hintWidth \"560px\" ;\n            \
                 oslc:hintHeight \"460px\" ;\n        ] ;\n    ] .\n"
            );
            oslc_response(StatusCode::OK, "text/turtle; charset=utf-8", ttl, &user)
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct OslcQueryParams {
    #[serde(rename = "oslc.where")]
    pub(crate) oslc_where: Option<String>,
    #[serde(rename = "oslc.select")]
    pub(crate) oslc_select: Option<String>,
}

pub(crate) async fn get_oslc_query(
    Path(project_id): Path<String>,
    Query(q): Query<OslcQueryParams>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let graph = load_project_graph_for_user(&state, &project_id, &user).await;
    let base = base_iri_for(&headers, &project_id);
    let fmt = negotiate_format(&headers, false);
    match query_oslc_resources(
        &graph,
        Some(&base),
        q.oslc_where.as_deref(),
        q.oslc_select.as_deref(),
        format_to_rdf(fmt),
    ) {
        Ok(body) => {
            let ctype = match fmt {
                OslcContentFormat::JsonLd => "application/ld+json",
                OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => "application/rdf+xml",
                OslcContentFormat::Turtle => "text/turtle; charset=utf-8",
            };
            oslc_response(StatusCode::OK, ctype, body, &user)
        }
        Err(err) => with_cors_and_identity(
            (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
            &user,
        ),
    }
}

pub(crate) async fn get_oslc_resource(
    Path((project_id, uuid)): Path<(String, String)>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let graph = load_project_graph_for_user(&state, &project_id, &user).await;
    let base = base_iri_for(&headers, &project_id);
    let fmt = negotiate_format(&headers, true);

    if fmt == OslcContentFormat::CompactXml {
        return match export_oslc_compact_preview(&graph, Some(&base), &uuid) {
            Some(xml) => {
                oslc_response(StatusCode::OK, "application/x-oslc-compact+xml", xml, &user)
            }
            None => with_cors_and_identity(
                (StatusCode::NOT_FOUND, "Resource not found").into_response(),
                &user,
            ),
        };
    }

    match export_single_resource_rdf(&graph, Some(&base), &uuid, format_to_rdf(fmt)) {
        Some(body) => {
            let ctype = match fmt {
                OslcContentFormat::JsonLd => "application/ld+json",
                OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => "application/rdf+xml",
                OslcContentFormat::Turtle => "text/turtle; charset=utf-8",
            };
            oslc_response(StatusCode::OK, ctype, body, &user)
        }
        None => with_cors_and_identity(
            (StatusCode::NOT_FOUND, "Resource not found").into_response(),
            &user,
        ),
    }
}

pub(crate) async fn get_oslc_trs(
    Path(project_id): Path<String>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let origin = origin_for(&headers);
    let base_iri = base_iri_for(&headers, &project_id);
    {
        let already_init = state.trs_log.lock().await.contains_key(&project_id);
        if !already_init {
            let graph = load_project_graph(&state, &project_id).await;
            record_trs_snapshot(&state, &project_id, &graph, &base_iri).await;
        }
    }

    let trs_url = format!("{origin}/oslc/projects/{project_id}/trs");
    let trs_base = format!("{trs_url}/base");
    let trs_log = format!("{trs_url}/changelog");
    let events_count = state
        .trs_log
        .lock()
        .await
        .get(&project_id)
        .map(|s| s.events.len())
        .unwrap_or(0);

    match negotiate_format(&headers, false) {
        OslcContentFormat::JsonLd => {
            let doc = json!({
                "@context": {
                    "trs": "http://open-services.net/ns/core/trs#"
                },
                "@id": trs_url,
                "@type": "trs:TrackedResourceSet",
                "trs:base": { "@id": trs_base },
                "trs:changeLog": {
                    "@id": trs_log,
                    "@type": "trs:ChangeLog",
                    "syssur:eventCount": events_count
                }
            });
            oslc_response(
                StatusCode::OK,
                "application/ld+json",
                serde_json::to_string_pretty(&doc).unwrap_or_default(),
                &user,
            )
        }
        OslcContentFormat::RdfXml | OslcContentFormat::CompactXml => {
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                 xmlns:trs=\"http://open-services.net/ns/core/trs#\">\n  \
                 <trs:TrackedResourceSet rdf:about=\"{trs_url}\">\n    \
                   <trs:base rdf:resource=\"{trs_base}\"/>\n    \
                   <trs:changeLog rdf:resource=\"{trs_log}\"/>\n  \
                 </trs:TrackedResourceSet>\n</rdf:RDF>\n"
            );
            oslc_response(StatusCode::OK, "application/rdf+xml", xml, &user)
        }
        OslcContentFormat::Turtle => {
            let ttl = format!(
                "@prefix trs: <http://open-services.net/ns/core/trs#> .\n\n\
                 <{trs_url}>\n    a trs:TrackedResourceSet ;\n    \
                 trs:base <{trs_base}> ;\n    trs:changeLog <{trs_log}> .\n"
            );
            oslc_response(StatusCode::OK, "text/turtle; charset=utf-8", ttl, &user)
        }
    }
}

pub(crate) async fn get_oslc_trs_base(
    Path(project_id): Path<String>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let origin = origin_for(&headers);
    let base_iri = base_iri_for(&headers, &project_id);
    let graph = load_project_graph_for_user(&state, &project_id, &user).await;
    let pairs = list_projected_resource_iris(&graph, Some(&base_iri));
    let base_url = format!("{origin}/oslc/projects/{project_id}/trs/base");
    let cutoff = state
        .trs_log
        .lock()
        .await
        .get(&project_id)
        .and_then(|s| s.events.last().map(|e| e.id.clone()))
        .unwrap_or_else(|| "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil".to_string());

    let members: Vec<_> = pairs.iter().map(|(_, iri)| json!({ "@id": iri })).collect();
    let doc = json!({
        "@context": {
            "rdfs": "http://www.w3.org/2000/01/rdf-schema#",
            "trs": "http://open-services.net/ns/core/trs#"
        },
        "@id": base_url,
        "@type": "trs:Base",
        "trs:cutoffEvent": { "@id": cutoff },
        "rdfs:member": members
    });
    oslc_response(
        StatusCode::OK,
        "application/ld+json",
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
        &user,
    )
}

pub(crate) async fn get_oslc_trs_changelog(
    Path(project_id): Path<String>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let origin = origin_for(&headers);
    let base_iri = base_iri_for(&headers, &project_id);
    let already_init = state.trs_log.lock().await.contains_key(&project_id);
    if !already_init {
        let graph = load_project_graph(&state, &project_id).await;
        record_trs_snapshot(&state, &project_id, &graph, &base_iri).await;
    }
    let log_url = format!("{origin}/oslc/projects/{project_id}/trs/changelog");
    let visible_graph = load_project_graph_for_user(&state, &project_id, &user).await;
    let visible_iris: HashSet<String> =
        list_projected_resource_iris(&visible_graph, Some(&base_iri))
            .into_iter()
            .map(|(_, iri)| iri)
            .collect();
    let events: Vec<_> = {
        let trs_all = state.trs_log.lock().await;
        trs_all
            .get(&project_id)
            .map(|s| {
                s.events
                    .iter()
                    .filter(|ev| {
                        matches!(ev.kind, TrsEventKind::Deletion)
                            || visible_iris.contains(&ev.changed_iri)
                    })
                    .rev()
                    .map(|ev| {
                        let ty = match ev.kind {
                            TrsEventKind::Creation => "trs:Creation",
                            TrsEventKind::Modification => "trs:Modification",
                            TrsEventKind::Deletion => "trs:Deletion",
                        };
                        json!({
                            "@id": ev.id,
                            "@type": ty,
                            "trs:changed": { "@id": ev.changed_iri },
                            "trs:order": ev.order
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let doc = json!({
        "@context": {
            "trs": "http://open-services.net/ns/core/trs#"
        },
        "@id": log_url,
        "@type": "trs:ChangeLog",
        "trs:change": events
    });
    oslc_response(
        StatusCode::OK,
        "application/ld+json",
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
        &user,
    )
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sanitize_sysml_ident(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("E_{trimmed}")
    } else {
        trimmed
    }
}

pub(crate) async fn get_oslc_selection_dialog(
    Path(project_id): Path<String>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
) -> Response {
    let graph = load_project_graph_for_user(&state, &project_id, &user).await;
    let base = base_iri_for(&headers, &project_id);

    let mut items = Vec::new();
    for (id, r) in &graph.requirements {
        let Some(uuid) = graph.element_uuids.get(id) else {
            continue;
        };
        items.push(json!({
            "label": r.short_id.as_deref().map(|s| format!("[{s}] {}", r.name)).unwrap_or_else(|| r.name.clone()),
            "uri": format!("{base}/{uuid}"),
            "kind": "requirement",
            "qualifiedName": id.as_str(),
            "doc": r.doc.as_deref().unwrap_or(""),
        }));
    }
    for (id, elem) in &graph.generic_elements {
        if !matches!(
            elem.kind,
            syssur_model::SysmlElementKind::Constraint
                | syssur_model::SysmlElementKind::AssertConstraint
        ) {
            continue;
        }
        let Some(uuid) = graph.element_uuids.get(id) else {
            continue;
        };
        items.push(json!({
            "label": elem.name.clone(),
            "uri": format!("{base}/{uuid}"),
            "kind": "constraint",
            "qualifiedName": id.as_str(),
            "doc": elem.doc.as_deref().or(elem.result_expr.as_deref()).unwrap_or(""),
        }));
    }
    for (id, pd) in &graph.part_defs {
        let Some(uuid) = graph.element_uuids.get(id) else {
            continue;
        };
        items.push(json!({
            "label": pd.name.clone(),
            "uri": format!("{base}/{uuid}"),
            "kind": "part",
            "qualifiedName": id.as_str(),
            "doc": "",
        }));
    }

    let items_json = serde_json::to_string(&items)
        .unwrap_or_else(|_| "[]".to_string())
        .replace("</", "<\\/");
    let safe_project = escape_html(&project_id);

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<title>Syssur OSLC Selection Dialog — {safe_project}</title>
<style>
  body {{ font-family: system-ui, sans-serif; margin: 0; padding: 16px; background: #0f172a; color: #e2e8f0; }}
  h2 {{ margin: 0 0 12px 0; font-size: 16px; }}
  .controls {{ display: flex; gap: 8px; margin-bottom: 10px; }}
  input, select {{ background: #1e293b; color: #e2e8f0; border: 1px solid #334155; border-radius: 6px; padding: 6px 8px; }}
  input {{ flex: 1; }}
  .list {{ max-height: 310px; overflow-y: auto; border: 1px solid #334155; border-radius: 6px; padding: 6px; background: #111827; }}
  .row {{ display: flex; align-items: flex-start; gap: 8px; padding: 6px; border-bottom: 1px solid #1e293b; cursor: pointer; }}
  .row:last-child {{ border-bottom: none; }}
  .badge {{ font-size: 11px; padding: 2px 6px; border-radius: 4px; background: #1d4ed8; color: #fff; }}
  .qname {{ font-size: 11px; color: #94a3b8; }}
  .actions {{ display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px; }}
  button {{ border: none; border-radius: 6px; padding: 8px 14px; cursor: pointer; font-weight: 600; }}
  .primary {{ background: #2563eb; color: #fff; }}
  .secondary {{ background: #334155; color: #e2e8f0; }}
</style>
</head>
<body>
<h2>Select SysML v2 Resource ({safe_project})</h2>
<div class="controls">
  <input id="q" type="text" placeholder="Filter by name, ID, or qualified name...">
  <select id="kind">
    <option value="all">All kinds</option>
    <option value="requirement">Requirements</option>
    <option value="constraint">Constraints</option>
    <option value="part">Parts</option>
  </select>
</div>
<div id="list" class="list"></div>
<div class="actions">
  <button class="secondary" onclick="cancelDialog()">Cancel</button>
  <button class="primary" onclick="confirmSelection()">Select</button>
</div>
<script>
const ITEMS = {items_json};
const qEl = document.getElementById('q');
const kindEl = document.getElementById('kind');
const listEl = document.getElementById('list');
function render() {{
  const q = qEl.value.trim().toLowerCase();
  const k = kindEl.value;
  listEl.innerHTML = '';
  ITEMS.filter(it => (k === 'all' || it.kind === k) && (!q || it.label.toLowerCase().includes(q) || it.qualifiedName.toLowerCase().includes(q))).forEach((it, idx) => {{
    const row = document.createElement('label');
    row.className = 'row';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.value = it.uri;
    cb.dataset.label = it.label;
    row.appendChild(cb);
    const meta = document.createElement('div');
    const title = document.createElement('div');
    const badge = document.createElement('span');
    badge.className = 'badge';
    badge.textContent = it.kind;
    title.appendChild(badge);
    title.appendChild(document.createTextNode(' ' + it.label));
    const qn = document.createElement('div');
    qn.className = 'qname';
    qn.textContent = it.qualifiedName;
    meta.appendChild(title);
    meta.appendChild(qn);
    row.appendChild(meta);
    listEl.appendChild(row);
  }});
}}
function sendOslcResponse(results) {{
  const payload = 'oslc-response:' + JSON.stringify({{ 'oslc:results': results }});
  if (window.location.search.includes('oslc.protocol=windowName')) {{
    window.name = payload;
  }} else if (window.parent && window.parent !== window) {{
    window.parent.postMessage(payload, '*');
  }} else if (window.opener) {{
    window.opener.postMessage(payload, '*');
  }}
}}
function confirmSelection() {{
  const checked = Array.from(listEl.querySelectorAll('input[type="checkbox"]:checked')).map(cb => ({{
    'oslc:label': cb.dataset.label,
    'rdf:resource': cb.value
  }}));
  sendOslcResponse(checked);
}}
function cancelDialog() {{ sendOslcResponse([]); }}
qEl.addEventListener('input', render);
kindEl.addEventListener('change', render);
render();
</script>
</body>
</html>"#
    );

    oslc_response(StatusCode::OK, "text/html; charset=utf-8", html, &user)
}

#[derive(Deserialize)]
pub(crate) struct OslcCreateDialogRequest {
    #[serde(default = "default_create_kind")]
    pub(crate) kind: String,
    #[serde(default = "default_create_file")]
    pub(crate) file: String,
    #[serde(default = "default_create_package")]
    pub(crate) package: String,
    #[serde(default)]
    pub(crate) short_id: Option<String>,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) doc: Option<String>,
    #[serde(default)]
    pub(crate) require_constraint: Option<String>,
    #[serde(default)]
    pub(crate) assume_constraint: Option<String>,
    #[serde(default)]
    pub(crate) constraint_expr: Option<String>,
}

fn default_create_kind() -> String {
    "requirement".to_string()
}

fn default_create_file() -> String {
    "requirements.sysml".to_string()
}

fn default_create_package() -> String {
    "Requirements".to_string()
}

pub(crate) async fn get_oslc_creation_dialog(
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let safe_project = escape_html(&project_id);
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<title>Syssur OSLC Creation Dialog — {safe_project}</title>
<style>
  body {{ font-family: system-ui, sans-serif; margin: 0; padding: 16px; background: #0f172a; color: #e2e8f0; }}
  h2 {{ margin: 0 0 12px 0; font-size: 16px; }}
  label {{ display: block; font-size: 12px; color: #94a3b8; margin-top: 8px; }}
  input, select, textarea {{ width: 100%; box-sizing: border-box; background: #1e293b; color: #e2e8f0; border: 1px solid #334155; border-radius: 6px; padding: 6px 8px; margin-top: 3px; }}
  .actions {{ display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }}
  button {{ border: none; border-radius: 6px; padding: 8px 14px; cursor: pointer; font-weight: 600; }}
  .primary {{ background: #2563eb; color: #fff; }}
  .secondary {{ background: #334155; color: #e2e8f0; }}
</style>
</head>
<body>
<h2>Create SysML v2 Resource ({safe_project})</h2>
<form id="createForm">
  <label>Kind <select name="kind"><option value="requirement">Requirement</option><option value="constraint">Constraint</option></select></label>
  <label>Target File <input name="file" value="requirements.sysml"></label>
  <label>Target Package <input name="package" value="Requirements"></label>
  <label>Short ID (optional) <input name="short_id" placeholder="REQ-100"></label>
  <label>Name <input name="name" required placeholder="BrakeActuationTime"></label>
  <label>Documentation <textarea name="doc" rows="2"></textarea></label>
  <label>Require Constraint Expression <input name="require_constraint" placeholder="brakeLatencyMs &lt;= 80.0"></label>
  <label>Constraint Expression (for constraint) <input name="constraint_expr" placeholder="massKg &lt;= 450.0"></label>
  <div class="actions">
    <button type="button" class="secondary" onclick="cancelCreate()">Cancel</button>
    <button type="submit" class="primary">Create</button>
  </div>
</form>
<script>
const form = document.getElementById('createForm');
form.addEventListener('submit', async (ev) => {{
  ev.preventDefault();
  const data = Object.fromEntries(new FormData(form).entries());
  const resp = await fetch(window.location.pathname, {{
    method: 'POST',
    headers: {{ 'Content-Type': 'application/json' }},
    body: JSON.stringify(data)
  }});
  const json = await resp.json();
  const payload = 'oslc-response:' + JSON.stringify(json);
  if (window.parent && window.parent !== window) window.parent.postMessage(payload, '*');
  else if (window.opener) window.opener.postMessage(payload, '*');
}});
function cancelCreate() {{
  const payload = 'oslc-response:' + JSON.stringify({{ 'oslc:results': [] }});
  if (window.parent && window.parent !== window) window.parent.postMessage(payload, '*');
}}
</script>
</body>
</html>"#
    );

    oslc_response(StatusCode::OK, "text/html; charset=utf-8", html, &user)
}

fn find_matching_brace(text: &str, open_idx: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub(crate) async fn post_oslc_creation_dialog(
    Path(project_id): Path<String>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    headers: HeaderMap,
    Json(req): Json<OslcCreateDialogRequest>,
) -> Response {
    let is_constraint = req.kind.trim().eq_ignore_ascii_case("constraint");
    let ident = sanitize_sysml_ident(
        &req.name,
        if is_constraint {
            "NewConstraint"
        } else {
            "NewRequirement"
        },
    );
    let pkg = sanitize_sysml_ident(&req.package, "Requirements");
    let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
    let write_scope = if is_constraint {
        WriteScope::General
    } else {
        WriteScope::VerificationOnly
    };
    if let Err(msg) = policy.can_write(Some(&pkg), write_scope) {
        return rbac::forbidden_response(
            &state,
            &project_id,
            &user,
            policy.role,
            "oslc.create",
            &pkg,
            &msg,
        )
        .await;
    }
    rbac::record_audit(
        &state,
        rbac::AuditEvent {
            project_id: &project_id,
            user: &user,
            role: policy.role,
            action: "oslc.create",
            target: &format!("{pkg}::{ident}"),
            outcome: "allowed",
            detail: if is_constraint {
                "OSLC creation dialog constraint"
            } else {
                "OSLC creation dialog requirement"
            },
        },
    )
    .await;
    let file = if req.file.trim().is_empty() {
        "requirements.sysml".to_string()
    } else {
        req.file.trim().to_string()
    };

    let header_name = match req
        .short_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sid) => format!("<'{sid}'> {ident}"),
        None => ident.clone(),
    };
    let doc_line = req
        .doc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|d| format!("        doc /* {} */\n", d.replace("*/", "* /")))
        .unwrap_or_default();

    let snippet = if is_constraint {
        let expr_line = req
            .constraint_expr
            .as_deref()
            .or(req.require_constraint.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|e| format!("        {e};\n"))
            .unwrap_or_default();
        if doc_line.is_empty() && expr_line.is_empty() {
            format!("    constraint {header_name};\n")
        } else {
            format!("    constraint {header_name} {{\n{doc_line}{expr_line}    }}\n")
        }
    } else {
        let req_line = req
            .require_constraint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|e| format!("        require constraint {{ {e}; }}\n"))
            .unwrap_or_default();
        let assume_line = req
            .assume_constraint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|e| format!("        assume constraint {{ {e}; }}\n"))
            .unwrap_or_default();
        if doc_line.is_empty() && req_line.is_empty() && assume_line.is_empty() {
            format!("    requirement {header_name};\n")
        } else {
            format!("    requirement {header_name} {{\n{doc_line}{req_line}{assume_line}    }}\n")
        }
    };

    let room = crate::get_or_load_room(&state, &project_id).await;
    let current_text = {
        let collab = room.collab.lock().await;
        collab
            .files
            .get(&file)
            .map(|d| d.text())
            .unwrap_or_default()
    };

    let pkg_decl = format!("package {pkg}");
    let next_text = if let Some(pos) = current_text.find(&pkg_decl) {
        if let Some(rel_open) = current_text[pos..].find('{') {
            let open_idx = pos + rel_open;
            if let Some(close_idx) = find_matching_brace(&current_text, open_idx) {
                let mut out = String::with_capacity(current_text.len() + snippet.len() + 2);
                out.push_str(&current_text[..close_idx]);
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&snippet);
                out.push_str(&current_text[close_idx..]);
                out
            } else {
                format!("{current_text}\n{snippet}")
            }
        } else {
            format!("{current_text}\npackage {pkg} {{\n{snippet}}}\n")
        }
    } else {
        let mut prefix = current_text;
        if !prefix.is_empty() && !prefix.ends_with('\n') {
            prefix.push('\n');
        }
        format!("{prefix}package {pkg} {{\n{snippet}}}\n")
    };

    let base = base_iri_for(&headers, &project_id);
    if let Err(err) = crate::apply_file_updates_to_room(
        &state,
        &project_id,
        &[(file, next_text)],
        &base,
        false,
        &user.subject,
        &format!("OSLC create {ident}"),
    )
    .await
    {
        return with_cors_and_identity(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err })),
            )
                .into_response(),
            &user,
        );
    }

    let graph = load_project_graph(&state, &project_id).await;
    let qn = syssur_model::ElementId::new(format!("{pkg}::{ident}"));
    let uuid = graph
        .element_uuids
        .get(&qn)
        .cloned()
        .or_else(|| {
            graph
                .element_uuids
                .iter()
                .find(|(k, _)| k.short_name() == ident)
                .map(|(_, u)| u.clone())
        })
        .unwrap_or_else(|| ident.clone());
    let resource_uri = format!("{base}/{uuid}");
    let doc = json!({
        "oslc:results": [
            {
                "oslc:label": ident,
                "rdf:resource": resource_uri,
            }
        ]
    });
    oslc_response(
        StatusCode::CREATED,
        "application/json",
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
        &user,
    )
}

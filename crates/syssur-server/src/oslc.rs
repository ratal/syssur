use crate::{with_cors_and_identity, AppState, AuthenticatedUser};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use syssur_lang::rdf::{
    export_oslc_compact_preview, export_single_resource_rdf, list_projected_resource_iris,
    query_oslc_resources, RdfFormat,
};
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

pub(crate) async fn load_project_graph(state: &AppState, project_id: &str) -> DefinitionGraph {
    let room_opt = {
        let rooms = state.rooms.lock().await;
        rooms.get(project_id).cloned()
    };
    let files: BTreeMap<String, String> = if let Some(room) = room_opt {
        let collab = room.collab.lock().await;
        collab.snapshot_texts()
    } else if let Ok(snaps) = state.store.list_files(project_id).await {
        snaps
            .into_iter()
            .map(|s| (s.file_path, s.content))
            .collect()
    } else {
        BTreeMap::new()
    };
    SysmlEngine::parse_workspace(&files).graph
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
            ttl.push_str(&format!("    oslc:serviceProvider {} .\n", links.join(", ")));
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
                     </oslc:QueryCapability></oslc:queryCapability>\n    \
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
                 oslc:queryBase <{query_url}> ;\n        ] ;\n    ] .\n"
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
    let graph = load_project_graph(&state, &project_id).await;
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
    let graph = load_project_graph(&state, &project_id).await;
    let base = base_iri_for(&headers, &project_id);
    let fmt = negotiate_format(&headers, true);

    if fmt == OslcContentFormat::CompactXml {
        return match export_oslc_compact_preview(&graph, Some(&base), &uuid) {
            Some(xml) => oslc_response(StatusCode::OK, "application/x-oslc-compact+xml", xml, &user),
            None => with_cors_and_identity((StatusCode::NOT_FOUND, "Resource not found").into_response(), &user),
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
        None => with_cors_and_identity((StatusCode::NOT_FOUND, "Resource not found").into_response(), &user),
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
    let graph = load_project_graph(&state, &project_id).await;
    let pairs = list_projected_resource_iris(&graph, Some(&base_iri));
    let base_url = format!("{origin}/oslc/projects/{project_id}/trs/base");
    let cutoff = state
        .trs_log
        .lock()
        .await
        .get(&project_id)
        .and_then(|s| s.events.last().map(|e| e.id.clone()))
        .unwrap_or_else(|| "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil".to_string());

    let members: Vec<_> = pairs
        .iter()
        .map(|(_, iri)| json!({ "@id": iri }))
        .collect();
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
    let events: Vec<_> = {
        let trs_all = state.trs_log.lock().await;
        trs_all
            .get(&project_id)
            .map(|s| {
                s.events
                    .iter()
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

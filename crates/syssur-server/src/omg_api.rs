//! OMG Systems Modeling API & Services v1.1 Beta 2 (REST/HTTP PSM) endpoints under `/api/omg/v2`.
//!
//! All reads enforce `AuthenticatedUser` + `rbac::resolve_user_policy` (`Deny` packages omitted,
//! `BlackBox` packages redacted to public interfaces). All mutations require `Role::Editor+` and
//! respect `WriteScope` checks.

use crate::{
    apply_file_updates_to_room, oslc, rbac, with_cors_and_identity, AppState, AuthenticatedUser,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use syssur_auth::{LocalPolicy, Role, UserIdentity};
use syssur_collab::FileDoc;
use syssur_lang::interchange::normative_element_uuid;
use syssur_lang::visibility::{project_file_for_policy, FileProjection};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, ElementId};
use syssur_store::{ProjectStore, StoredFileSnapshot};

const DEFAULT_PAGE_SIZE: usize = 100;
const MAX_PAGE_SIZE: usize = 500;

fn stable_uuid(kind: &str, key: &str) -> String {
    normative_element_uuid(&format!("omg-v2/{kind}/{key}"), false, false)
}

fn head_commit_id(project_id: &str, files: &BTreeMap<String, String>) -> String {
    let mut seed = project_id.to_string();
    for (name, content) in files {
        seed.push('\n');
        seed.push_str(name);
        seed.push('\0');
        seed.push_str(content);
    }
    stable_uuid("commit", &seed)
}

fn default_branch_id(project_id: &str) -> String {
    stable_uuid("branch", &format!("{project_id}:main"))
}

fn project_json(project_id: &str, name: &str, files: &BTreeMap<String, String>) -> Value {
    let branch_id = default_branch_id(project_id);
    let commit_id = head_commit_id(project_id, files);
    json!({
        "@id": stable_uuid("project", project_id),
        "@type": "Project",
        "projectId": project_id,
        "name": name,
        "description": "OMG Systems Modeling API v2 project hosted by Syssur",
        "defaultBranch": { "@id": branch_id },
        "headCommit": { "@id": commit_id },
    })
}

fn branch_json(project_id: &str, files: &BTreeMap<String, String>) -> Value {
    let commit_id = head_commit_id(project_id, files);
    json!({
        "@id": default_branch_id(project_id),
        "@type": "Branch",
        "name": "main",
        "owningProject": { "@id": stable_uuid("project", project_id) },
        "head": { "@id": commit_id },
        "referencedCommit": { "@id": commit_id },
    })
}

fn commit_json(project_id: &str, commit_id: &str, description: &str) -> Value {
    json!({
        "@id": commit_id,
        "@type": "Commit",
        "description": description,
        "owningProject": { "@id": stable_uuid("project", project_id) },
        "previousCommit": [],
    })
}

fn ok_json(value: Value, user: &UserIdentity) -> Response {
    with_cors_and_identity((StatusCode::OK, Json(value)).into_response(), user)
}

fn created_json(value: Value, user: &UserIdentity) -> Response {
    with_cors_and_identity((StatusCode::CREATED, Json(value)).into_response(), user)
}

fn error_json(status: StatusCode, msg: impl Into<String>, user: &UserIdentity) -> Response {
    with_cors_and_identity(
        (status, Json(json!({ "error": msg.into() }))).into_response(),
        user,
    )
}

fn element_uuid(graph: &DefinitionGraph, id: &ElementId) -> String {
    graph
        .element_uuids
        .get(id)
        .cloned()
        .unwrap_or_else(|| normative_element_uuid(id.as_str(), false, false))
}

fn make_element_json(
    graph: &DefinitionGraph,
    project_id: &str,
    id: &ElementId,
    metaclass: &str,
    name: &str,
    short_name: Option<&str>,
    doc: Option<&str>,
) -> Value {
    let mut obj = json!({
        "@id": element_uuid(graph, id),
        "@type": metaclass,
        "name": name,
        "declaredName": name,
        "qualifiedName": id.as_str(),
        "owningProject": { "@id": stable_uuid("project", project_id) },
    });
    if let Some(sn) = short_name {
        obj["declaredShortName"] = json!(sn);
        obj["shortName"] = json!(sn);
    }
    if let Some(owner) = owner_element_id(id) {
        obj["owner"] = json!({ "@id": element_uuid(graph, &owner) });
    }
    if let Some(d) = doc {
        obj["documentation"] = json!([{ "body": d }]);
    }
    obj
}

fn owner_element_id(id: &ElementId) -> Option<ElementId> {
    id.as_str()
        .rsplit_once("::")
        .map(|(p, _)| ElementId::new(p))
}

fn collect_omg_elements(graph: &DefinitionGraph, project_id: &str) -> Vec<Value> {
    let mut items: Vec<(String, Value)> = Vec::new();
    for pkg in graph.packages.values() {
        if pkg.is_library {
            continue;
        }
        items.push((
            pkg.id.as_str().to_string(),
            make_element_json(graph, project_id, &pkg.id, "Package", &pkg.name, None, None),
        ));
    }
    for pd in graph.part_defs.values() {
        items.push((
            pd.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &pd.id,
                "PartDefinition",
                &pd.name,
                None,
                pd.doc.as_deref(),
            ),
        ));
    }
    for pu in graph.top_level_parts.values() {
        items.push((
            pu.id.as_str().to_string(),
            make_element_json(graph, project_id, &pu.id, "PartUsage", &pu.name, None, None),
        ));
    }
    for req in graph.requirements.values() {
        let mc = if req.is_usage {
            "RequirementUsage"
        } else {
            "RequirementDefinition"
        };
        items.push((
            req.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &req.id,
                mc,
                &req.name,
                req.short_id.as_deref(),
                req.doc.as_deref(),
            ),
        ));
    }
    for act in graph.actions.values() {
        let mc = if act.is_def {
            "ActionDefinition"
        } else {
            "ActionUsage"
        };
        items.push((
            act.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &act.id,
                mc,
                &act.name,
                None,
                act.doc.as_deref(),
            ),
        ));
    }
    for st in graph.states.values() {
        let mc = if st.is_def {
            "StateDefinition"
        } else {
            "StateUsage"
        };
        items.push((
            st.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &st.id,
                mc,
                &st.name,
                None,
                st.doc.as_deref(),
            ),
        ));
    }
    for el in graph.generic_elements.values() {
        let mc = match (el.kind, el.is_def) {
            (syssur_model::SysmlElementKind::Attribute, true) => "AttributeDefinition",
            (syssur_model::SysmlElementKind::Attribute, false) => "AttributeUsage",
            (syssur_model::SysmlElementKind::Item, true) => "ItemDefinition",
            (syssur_model::SysmlElementKind::Item, false) => "ItemUsage",
            (syssur_model::SysmlElementKind::Constraint, true) => "ConstraintDefinition",
            (syssur_model::SysmlElementKind::Constraint, false) => "ConstraintUsage",
            (syssur_model::SysmlElementKind::Calc, true) => "CalculationDefinition",
            (syssur_model::SysmlElementKind::Calc, false) => "CalculationUsage",
            (syssur_model::SysmlElementKind::Enum, true) => "EnumerationDefinition",
            (syssur_model::SysmlElementKind::Enum, false) => "EnumerationUsage",
            (syssur_model::SysmlElementKind::UseCase, true) => "UseCaseDefinition",
            (syssur_model::SysmlElementKind::UseCase, false) => "UseCaseUsage",
            (syssur_model::SysmlElementKind::VerificationCase, true) => {
                "VerificationCaseDefinition"
            }
            (syssur_model::SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
            (syssur_model::SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
            (syssur_model::SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
            (syssur_model::SysmlElementKind::Metadata, true) => "MetadataDefinition",
            (syssur_model::SysmlElementKind::Metadata, false) => "MetadataUsage",
            (_, true) => "Definition",
            (_, false) => "Usage",
        };
        items.push((
            el.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &el.id,
                mc,
                &el.name,
                el.short_id.as_deref(),
                el.doc.as_deref(),
            ),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items.into_iter().map(|(_, v)| v).collect()
}

fn verify_commit_exists(
    project_id: &str,
    commit_id: &str,
    files: &BTreeMap<String, String>,
) -> bool {
    commit_id == "head" || commit_id == head_commit_id(project_id, files)
}

fn paginate_elements(elements: Vec<Value>, params: &HashMap<String, String>) -> Vec<Value> {
    let page_size = params
        .get("page[size]")
        .and_then(|s| s.parse::<usize>().ok())
        .map(|n| n.clamp(1, MAX_PAGE_SIZE))
        .unwrap_or(DEFAULT_PAGE_SIZE);
    let start_idx = params
        .get("page[after]")
        .and_then(|cursor| {
            elements
                .iter()
                .position(|el| el.get("@id").and_then(Value::as_str) == Some(cursor.as_str()))
                .map(|i| i + 1)
        })
        .unwrap_or(0);
    elements
        .into_iter()
        .skip(start_idx)
        .take(page_size)
        .collect()
}

async fn require_editor(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
    action: &str,
    target: &str,
) -> Result<LocalPolicy, Box<Response>> {
    let policy = rbac::resolve_user_policy(state, project_id, user).await;
    if policy.role < Role::Editor {
        let msg = format!(
            "Role '{}' cannot perform OMG API write '{action}' on project '{project_id}'",
            policy.role.as_str()
        );
        return Err(Box::new(
            rbac::forbidden_response(state, project_id, user, policy.role, action, target, &msg)
                .await,
        ));
    }
    Ok(policy)
}

pub(crate) async fn list_projects(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let mut ids = match state.store.list_projects().await {
        Ok(ids) => ids,
        Err(err) => {
            tracing::error!(error = %err, "failed to list projects");
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, err.to_string(), &user);
        }
    };
    for pid in state.rooms.project_ids().await {
        if !ids.contains(&pid) {
            ids.push(pid);
        }
    }
    ids.sort();
    let mut out = Vec::with_capacity(ids.len());
    for pid in ids {
        let files = oslc::load_project_files(&state, &pid).await;
        out.push(project_json(&pid, &pid, &files));
    }
    ok_json(Value::Array(out), &user)
}

#[derive(Deserialize)]
pub(crate) struct CreateProjectBody {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) initial_source: Option<String>,
}

pub(crate) async fn create_project(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<CreateProjectBody>,
) -> Response {
    let raw_id = body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(body.name.trim());
    if raw_id.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "Project name cannot be empty",
            &user,
        );
    }
    let project_id = raw_id.replace(['/', '\\', ' '], "-");
    if let Err(resp) = require_editor(
        &state,
        &project_id,
        &user,
        "omg.project.create",
        &project_id,
    )
    .await
    {
        return *resp;
    }
    let pkg_ident: String = project_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let content = body
        .initial_source
        .unwrap_or_else(|| format!("package {pkg_ident} {{\n}}\n"));
    let file_path = "model.sysml".to_string();
    let crdt_snapshot = FileDoc::new_with_text(&content)
        .and_then(|d| d.export_snapshot())
        .unwrap_or_default();
    let snap = StoredFileSnapshot {
        project_id: project_id.clone(),
        file_path: file_path.clone(),
        content: content.clone(),
        crdt_snapshot,
    };
    if let Err(e) = state.store.save_file_snapshot(&snap).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), &user);
    }
    let mut files = BTreeMap::new();
    files.insert(file_path, content);
    created_json(project_json(&project_id, body.name.trim(), &files), &user)
}

pub(crate) async fn get_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Project '{project_id}' not found"),
            &user,
        );
    }
    ok_json(project_json(&project_id, &project_id, &files), &user)
}

pub(crate) async fn list_branches(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Project '{project_id}' not found"),
            &user,
        );
    }
    ok_json(Value::Array(vec![branch_json(&project_id, &files)]), &user)
}

pub(crate) async fn list_tags(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Project '{project_id}' not found"),
            &user,
        );
    }
    ok_json(Value::Array(Vec::new()), &user)
}

pub(crate) async fn list_commits(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Project '{project_id}' not found"),
            &user,
        );
    }
    let cid = head_commit_id(&project_id, &files);
    ok_json(
        Value::Array(vec![commit_json(&project_id, &cid, "Current project HEAD")]),
        &user,
    )
}

pub(crate) async fn get_commit(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() || !verify_commit_exists(&project_id, &commit_id, &files) {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Commit '{commit_id}' not found in project '{project_id}'"),
            &user,
        );
    }
    let cid = head_commit_id(&project_id, &files);
    ok_json(
        commit_json(&project_id, &cid, "Current project HEAD"),
        &user,
    )
}

#[derive(Deserialize)]
pub(crate) struct CreateCommitBody {
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) files: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) change: Vec<Value>,
}

pub(crate) async fn create_commit(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<CreateCommitBody>,
) -> Response {
    let policy =
        match require_editor(&state, &project_id, &user, "omg.commit.create", &project_id).await {
            Ok(p) => p,
            Err(resp) => return *resp,
        };
    let mut updates: BTreeMap<String, String> = body.files;
    for ch in &body.change {
        if let Some(payload) = ch.get("payload") {
            let name = payload
                .get("name")
                .or_else(|| payload.get("file"))
                .and_then(Value::as_str);
            let content = payload
                .get("content")
                .or_else(|| payload.get("source"))
                .and_then(Value::as_str);
            if let (Some(n), Some(c)) = (name, content) {
                updates.insert(n.to_string(), c.to_string());
            }
        }
    }
    if updates.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "Commit payload must provide `files` or `change` entries with name and content",
            &user,
        );
    }
    // Check deny/black-box visibility: disallow editing files that contain hidden packages.
    let existing = oslc::load_project_files(&state, &project_id).await;
    if !existing.is_empty() {
        let raw_graph = SysmlEngine::parse_workspace(&existing).graph;
        for file_path in updates.keys() {
            if existing.contains_key(file_path)
                && !matches!(
                    project_file_for_policy(&raw_graph, file_path, &policy),
                    FileProjection::WhiteBox
                )
            {
                let msg = format!(
                    "Cannot overwrite restricted file '{file_path}' under current RBAC policy"
                );
                return rbac::forbidden_response(
                    &state,
                    &project_id,
                    &user,
                    policy.role,
                    "omg.commit.create",
                    file_path,
                    &msg,
                )
                .await;
            }
        }
    }

    for (file_path, content) in &updates {
        let crdt_snapshot = FileDoc::new_with_text(content)
            .and_then(|d| d.export_snapshot())
            .unwrap_or_default();
        let snap = StoredFileSnapshot {
            project_id: project_id.clone(),
            file_path: file_path.clone(),
            content: content.clone(),
            crdt_snapshot,
        };
        if let Err(e) = state.store.save_file_snapshot(&snap).await {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), &user);
        }
    }
    let desc = body
        .description
        .unwrap_or_else(|| "OMG API v2 commit".to_string());
    let update_vec: Vec<(String, String)> = updates
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Err(err) = apply_file_updates_to_room(
        &state,
        &project_id,
        &update_vec,
        "http://localhost:8090",
        false,
        &user.display_name,
        &desc,
    )
    .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, err, &user);
    }
    let merged = oslc::load_project_files(&state, &project_id).await;
    let cid = head_commit_id(&project_id, &merged);
    created_json(commit_json(&project_id, &cid, &desc), &user)
}

pub(crate) async fn list_elements(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() || !verify_commit_exists(&project_id, &commit_id, &files) {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Commit '{commit_id}' not found in project '{project_id}'"),
            &user,
        );
    }
    let graph = oslc::load_project_graph_for_user(&state, &project_id, &user).await;
    let elements = collect_omg_elements(&graph, &project_id);
    ok_json(Value::Array(paginate_elements(elements, &params)), &user)
}

pub(crate) async fn get_element(
    State(state): State<AppState>,
    Path((project_id, commit_id, element_id)): Path<(String, String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() || !verify_commit_exists(&project_id, &commit_id, &files) {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Commit '{commit_id}' not found in project '{project_id}'"),
            &user,
        );
    }
    let graph = oslc::load_project_graph_for_user(&state, &project_id, &user).await;
    let found = collect_omg_elements(&graph, &project_id)
        .into_iter()
        .find(|el| {
            el.get("@id").and_then(Value::as_str) == Some(element_id.as_str())
                || el.get("qualifiedName").and_then(Value::as_str) == Some(element_id.as_str())
        });
    match found {
        Some(el) => ok_json(el, &user),
        None => error_json(
            StatusCode::NOT_FOUND,
            format!("Element '{element_id}' not found or hidden by RBAC policy"),
            &user,
        ),
    }
}

pub(crate) async fn list_roots(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() || !verify_commit_exists(&project_id, &commit_id, &files) {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Commit '{commit_id}' not found in project '{project_id}'"),
            &user,
        );
    }
    let graph = oslc::load_project_graph_for_user(&state, &project_id, &user).await;
    let roots: Vec<Value> = collect_omg_elements(&graph, &project_id)
        .into_iter()
        .filter(|el| el.get("owner").is_none())
        .collect();
    ok_json(Value::Array(paginate_elements(roots, &params)), &user)
}

#[derive(Deserialize, Default)]
pub(crate) struct OmgQueryBody {
    #[serde(default)]
    pub(crate) r#where: Option<Value>,
    #[serde(default)]
    pub(crate) select: Vec<String>,
}

fn matches_query_filter(el: &Value, filter: &Value) -> bool {
    let Some(obj) = filter.as_object() else {
        return true;
    };
    if let (Some(prop), Some(val)) = (
        obj.get("property").and_then(Value::as_str),
        obj.get("value").and_then(Value::as_str),
    ) {
        let op = obj.get("operator").and_then(Value::as_str).unwrap_or("=");
        let actual = el.get(prop).and_then(Value::as_str).unwrap_or("");
        return match op {
            "!=" => actual != val,
            "contains" => actual
                .to_ascii_lowercase()
                .contains(&val.to_ascii_lowercase()),
            _ => actual == val,
        };
    }
    if let Some(parts) = obj.get("part").and_then(Value::as_array) {
        let joiner = obj.get("operator").and_then(Value::as_str).unwrap_or("and");
        if joiner.eq_ignore_ascii_case("or") {
            return parts.iter().any(|p| matches_query_filter(el, p));
        }
        return parts.iter().all(|p| matches_query_filter(el, p));
    }
    true
}

fn project_select(el: Value, select: &[String]) -> Value {
    if select.is_empty() {
        return el;
    }
    let Some(src) = el.as_object() else {
        return el;
    };
    let mut dst = serde_json::Map::new();
    for key in ["@id", "@type"] {
        if let Some(v) = src.get(key) {
            dst.insert(key.to_string(), v.clone());
        }
    }
    for key in select {
        if let Some(v) = src.get(key) {
            dst.insert(key.clone(), v.clone());
        }
    }
    Value::Object(dst)
}

pub(crate) async fn post_query_results_commit(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<OmgQueryBody>,
) -> Response {
    let files = oslc::load_project_files(&state, &project_id).await;
    if files.is_empty() || !verify_commit_exists(&project_id, &commit_id, &files) {
        return error_json(
            StatusCode::NOT_FOUND,
            format!("Commit '{commit_id}' not found in project '{project_id}'"),
            &user,
        );
    }
    let graph = oslc::load_project_graph_for_user(&state, &project_id, &user).await;
    let results: Vec<Value> = collect_omg_elements(&graph, &project_id)
        .into_iter()
        .filter(|el| {
            body.r#where
                .as_ref()
                .is_none_or(|f| matches_query_filter(el, f))
        })
        .map(|el| project_select(el, &body.select))
        .collect();
    ok_json(Value::Array(results), &user)
}

pub(crate) async fn post_query_results_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    user: AuthenticatedUser,
    body: Json<OmgQueryBody>,
) -> Response {
    post_query_results_commit(
        State(state),
        Path((project_id, "head".to_string())),
        user,
        body,
    )
    .await
}

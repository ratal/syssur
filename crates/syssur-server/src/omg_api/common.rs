use crate::{oslc, rbac, with_identity, AppState};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};
use syssur_auth::{LocalPolicy, Role, UserIdentity};
use syssur_lang::interchange::normative_element_uuid;
use syssur_lang::visibility::policy_filtered_graph;
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, ElementId};
use syssur_store::{ProjectStore, StoredApiRecord};

pub(super) const DEFAULT_PAGE_SIZE: usize = 100;
pub(super) const MAX_PAGE_SIZE: usize = 500;
pub(super) const PROJECTS: &str = "projects";
pub(super) const BRANCHES: &str = "branches";
pub(super) const TAGS: &str = "tags";
pub(super) const COMMITS: &str = "commits";
pub(super) const CHANGES: &str = "changes";
pub(super) const QUERIES: &str = "queries";
pub(super) const EXTERNAL_RELATIONSHIPS: &str = "external_relationships";
pub(super) const PROJECT_USAGES: &str = "project_usages";

pub(super) fn stable_uuid(kind: &str, key: &str) -> String {
    normative_element_uuid(&format!("omg-v2/{kind}/{key}"), false, false)
}

pub(super) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub(super) fn head_commit_id(project_id: &str, files: &BTreeMap<String, String>) -> String {
    let mut seed = project_id.to_string();
    for (name, content) in files {
        seed.push('\n');
        seed.push_str(name);
        seed.push('\0');
        seed.push_str(content);
    }
    stable_uuid("compat-commit", &seed)
}

pub(super) fn default_branch_id(project_id: &str) -> String {
    stable_uuid("branch", &format!("{project_id}:main"))
}

pub(super) fn reference(id: impl Into<String>) -> Value {
    json!({ "@id": id.into() })
}

pub(super) fn string_field<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|name| value.get(*name).and_then(Value::as_str))
}

pub(super) fn ref_field(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        value.get(*name).and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.get("@id").and_then(Value::as_str).map(str::to_string))
        })
    })
}

pub(super) fn public_record(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        let hidden: Vec<String> = object
            .keys()
            .filter(|key| key.starts_with('_'))
            .cloned()
            .collect();
        for key in hidden {
            object.remove(&key);
        }
    }
    value
}

pub(super) fn response(status: StatusCode, value: Option<Value>, user: &UserIdentity) -> Response {
    let base = match value {
        Some(value) => (status, Json(value)).into_response(),
        None => status.into_response(),
    };
    with_identity(base, user)
}

pub(super) fn ok_json(value: Value, user: &UserIdentity) -> Response {
    response(StatusCode::OK, Some(value), user)
}

pub(super) fn created_json(value: Value, user: &UserIdentity) -> Response {
    response(StatusCode::CREATED, Some(value), user)
}

pub(super) fn error_json(
    status: StatusCode,
    message: impl Into<String>,
    user: &UserIdentity,
) -> Response {
    response(status, Some(json!({ "error": message.into() })), user)
}

pub(super) fn no_content(user: &UserIdentity) -> Response {
    response(StatusCode::NO_CONTENT, None, user)
}

pub(super) async fn save_record(
    state: &AppState,
    project_id: &str,
    collection: &str,
    record_id: &str,
    value: &Value,
) -> Result<(), String> {
    let record_json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    state
        .store
        .save_api_record(&StoredApiRecord {
            project_id: project_id.to_string(),
            collection: collection.to_string(),
            record_id: record_id.to_string(),
            record_json,
        })
        .await
        .map_err(|e| e.to_string())
}

pub(super) fn stored_record(
    project_id: &str,
    collection: &str,
    record_id: &str,
    value: &Value,
) -> Result<StoredApiRecord, String> {
    Ok(StoredApiRecord {
        project_id: project_id.to_string(),
        collection: collection.to_string(),
        record_id: record_id.to_string(),
        record_json: serde_json::to_string(value).map_err(|error| error.to_string())?,
    })
}

pub(super) async fn load_records(
    state: &AppState,
    project_id: &str,
    collection: &str,
) -> Result<Vec<Value>, String> {
    let records = state
        .store
        .list_api_records(project_id, collection)
        .await
        .map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(records.len());
    for record in records {
        out.push(
            serde_json::from_str(&record.record_json)
                .map_err(|e| format!("invalid stored {collection} record: {e}"))?,
        );
    }
    Ok(out)
}

pub(super) async fn find_record(
    state: &AppState,
    project_id: &str,
    collection: &str,
    requested: &str,
) -> Result<Option<(String, Value)>, String> {
    if let Some(record) = state
        .store
        .load_api_record(project_id, collection, requested)
        .await
        .map_err(|e| e.to_string())?
    {
        return serde_json::from_str(&record.record_json)
            .map(|value| Some((record.record_id, value)))
            .map_err(|e| e.to_string());
    }
    for stored in state
        .store
        .list_api_records(project_id, collection)
        .await
        .map_err(|e| e.to_string())?
    {
        let value: Value = serde_json::from_str(&stored.record_json).map_err(|e| e.to_string())?;
        let matches = value
            .get("@id")
            .and_then(Value::as_str)
            .is_some_and(|id| id == requested)
            || value
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name == requested)
            || value
                .get("projectId")
                .and_then(Value::as_str)
                .is_some_and(|id| id == requested);
        if matches {
            return Ok(Some((stored.record_id, value)));
        }
    }
    Ok(None)
}

pub(super) async fn project_exists(state: &AppState, project_id: &str) -> bool {
    !oslc::load_project_files(state, project_id).await.is_empty()
        || state
            .store
            .load_api_record(project_id, PROJECTS, project_id)
            .await
            .ok()
            .flatten()
            .is_some()
}

pub(super) async fn require_editor(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
    action: &str,
    target: &str,
) -> Result<LocalPolicy, Box<Response>> {
    rbac::require_min_role(state, project_id, user, Role::Editor, action, target).await
}

pub(super) fn normalize_project(
    project_id: &str,
    name: &str,
    description: Option<&str>,
    default_branch: Option<&str>,
) -> Value {
    let branch = default_branch
        .map(str::to_string)
        .unwrap_or_else(|| default_branch_id(project_id));
    json!({
        "@id": stable_uuid("project", project_id),
        "@type": "Project",
        "projectId": project_id,
        "name": name,
        "description": description.unwrap_or(""),
        "defaultBranch": reference(branch),
    })
}

pub(super) fn branch_json(project_id: &str, id: String, name: &str, head: Option<&str>) -> Value {
    let mut value = json!({
        "@id": id,
        "@type": "Branch",
        "name": name,
        "description": "",
        "owningProject": reference(stable_uuid("project", project_id)),
    });
    if let Some(head) = head {
        value["head"] = reference(head);
    } else {
        value["head"] = Value::Null;
    }
    value
}

pub(super) fn tag_json(project_id: &str, id: String, name: &str, tagged_commit: &str) -> Value {
    json!({
        "@id": id,
        "@type": "Tag",
        "name": name,
        "description": "",
        "owningProject": reference(stable_uuid("project", project_id)),
        "taggedCommit": reference(tagged_commit),
    })
}

pub(super) struct CommitSnapshot<'a> {
    pub(super) previous: Option<&'a str>,
    pub(super) changes: Vec<Value>,
    pub(super) files: &'a BTreeMap<String, String>,
    pub(super) external_relationships: &'a [Value],
    pub(super) project_usages: &'a [Value],
    pub(super) branch: Option<&'a str>,
}

pub(super) fn commit_json(
    project_id: &str,
    commit_id: &str,
    description: &str,
    snapshot: CommitSnapshot<'_>,
) -> Value {
    let previous_commit = snapshot
        .previous
        .map(|id| json!([reference(id)]))
        .unwrap_or_else(|| json!([]));
    let mut value = json!({
        "@id": commit_id,
        "@type": "Commit",
        "name": description,
        "description": description,
        "owningProject": reference(stable_uuid("project", project_id)),
        "previousCommit": previous_commit,
        "change": snapshot.changes,
        "versionedData": Vec::<Value>::new(),
        "_files": snapshot.files,
        "_externalRelationships": snapshot.external_relationships,
        "_projectUsages": snapshot.project_usages,
        "_createdAt": now_millis(),
    });
    value["versionedData"] = value["change"].clone();
    if let Some(branch) = snapshot.branch {
        value["branch"] = reference(branch);
    }
    value
}

pub(super) async fn current_project_record(
    state: &AppState,
    project_id: &str,
) -> Result<Option<Value>, String> {
    if let Some((_, record)) = find_record(state, project_id, PROJECTS, project_id).await? {
        return Ok(Some(record));
    }
    let files = oslc::load_project_files(state, project_id).await;
    if files.is_empty() {
        return Ok(None);
    }
    let head = head_commit_id(project_id, &files);
    Ok(Some(json!({
        "@id": stable_uuid("project", project_id),
        "@type": "Project",
        "projectId": project_id,
        "name": project_id,
        "description": "",
        "defaultBranch": reference(default_branch_id(project_id)),
        "_legacyHead": head,
    })))
}

pub(super) async fn synthetic_commit(state: &AppState, project_id: &str) -> Option<Value> {
    let files = oslc::load_project_files(state, project_id).await;
    (!files.is_empty()).then(|| {
        commit_json(
            project_id,
            &head_commit_id(project_id, &files),
            "Current project HEAD",
            CommitSnapshot {
                previous: None,
                changes: Vec::new(),
                files: &files,
                external_relationships: &[],
                project_usages: &[],
                branch: None,
            },
        )
    })
}

pub(super) async fn load_commit(
    state: &AppState,
    project_id: &str,
    requested: &str,
) -> Result<Option<(String, Value)>, String> {
    let resolved = if requested == "head" {
        let branch_id = current_project_record(state, project_id)
            .await?
            .and_then(|p| ref_field(&p, &["defaultBranch"]));
        let branch_id = branch_id.unwrap_or_else(|| default_branch_id(project_id));
        match find_record(state, project_id, BRANCHES, &branch_id).await? {
            Some((_, branch)) => ref_field(&branch, &["head"]).unwrap_or_default(),
            None => synthetic_commit(state, project_id)
                .await
                .and_then(|c| c.get("@id").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default(),
        }
    } else {
        requested.to_string()
    };
    if resolved.is_empty() {
        return Ok(None);
    }
    if let Some(found) = find_record(state, project_id, COMMITS, &resolved).await? {
        return Ok(Some(found));
    }
    if let Some(commit) = synthetic_commit(state, project_id).await {
        if commit
            .get("@id")
            .and_then(Value::as_str)
            .is_some_and(|id| id == resolved)
        {
            return Ok(Some((resolved, commit)));
        }
    }
    Ok(None)
}

pub(super) fn commit_files(commit: &Value) -> BTreeMap<String, String> {
    commit
        .get("_files")
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|text| (key.clone(), text.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn commit_records(commit: &Value, field: &str) -> Vec<Value> {
    commit
        .get(field)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn resolve_default_branch(project: &Value, project_id: &str) -> String {
    ref_field(project, &["defaultBranch"]).unwrap_or_else(|| default_branch_id(project_id))
}

pub(super) async fn ensure_default_branch(
    state: &AppState,
    project_id: &str,
    head: Option<&str>,
) -> Result<Value, String> {
    let id = default_branch_id(project_id);
    if let Some((_, branch)) = find_record(state, project_id, BRANCHES, &id).await? {
        return Ok(branch);
    }
    let branch = branch_json(project_id, id.clone(), "main", head);
    save_record(state, project_id, BRANCHES, &id, &branch).await?;
    Ok(branch)
}

pub(super) fn element_uuid(graph: &DefinitionGraph, id: &ElementId) -> String {
    graph
        .element_uuids
        .get(id)
        .cloned()
        .unwrap_or_else(|| normative_element_uuid(id.as_str(), false, false))
}

pub(super) fn owner_element_id(id: &ElementId) -> Option<ElementId> {
    id.as_str()
        .rsplit_once("::")
        .map(|(prefix, _)| ElementId::new(prefix))
}

pub(super) fn make_element_json(
    graph: &DefinitionGraph,
    project_id: &str,
    id: &ElementId,
    metaclass: &str,
    name: &str,
    short_name: Option<&str>,
    doc: Option<&str>,
) -> Value {
    let mut value = json!({
        "@id": element_uuid(graph, id),
        "@type": metaclass,
        "name": name,
        "description": doc.unwrap_or(""),
        "declaredName": name,
        "qualifiedName": id.as_str(),
        "owningProject": reference(stable_uuid("project", project_id)),
    });
    if let Some(short_name) = short_name {
        value["declaredShortName"] = json!(short_name);
        value["shortName"] = json!(short_name);
    }
    if let Some(owner) = owner_element_id(id) {
        value["owner"] = reference(element_uuid(graph, &owner));
    }
    if let Some(doc) = doc {
        value["documentation"] = json!([{ "body": doc }]);
    }
    value
}

pub(super) fn collect_omg_elements(graph: &DefinitionGraph, project_id: &str) -> Vec<Value> {
    let mut output: BTreeMap<String, Value> = BTreeMap::new();
    for package in graph
        .packages
        .values()
        .filter(|package| !package.is_library)
    {
        output.insert(
            package.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &package.id,
                "Package",
                &package.name,
                None,
                None,
            ),
        );
    }
    for definition in graph.part_defs.values() {
        output.insert(
            definition.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &definition.id,
                "PartDefinition",
                &definition.name,
                None,
                definition.doc.as_deref(),
            ),
        );
    }
    for usage in graph.top_level_parts.values() {
        output.insert(
            usage.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &usage.id,
                "PartUsage",
                &usage.name,
                None,
                None,
            ),
        );
    }
    for requirement in graph.requirements.values() {
        output.insert(
            requirement.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &requirement.id,
                if requirement.is_usage {
                    "RequirementUsage"
                } else {
                    "RequirementDefinition"
                },
                &requirement.name,
                requirement.short_id.as_deref(),
                requirement.doc.as_deref(),
            ),
        );
    }
    for action in graph.actions.values() {
        output.insert(
            action.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &action.id,
                if action.is_def {
                    "ActionDefinition"
                } else {
                    "ActionUsage"
                },
                &action.name,
                None,
                action.doc.as_deref(),
            ),
        );
    }
    for state in graph.states.values() {
        output.insert(
            state.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &state.id,
                if state.is_def {
                    "StateDefinition"
                } else {
                    "StateUsage"
                },
                &state.name,
                None,
                state.doc.as_deref(),
            ),
        );
    }
    for element in graph.generic_elements.values() {
        let metaclass = match (element.kind, element.is_def) {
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
        output.insert(
            element.id.as_str().to_string(),
            make_element_json(
                graph,
                project_id,
                &element.id,
                metaclass,
                &element.name,
                element.short_id.as_deref(),
                element.doc.as_deref(),
            ),
        );
    }
    for element in graph.semantic.elements.values() {
        let mut value = make_element_json(
            graph,
            project_id,
            &element.id,
            &element.metaclass,
            element
                .name
                .as_deref()
                .unwrap_or_else(|| element.id.short_name()),
            element.short_name.as_deref(),
            element.doc.as_deref(),
        );
        if let Some(owner) = &element.owner {
            value["owner"] = reference(element_uuid(graph, owner));
        }
        output
            .entry(element.id.as_str().to_string())
            .or_insert(value);
    }
    output.into_values().collect()
}

pub(super) fn find_element(elements: &[Value], requested: &str) -> Option<Value> {
    elements
        .iter()
        .find(|element| {
            ["@id", "qualifiedName", "name"].iter().any(|key| {
                element
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| value == requested)
            })
        })
        .cloned()
}

pub(super) async fn graph_for_commit(
    state: &AppState,
    project_id: &str,
    commit: &Value,
    user: &UserIdentity,
) -> (DefinitionGraph, DefinitionGraph) {
    let files = commit_files(commit);
    let raw = SysmlEngine::parse_workspace(&files).graph;
    let policy = rbac::resolve_user_policy(state, project_id, user).await;
    let visible = policy_filtered_graph(&files, &BTreeMap::new(), &raw, &policy).into_owned();
    (raw, visible)
}

pub(super) fn collection_cursor(value: &Value) -> Option<&str> {
    value
        .get("@id")
        .and_then(Value::as_str)
        .or_else(|| value.get("name").and_then(Value::as_str))
}

pub(super) fn page_response(
    values: Vec<Value>,
    params: &HashMap<String, String>,
    uri: &Uri,
    user: &UserIdentity,
) -> Response {
    let page_size = match params.get("page[size]") {
        Some(raw) => match raw.parse::<usize>() {
            Ok(size) if size > 0 => size.min(MAX_PAGE_SIZE),
            _ => {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "page[size] must be a positive integer",
                    user,
                );
            }
        },
        None => DEFAULT_PAGE_SIZE,
    };
    let after = params.get("page[after]").map(String::as_str);
    let before = params.get("page[before]").map(String::as_str);
    let (start, end) = if let Some(cursor) = before {
        let Some(index) = values
            .iter()
            .position(|value| collection_cursor(value) == Some(cursor))
        else {
            return error_json(StatusCode::BAD_REQUEST, "Unknown page[before] cursor", user);
        };
        (index.saturating_sub(page_size), index)
    } else if let Some(cursor) = after {
        let Some(index) = values
            .iter()
            .position(|value| collection_cursor(value) == Some(cursor))
        else {
            return error_json(StatusCode::BAD_REQUEST, "Unknown page[after] cursor", user);
        };
        let start = (index + 1).min(values.len());
        (start, (start + page_size).min(values.len()))
    } else {
        (0, page_size.min(values.len()))
    };
    let page = values[start..end].to_vec();
    let mut links = Vec::new();
    if start > 0 {
        if let Some(cursor) = values.get(start).and_then(collection_cursor) {
            links.push(format!(
                "<{}>; rel=\"prev\"",
                paged_uri(uri, page_size, Some(cursor), None)
            ));
        }
    }
    if end < values.len() {
        if let Some(cursor) = page.last().and_then(collection_cursor) {
            links.push(format!(
                "<{}>; rel=\"next\"",
                paged_uri(uri, page_size, None, Some(cursor))
            ));
        }
    }
    let mut result = ok_json(Value::Array(page), user);
    if !links.is_empty() {
        match HeaderValue::from_str(&links.join(", ")) {
            Ok(link) => {
                result.headers_mut().insert(header::LINK, link);
            }
            Err(error) => {
                return error_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("failed to encode Link header: {error}"),
                    user,
                );
            }
        }
    }
    result
}

pub(super) fn paged_uri(
    uri: &Uri,
    size: usize,
    before: Option<&str>,
    after: Option<&str>,
) -> String {
    let kept: Vec<String> = uri
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
        .filter(|part| {
            !part.starts_with("page%5Bsize%5D=")
                && !part.starts_with("page[size]=")
                && !part.starts_with("page%5Bbefore%5D=")
                && !part.starts_with("page[before]=")
                && !part.starts_with("page%5Bafter%5D=")
                && !part.starts_with("page[after]=")
        })
        .map(str::to_string)
        .collect();
    let mut parameters = kept;
    parameters.push(format!("page[size]={size}"));
    if let Some(cursor) = before {
        parameters.push(format!("page[before]={}", percent_encode(cursor)));
    }
    if let Some(cursor) = after {
        parameters.push(format!("page[after]={}", percent_encode(cursor)));
    }
    format!("{}?{}", uri.path(), parameters.join("&"))
}

pub(super) fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(b"0123456789ABCDEF"[(byte >> 4) as usize]));
            encoded.push(char::from(b"0123456789ABCDEF"[(byte & 0x0f) as usize]));
        }
    }
    encoded
}

pub(super) fn public_values(mut values: Vec<Value>) -> Vec<Value> {
    for value in &mut values {
        *value = public_record(value.clone());
    }
    values.sort_by(|left, right| {
        left.get("_createdAt")
            .and_then(Value::as_u64)
            .cmp(&right.get("_createdAt").and_then(Value::as_u64))
            .then_with(|| collection_cursor(left).cmp(&collection_cursor(right)))
    });
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_link_cursors_are_percent_encoded() {
        let uri = "/api/omg/v2/projects/p/elements?page[size]=1"
            .parse::<Uri>()
            .unwrap();
        let link = paged_uri(&uri, 1, None, Some("urn:cursor/a b+&?=#"));
        assert!(link.contains("urn%3Acursor%2Fa%20b%2B%26%3F%3D%23"));
        assert!(!link.contains("<urn:cursor"));
    }
}

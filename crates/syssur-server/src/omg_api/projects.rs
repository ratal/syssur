use super::common::{
    branch_json, commit_json, created_json, current_project_record, default_branch_id, error_json,
    find_record, head_commit_id, load_commit, load_records, no_content, normalize_project, ok_json,
    page_response, project_exists, public_record, public_values, ref_field, reference,
    require_editor, save_record, stable_uuid, stored_record, string_field, tag_json,
    CommitSnapshot, BRANCHES, CHANGES, COMMITS, PROJECTS, TAGS,
};
use super::{
    json, oslc, rbac, AppState, AuthenticatedUser, BTreeMap, FileDoc, HashMap, Json, OriginalUri,
    Path, ProjectMutation, ProjectStore, Query, Response, State, StatusCode, StoredFileSnapshot,
    Value,
};

pub(crate) async fn list_projects(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let mut ids = match state.store.list_projects().await {
        Ok(ids) => ids,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
        }
    };
    for id in state.rooms.project_ids().await {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort();
    ids.dedup();
    let mut projects = Vec::new();
    for project_id in ids {
        match current_project_record(&state, &project_id).await {
            Ok(Some(project)) => projects.push(public_record(project)),
            Ok(None) => {}
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
            }
        }
    }
    page_response(projects, &params, &uri, &user)
}

pub(crate) async fn create_project(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    let Some(name) = string_field(&body, &["name", "projectName"]).map(str::trim) else {
        return error_json(StatusCode::BAD_REQUEST, "Project name is required", &user);
    };
    if name.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "Project name cannot be empty",
            &user,
        );
    }
    let raw_id = string_field(&body, &["id", "projectId", "@id"])
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(name);
    let project_id = raw_id.replace(['/', '\\', ' '], "-");
    if project_id.is_empty() {
        return error_json(StatusCode::BAD_REQUEST, "Project id cannot be empty", &user);
    }
    if let Err(response) = require_editor(
        &state,
        &project_id,
        &user,
        "omg.project.create",
        &project_id,
    )
    .await
    {
        return *response;
    }
    let lock = match state
        .store
        .acquire_project_lock(&project_id, "omg-api")
        .await
    {
        Ok(lock) => lock,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
        }
    };
    if project_exists(&state, &project_id).await {
        return error_json(
            StatusCode::CONFLICT,
            format!("Project '{project_id}' already exists"),
            &user,
        );
    }
    let package_identifier: String = project_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let content = string_field(&body, &["initial_source", "initialSource", "source"])
        .unwrap_or(&format!("package {package_identifier} {{\n}}\n"))
        .to_string();
    let description = string_field(&body, &["description"]).unwrap_or("");
    let mut files = BTreeMap::new();
    files.insert("model.sysml".to_string(), content.clone());
    let snapshot = FileDoc::new_with_text(&content)
        .and_then(|doc| doc.export_snapshot())
        .unwrap_or_default();
    let file_snapshot = StoredFileSnapshot {
        project_id: project_id.clone(),
        file_path: "model.sysml".to_string(),
        content: content.clone(),
        crdt_snapshot: snapshot,
    };
    let project = normalize_project(&project_id, name, Some(description), None);
    let commit_id = head_commit_id(&project_id, &files);
    let initial_change_id = stable_uuid("change", &format!("{commit_id}:model.sysml"));
    let initial_change = json!({
        "@id": initial_change_id,
        "@type": "DataVersion",
        "name": "model.sysml",
        "description": "Initial model content",
        "identity": reference("model.sysml"),
        "payload": {
            "name": "model.sysml",
            "content": files["model.sysml"],
        },
        "commit": reference(&commit_id),
    });
    let commit = commit_json(
        &project_id,
        &commit_id,
        "Initial commit",
        CommitSnapshot {
            previous: None,
            changes: vec![initial_change.clone()],
            files: &files,
            external_relationships: &[],
            project_usages: &[],
            branch: Some(&default_branch_id(&project_id)),
        },
    );
    let branch = branch_json(
        &project_id,
        default_branch_id(&project_id),
        "main",
        Some(&commit_id),
    );
    let api_upserts = [
        stored_record(&project_id, PROJECTS, &project_id, &project),
        stored_record(&project_id, COMMITS, &commit_id, &commit),
        stored_record(
            &project_id,
            BRANCHES,
            &default_branch_id(&project_id),
            &branch,
        ),
        stored_record(&project_id, CHANGES, &initial_change_id, &initial_change),
    ];
    let mut records = Vec::with_capacity(api_upserts.len());
    for record in api_upserts {
        match record {
            Ok(record) => records.push(record),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
            }
        }
    }
    let mutation = ProjectMutation {
        project_id: project_id.clone(),
        file_upserts: vec![file_snapshot],
        api_upserts: records,
        ..ProjectMutation::default()
    };
    if let Err(error) = state.store.mutate_project(&mutation).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    if let Err(error) = lock.release().await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    created_json(public_record(project), &user)
}

pub(crate) async fn get_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    match current_project_record(&state, &project_id).await {
        Ok(Some(project)) => ok_json(public_record(project), &user),
        Ok(None) => error_json(
            StatusCode::NOT_FOUND,
            format!("Project '{project_id}' not found"),
            &user,
        ),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn update_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = require_editor(
        &state,
        &project_id,
        &user,
        "omg.project.update",
        &project_id,
    )
    .await
    {
        return *response;
    }
    let lock = match state
        .store
        .acquire_project_lock(&project_id, "omg-api")
        .await
    {
        Ok(lock) => lock,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
        }
    };
    let Some(mut project) = (match current_project_record(&state, &project_id).await {
        Ok(value) => value,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    };
    if let Some(name) = string_field(&body, &["name", "projectName"]) {
        if name.trim().is_empty() {
            return error_json(
                StatusCode::BAD_REQUEST,
                "Project name cannot be empty",
                &user,
            );
        }
        project["name"] = json!(name.trim());
    }
    if let Some(description) = string_field(&body, &["description"]) {
        project["description"] = json!(description);
    }
    if let Some(branch_id) = ref_field(&body, &["defaultBranch", "default_branch"]) {
        let Some((stored_id, _)) =
            (match find_record(&state, &project_id, BRANCHES, &branch_id).await {
                Ok(value) => value,
                Err(error) => {
                    return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
                }
            })
        else {
            return error_json(
                StatusCode::NOT_FOUND,
                format!("Branch '{branch_id}' not found"),
                &user,
            );
        };
        project["defaultBranch"] = reference(stored_id);
    }
    let record = match stored_record(&project_id, PROJECTS, &project_id, &project) {
        Ok(record) => record,
        Err(error) => return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    };
    if let Err(error) = state
        .store
        .mutate_project(&ProjectMutation {
            project_id: project_id.clone(),
            api_upserts: vec![record],
            ..ProjectMutation::default()
        })
        .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    if let Err(error) = lock.release().await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    ok_json(public_record(project), &user)
}

pub(crate) async fn delete_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if let Err(response) = require_editor(
        &state,
        &project_id,
        &user,
        "omg.project.delete",
        &project_id,
    )
    .await
    {
        return *response;
    }
    let lock = match state
        .store
        .acquire_project_lock(&project_id, "omg-api")
        .await
    {
        Ok(lock) => lock,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
        }
    };
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    if let Err(error) = state
        .store
        .mutate_project(&ProjectMutation {
            project_id: project_id.clone(),
            delete_project: true,
            ..ProjectMutation::default()
        })
        .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    if let Err(error) = lock.release().await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    state.rooms.evict(&project_id).await;
    rbac::invalidate_policy_cache(&state, &project_id).await;
    no_content(&user)
}

pub(super) async fn all_branches(state: &AppState, project_id: &str) -> Result<Vec<Value>, String> {
    let mut values = load_records(state, project_id, BRANCHES).await?;
    if values.is_empty() {
        let files = oslc::load_project_files(state, project_id).await;
        if !files.is_empty() {
            values.push(branch_json(
                project_id,
                default_branch_id(project_id),
                "main",
                Some(&head_commit_id(project_id, &files)),
            ));
        }
    }
    values.sort_by(|left, right| {
        left["name"]
            .as_str()
            .unwrap_or("")
            .cmp(right["name"].as_str().unwrap_or(""))
    });
    Ok(public_values(values))
}

pub(crate) async fn list_branches(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    match all_branches(&state, &project_id).await {
        Ok(values) => page_response(values, &params, &uri, &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn get_branch(
    State(state): State<AppState>,
    Path((project_id, branch_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    match find_record(&state, &project_id, BRANCHES, &branch_id).await {
        Ok(Some((_, branch))) => ok_json(public_record(branch), &user),
        Ok(None) => match all_branches(&state, &project_id).await {
            Ok(branches) => branches
                .into_iter()
                .find(|branch| {
                    string_field(branch, &["@id", "name"]).is_some_and(|id| id == branch_id)
                })
                .map(|branch| ok_json(branch, &user))
                .unwrap_or_else(|| error_json(StatusCode::NOT_FOUND, "Branch not found", &user)),
            Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
        },
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn create_branch(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.branch.create", &project_id).await
    {
        return *response;
    }
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    let Some(name) = string_field(&body, &["name", "branch", "branchName"]) else {
        return error_json(StatusCode::BAD_REQUEST, "Branch name is required", &user);
    };
    if let Ok(Some(_)) = find_record(&state, &project_id, BRANCHES, name).await {
        return error_json(StatusCode::CONFLICT, "Branch already exists", &user);
    }
    let head_request = ref_field(&body, &["head", "startPoint", "commit", "from"]);
    let head = match head_request {
        Some(requested) => match load_commit(&state, &project_id, &requested).await {
            Ok(Some((_, commit))) => Some(
                commit
                    .get("@id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ),
            Ok(None) => {
                return error_json(StatusCode::NOT_FOUND, "Starting commit not found", &user);
            }
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
            }
        },
        None => load_commit(&state, &project_id, "head")
            .await
            .ok()
            .flatten()
            .and_then(|(_, commit)| {
                commit
                    .get("@id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            }),
    };
    let Some(head) = head.as_deref() else {
        return error_json(
            StatusCode::BAD_REQUEST,
            "A branch requires an existing starting commit",
            &user,
        );
    };
    let id = stable_uuid("branch", &format!("{project_id}:{name}"));
    let mut branch = branch_json(&project_id, id.clone(), name, Some(head));
    if let Some(description) = string_field(&body, &["description"]) {
        branch["description"] = json!(description);
    }
    if let Err(error) = save_record(&state, &project_id, BRANCHES, &id, &branch).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
    }
    created_json(branch, &user)
}

pub(crate) async fn delete_branch(
    State(state): State<AppState>,
    Path((project_id, branch_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.branch.delete", &branch_id).await
    {
        return *response;
    }
    let Some((record_id, branch)) =
        (match find_record(&state, &project_id, BRANCHES, &branch_id).await {
            Ok(value) => value,
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
            }
        })
    else {
        return error_json(StatusCode::NOT_FOUND, "Branch not found", &user);
    };
    if let Ok(Some(project)) = current_project_record(&state, &project_id).await {
        if ref_field(&project, &["defaultBranch"])
            .as_deref()
            .is_some_and(|default| {
                default == record_id || branch["@id"].as_str().is_some_and(|id| id == default)
            })
        {
            return error_json(
                StatusCode::CONFLICT,
                "Cannot delete the project's default branch",
                &user,
            );
        }
    }
    if let Err(error) = state
        .store
        .delete_api_record(&project_id, BRANCHES, &record_id)
        .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    no_content(&user)
}

pub(crate) async fn list_tags(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    match load_records(&state, &project_id, TAGS).await {
        Ok(values) => page_response(public_values(values), &params, &uri, &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn get_tag(
    State(state): State<AppState>,
    Path((project_id, tag_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    match find_record(&state, &project_id, TAGS, &tag_id).await {
        Ok(Some((_, tag))) => ok_json(public_record(tag), &user),
        Ok(None) => error_json(StatusCode::NOT_FOUND, "Tag not found", &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn create_tag(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.tag.create", &project_id).await
    {
        return *response;
    }
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    let Some(name) = string_field(&body, &["name", "tag", "tagName"]) else {
        return error_json(StatusCode::BAD_REQUEST, "Tag name is required", &user);
    };
    if let Ok(Some(_)) = find_record(&state, &project_id, TAGS, name).await {
        return error_json(StatusCode::CONFLICT, "Tag already exists", &user);
    }
    let requested =
        ref_field(&body, &["taggedCommit", "commit", "head"]).unwrap_or_else(|| "head".to_string());
    let Some((_, commit)) = (match load_commit(&state, &project_id, &requested).await {
        Ok(value) => value,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Tagged commit not found", &user);
    };
    let commit_id = commit["@id"].as_str().unwrap_or(&requested);
    let id = stable_uuid("tag", &format!("{project_id}:{name}"));
    let mut tag = tag_json(&project_id, id.clone(), name, commit_id);
    if let Some(description) = string_field(&body, &["description"]) {
        tag["description"] = json!(description);
    }
    if let Err(error) = save_record(&state, &project_id, TAGS, &id, &tag).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
    }
    created_json(tag, &user)
}

pub(crate) async fn delete_tag(
    State(state): State<AppState>,
    Path((project_id, tag_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.tag.delete", &tag_id).await
    {
        return *response;
    }
    let Some((record_id, _)) = (match find_record(&state, &project_id, TAGS, &tag_id).await {
        Ok(value) => value,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Tag not found", &user);
    };
    if let Err(error) = state
        .store
        .delete_api_record(&project_id, TAGS, &record_id)
        .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    no_content(&user)
}

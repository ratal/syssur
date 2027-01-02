use super::common::{
    commit_files, commit_json, commit_records, created_json, current_project_record,
    default_branch_id, ensure_default_branch, error_json, find_record, load_commit, project_exists,
    public_record, ref_field, reference, require_editor, resolve_default_branch, stable_uuid,
    stored_record, string_field, CommitSnapshot, BRANCHES, CHANGES, COMMITS,
    EXTERNAL_RELATIONSHIPS, PROJECT_USAGES,
};
use super::{
    json, oslc, project_file_for_policy, rbac, AppState, AuthenticatedUser, BTreeMap, FileDoc,
    FileProjection, HashSet, Json, Path, ProjectMutation, ProjectStore, Response, State,
    StatusCode, StoredFileSnapshot, SysmlEngine, UserIdentity, Value,
};

pub(super) fn is_delete_change(change: &Value) -> bool {
    change
        .get("payload")
        .or_else(|| change.get("data"))
        .or_else(|| change.get("value"))
        .is_some_and(Value::is_null)
        || string_field(change, &["operation", "op", "action", "changeType"]).is_some_and(
            |operation| {
                matches!(
                    operation.to_ascii_lowercase().as_str(),
                    "delete" | "remove" | "deleted" | "removal"
                )
            },
        )
        || change.get("deleted").and_then(Value::as_bool) == Some(true)
}

pub(super) fn payload_file(change: &Value) -> (Option<&str>, Option<&str>) {
    let payload = change.get("payload").unwrap_or(change);
    (
        string_field(payload, &["name", "file", "path", "fileName"]),
        string_field(payload, &["content", "source", "text"]),
    )
}

pub(super) fn payload_type(payload: &Value) -> Option<&str> {
    string_field(payload, &["@type", "type", "kind"])
}

pub(super) fn record_id_from_payload(
    project_id: &str,
    collection: &str,
    payload: &Value,
    change: &Value,
    sequence: usize,
) -> String {
    string_field(payload, &["@id", "id", "identity"])
        .map(str::to_string)
        .or_else(|| ref_field(change, &["identity", "id"]))
        .unwrap_or_else(|| stable_uuid(collection, &format!("{project_id}:{sequence}:{payload}")))
}

pub(super) fn normalize_external_relationship(
    project_id: &str,
    mut payload: Value,
    id: String,
) -> Value {
    let mut object = payload
        .as_object_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    object.insert("@id".to_string(), json!(id));
    object.insert("@type".to_string(), json!("ExternalRelationship"));
    object
        .entry("name".to_string())
        .or_insert_with(|| json!(""));
    object
        .entry("description".to_string())
        .or_insert_with(|| json!(""));
    object
        .entry("elementEnd".to_string())
        .or_insert_with(|| json!([]));
    object
        .entry("externalDataEnd".to_string())
        .or_insert_with(|| json!([]));
    object
        .entry("specification".to_string())
        .or_insert_with(|| json!(""));
    object
        .entry("language".to_string())
        .or_insert_with(|| json!(""));
    object.insert(
        "owningProject".to_string(),
        reference(stable_uuid("project", project_id)),
    );
    Value::Object(object)
}

pub(super) fn normalize_project_usage(project_id: &str, payload: Value, id: String) -> Value {
    let mut object = payload.as_object().cloned().unwrap_or_default();
    object.insert("@id".to_string(), json!(id));
    object.insert("@type".to_string(), json!("ProjectUsage"));
    object
        .entry("name".to_string())
        .or_insert_with(|| json!(""));
    object
        .entry("description".to_string())
        .or_insert_with(|| json!(""));
    object
        .entry("usedProject".to_string())
        .or_insert_with(|| Value::Null);
    object
        .entry("usedProjectCommit".to_string())
        .or_insert_with(|| Value::Null);
    object.insert(
        "owningProject".to_string(),
        reference(stable_uuid("project", project_id)),
    );
    Value::Object(object)
}

pub(super) fn object_map(values: &[Value]) -> BTreeMap<String, Value> {
    values
        .iter()
        .filter_map(|value| string_field(value, &["@id"]).map(|id| (id.to_string(), value.clone())))
        .collect()
}

pub(super) async fn create_commit_impl(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
    body: &Value,
) -> Response {
    let policy =
        match require_editor(state, project_id, user, "omg.commit.create", project_id).await {
            Ok(policy) => policy,
            Err(response) => return *response,
        };
    if !project_exists(state, project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", user);
    }
    let branch_request = ref_field(body, &["branch", "targetBranch", "branchId"])
        .or_else(|| string_field(body, &["branchName"]).map(str::to_string));
    let branch = match branch_request.as_deref() {
        Some(requested) => match find_record(state, project_id, BRANCHES, requested).await {
            Ok(Some(value)) => Some(value),
            Ok(None) => {
                return error_json(StatusCode::NOT_FOUND, "Target branch not found", user);
            }
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        },
        None => match load_project_default_branch(state, project_id).await {
            Ok(value) => value,
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        },
    };
    let requested_previous = ref_field(body, &["previousCommit", "baseCommit", "parent"]);
    if let (Some(requested), Some((_, branch_value))) = (&requested_previous, &branch) {
        if ref_field(branch_value, &["head"]).as_deref() != Some(requested.as_str()) {
            return error_json(
                StatusCode::CONFLICT,
                "previousCommit is stale for the target branch",
                user,
            );
        }
    }
    let previous_id = match requested_previous {
        Some(requested) => match load_commit(state, project_id, &requested).await {
            Ok(Some((_, commit))) => commit
                .get("@id")
                .and_then(Value::as_str)
                .map(str::to_string),
            Ok(None) => {
                return error_json(StatusCode::NOT_FOUND, "Previous commit not found", user);
            }
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        },
        None => branch
            .as_ref()
            .and_then(|(_, branch)| ref_field(branch, &["head"])),
    };
    let previous = match previous_id.as_deref() {
        Some(id) => match load_commit(state, project_id, id).await {
            Ok(value) => value.map(|(_, commit)| commit),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        },
        None => None,
    };
    let mut files = previous
        .as_ref()
        .map(commit_files)
        .unwrap_or_else(BTreeMap::new);
    if files.is_empty() {
        files = oslc::load_project_files(state, project_id).await;
    }
    let mut external_map = object_map(
        &previous
            .as_ref()
            .map(|commit| commit_records(commit, "_externalRelationships"))
            .unwrap_or_default(),
    );
    let mut usage_map = object_map(
        &previous
            .as_ref()
            .map(|commit| commit_records(commit, "_projectUsages"))
            .unwrap_or_default(),
    );
    let mut updates = BTreeMap::new();
    let mut deletions = HashSet::new();
    if let Some(input_files) = body.get("files").and_then(Value::as_object) {
        for (name, content) in input_files {
            match content.as_str() {
                Some(text) => {
                    updates.insert(name.clone(), text.to_string());
                }
                None if content.is_null() => {
                    deletions.insert(name.clone());
                }
                _ => {
                    return error_json(
                        StatusCode::BAD_REQUEST,
                        format!("File '{name}' content must be a string or null"),
                        user,
                    );
                }
            }
        }
    }
    let raw_changes = body
        .get("change")
        .or_else(|| body.get("changes"))
        .or_else(|| body.get("dataVersion"))
        .or_else(|| body.get("versionedData"));
    let mut semantic_changes: Vec<Value> = match raw_changes {
        Some(Value::Array(values)) => values.clone(),
        Some(value @ Value::Object(_)) => vec![value.clone()],
        _ => Vec::new(),
    };
    if let Some(input_files) = body.get("files").and_then(Value::as_object) {
        for (path, content) in input_files {
            if content.is_null() {
                semantic_changes.push(json!({
                    "identity": path,
                    "payload": { "name": path },
                    "operation": "delete"
                }));
            } else if let Some(content) = content.as_str() {
                semantic_changes.push(json!({
                    "identity": path,
                    "payload": { "name": path, "content": content },
                    "operation": "upsert"
                }));
            }
        }
    }
    for field in ["externalRelationships", "external_relationships"] {
        if let Some(values) = body.get(field).and_then(Value::as_array) {
            semantic_changes.extend(
                values
                    .iter()
                    .map(|payload| json!({ "operation": "upsert", "payload": payload })),
            );
        }
    }
    for field in ["projectUsages", "project_usages"] {
        if let Some(values) = body.get(field).and_then(Value::as_array) {
            semantic_changes.extend(
                values
                    .iter()
                    .map(|payload| json!({ "operation": "upsert", "payload": payload })),
            );
        }
    }
    for field in ["delete", "deletedChange", "deletedData"] {
        if let Some(values) = body.get(field) {
            match values {
                Value::Array(values) => {
                    for value in values {
                        semantic_changes.push(json!({
                            "operation": "delete",
                            "identity": value
                        }));
                    }
                }
                value => semantic_changes.push(json!({
                    "operation": "delete",
                    "identity": value
                })),
            }
        }
    }
    let deleted_semantic_ids: HashSet<String> = semantic_changes
        .iter()
        .filter(|change| is_delete_change(change))
        .filter_map(|change| {
            ref_field(change, &["identity", "id", "@id"]).or_else(|| {
                change
                    .get("payload")
                    .and_then(|payload| ref_field(payload, &["identity", "id", "@id"]))
            })
        })
        .collect();
    for (index, change) in semantic_changes.iter().enumerate() {
        let payload = change
            .get("payload")
            .or_else(|| change.get("data"))
            .or_else(|| change.get("value"))
            .unwrap_or(change);
        let delete = is_delete_change(change);
        let kind = payload_type(payload).unwrap_or("");
        let semantic_payload = kind.eq_ignore_ascii_case("ExternalRelationship")
            || kind.eq_ignore_ascii_case("ProjectUsage")
            || payload.get("elementEnd").is_some()
            || payload.get("externalDataEnd").is_some()
            || payload.get("usedProject").is_some()
            || payload.get("usedProjectCommit").is_some();
        if !semantic_payload {
            if let (Some(name), content) = payload_file(change) {
                if delete {
                    deletions.insert(name.to_string());
                    files.remove(name);
                } else if let Some(content) = content {
                    updates.insert(name.to_string(), content.to_string());
                }
                continue;
            }
        }
        if kind.eq_ignore_ascii_case("ExternalRelationship") || payload.get("elementEnd").is_some()
        {
            let id =
                record_id_from_payload(project_id, EXTERNAL_RELATIONSHIPS, payload, change, index);
            if delete {
                external_map.remove(&id);
            } else {
                let relationship =
                    normalize_external_relationship(project_id, payload.clone(), id.clone());
                external_map.insert(id, relationship);
            }
            continue;
        }
        if kind.eq_ignore_ascii_case("ProjectUsage")
            || payload.get("usedProject").is_some()
            || payload.get("usedProjectCommit").is_some()
        {
            let id = record_id_from_payload(project_id, PROJECT_USAGES, payload, change, index);
            if delete {
                usage_map.remove(&id);
            } else {
                usage_map.insert(
                    id.clone(),
                    normalize_project_usage(project_id, payload.clone(), id),
                );
            }
            continue;
        }
        if delete {
            if let Some(id) = ref_field(change, &["identity", "id", "@id"]) {
                external_map.remove(&id);
                usage_map.remove(&id);
            }
        }
    }
    for path in &deletions {
        updates.remove(path);
        files.remove(path);
    }
    for id in &deleted_semantic_ids {
        external_map.remove(id);
        usage_map.remove(id);
    }
    for (path, content) in &updates {
        files.insert(path.clone(), content.clone());
    }
    let previous_changed = previous.is_some()
        && previous.as_ref().is_some_and(|commit| {
            commit_files(commit) != files
                || commit_records(commit, "_externalRelationships")
                    != external_map.values().cloned().collect::<Vec<_>>()
                || commit_records(commit, "_projectUsages")
                    != usage_map.values().cloned().collect::<Vec<_>>()
        });
    if semantic_changes.is_empty()
        && updates.is_empty()
        && deletions.is_empty()
        && !body.get("files").is_some_and(Value::is_object)
    {
        return error_json(
            StatusCode::BAD_REQUEST,
            "Commit requires files or DataVersion change records",
            user,
        );
    }
    if previous.is_some() && !previous_changed && updates.is_empty() && deletions.is_empty() {
        return error_json(StatusCode::CONFLICT, "Commit contains no changes", user);
    }
    let description =
        string_field(body, &["description", "name", "message"]).unwrap_or("OMG API Part 3 commit");
    let seed = json!({
        "project": project_id,
        "previous": previous_id,
        "description": description,
        "files": files,
        "externalRelationships": external_map.values().collect::<Vec<_>>(),
        "projectUsages": usage_map.values().collect::<Vec<_>>(),
    });
    let commit_id = stable_uuid("commit", &format!("{seed}"));
    match load_commit(state, project_id, &commit_id).await {
        Ok(Some(_)) => {
            return error_json(
                StatusCode::CONFLICT,
                "Identical commit already exists",
                user,
            );
        }
        Ok(None) => {}
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
        }
    }
    let mut versions = Vec::new();
    if semantic_changes.is_empty() {
        for (index, (path, content)) in updates.iter().enumerate() {
            semantic_changes.push(json!({
                "identity": path,
                "payload": { "name": path, "content": content },
                "changeType": "upsert",
                "_sequence": index,
            }));
        }
        for (index, path) in deletions.iter().enumerate() {
            semantic_changes.push(json!({
                "identity": path,
                "payload": { "name": path },
                "operation": "delete",
                "_sequence": updates.len() + index,
            }));
        }
    }
    for (index, change) in semantic_changes.iter().enumerate() {
        let payload = change
            .get("payload")
            .cloned()
            .unwrap_or_else(|| change.clone());
        let identity = change
            .get("identity")
            .cloned()
            .or_else(|| string_field(&payload, &["name", "@id", "id"]).map(reference))
            .unwrap_or_else(|| reference(stable_uuid("identity", &format!("{commit_id}:{index}"))));
        let id = stable_uuid(
            "change",
            &format!("{commit_id}:{index}:{identity}:{payload}"),
        );
        let mut version = json!({
            "@id": id,
            "@type": "DataVersion",
            "name": "",
            "description": "",
            "identity": identity,
            "payload": payload,
            "commit": reference(&commit_id),
        });
        if is_delete_change(change) {
            version["operation"] = json!("delete");
        } else if let Some(operation) =
            string_field(change, &["operation", "op", "action", "changeType"])
        {
            version["operation"] = json!(operation);
        }
        versions.push(version);
    }
    let existing = oslc::load_project_files(state, project_id).await;
    if !existing.is_empty() {
        let raw = SysmlEngine::parse_workspace(&existing).graph;
        for path in updates.keys().chain(deletions.iter()) {
            if existing.contains_key(path)
                && !matches!(
                    project_file_for_policy(&raw, path, &policy),
                    FileProjection::WhiteBox
                )
            {
                let message =
                    format!("Cannot overwrite restricted file '{path}' under current RBAC policy");
                return rbac::forbidden_response(
                    state,
                    project_id,
                    user,
                    policy.role,
                    "omg.commit.create",
                    path,
                    &message,
                )
                .await;
            }
        }
    }
    let mut file_upserts = Vec::with_capacity(updates.len());
    for (path, content) in &updates {
        let crdt_snapshot = FileDoc::new_with_text(content)
            .and_then(|document| document.export_snapshot())
            .unwrap_or_default();
        file_upserts.push(StoredFileSnapshot {
            project_id: project_id.to_string(),
            file_path: path.clone(),
            content: content.clone(),
            crdt_snapshot,
        });
    }
    let mut api_upserts = Vec::new();
    let mut api_deletes = Vec::new();
    for version in &versions {
        let Some(id) = version.get("@id").and_then(Value::as_str) else {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "missing DataVersion id",
                user,
            );
        };
        match stored_record(project_id, CHANGES, id, version) {
            Ok(record) => api_upserts.push(record),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        }
    }
    for record in external_map.values() {
        let Some(id) = record.get("@id").and_then(Value::as_str) else {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "normalized ExternalRelationship has no id",
                user,
            );
        };
        match stored_record(project_id, EXTERNAL_RELATIONSHIPS, id, record) {
            Ok(record) => api_upserts.push(record),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        }
    }
    for deleted in previous
        .as_ref()
        .map(|commit| commit_records(commit, "_externalRelationships"))
        .unwrap_or_default()
    {
        if let Some(id) = deleted.get("@id").and_then(Value::as_str) {
            if !external_map.contains_key(id) {
                api_deletes.push((EXTERNAL_RELATIONSHIPS.to_string(), id.to_string()));
            }
        }
    }
    for record in usage_map.values() {
        let Some(id) = record.get("@id").and_then(Value::as_str) else {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "normalized ProjectUsage has no id",
                user,
            );
        };
        match stored_record(project_id, PROJECT_USAGES, id, record) {
            Ok(record) => api_upserts.push(record),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        }
    }
    for deleted in previous
        .as_ref()
        .map(|commit| commit_records(commit, "_projectUsages"))
        .unwrap_or_default()
    {
        if let Some(id) = deleted.get("@id").and_then(Value::as_str) {
            if !usage_map.contains_key(id) {
                api_deletes.push((PROJECT_USAGES.to_string(), id.to_string()));
            }
        }
    }
    let branch_id = branch.as_ref().map(|(_, branch)| {
        branch
            .get("@id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    });
    let external_relationships = external_map.values().cloned().collect::<Vec<_>>();
    let project_usages = usage_map.values().cloned().collect::<Vec<_>>();
    let commit = commit_json(
        project_id,
        &commit_id,
        description,
        CommitSnapshot {
            previous: previous_id.as_deref(),
            changes: versions,
            files: &files,
            external_relationships: &external_relationships,
            project_usages: &project_usages,
            branch: branch_id.as_deref(),
        },
    );
    match stored_record(project_id, COMMITS, &commit_id, &commit) {
        Ok(record) => api_upserts.push(record),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
        }
    }
    if let Some((record_id, mut branch)) = branch {
        branch["head"] = reference(&commit_id);
        match stored_record(project_id, BRANCHES, &record_id, &branch) {
            Ok(record) => api_upserts.push(record),
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, user);
            }
        }
    }
    let mutation = ProjectMutation {
        project_id: project_id.to_string(),
        file_upserts,
        file_deletes: deletions.into_iter().collect(),
        api_upserts,
        api_deletes,
        delete_project: false,
    };
    if let Err(error) = state.store.mutate_project(&mutation).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), user);
    }
    state.rooms.evict(project_id).await;
    created_json(public_record(commit), user)
}

pub(super) async fn load_project_default_branch(
    state: &AppState,
    project_id: &str,
) -> Result<Option<(String, Value)>, String> {
    let project = current_project_record(state, project_id)
        .await?
        .ok_or_else(|| "Project not found".to_string())?;
    let branch_id = resolve_default_branch(&project, project_id);
    let branch = find_record(state, project_id, BRANCHES, &branch_id).await?;
    if branch.is_some() {
        return Ok(branch);
    }
    Ok(Some((
        default_branch_id(project_id),
        ensure_default_branch(
            state,
            project_id,
            load_commit(state, project_id, "head")
                .await?
                .and_then(|(_, commit)| {
                    commit
                        .get("@id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .as_deref(),
        )
        .await?,
    )))
}

pub(crate) async fn create_commit(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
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
    let response = create_commit_impl(&state, &project_id, &user, &body).await;
    if let Err(error) = lock.release().await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    response
}

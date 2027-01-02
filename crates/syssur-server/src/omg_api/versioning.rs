use super::commits::{create_commit_impl, object_map};
use super::common::{
    commit_files, commit_records, error_json, find_record, load_commit, load_records, ok_json,
    page_response, project_exists, public_record, public_values, ref_field, reference,
    require_editor, stable_uuid, string_field, synthetic_commit, BRANCHES, COMMITS,
};
use super::elements::semantic_record_visible;
use super::{
    json, policy_filtered_graph, project_file_for_policy, rbac, AppState, AuthenticatedUser,
    BTreeMap, FileProjection, HashMap, HashSet, Json, OriginalUri, Path, Query, Response, State,
    StatusCode, SysmlEngine, Uri, UserIdentity, Value,
};

pub(crate) async fn list_commits(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    let values = match load_records(&state, &project_id, COMMITS).await {
        Ok(values) if values.is_empty() => synthetic_commit(&state, &project_id)
            .await
            .into_iter()
            .collect(),
        Ok(values) => values,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let mut visible = Vec::with_capacity(values.len());
    for commit in values {
        visible.push(visible_commit(&state, &project_id, &commit, &user).await);
    }
    page_response(public_values(visible), &params, &uri, &user)
}

pub(crate) async fn get_commit(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => ok_json(
            visible_commit(&state, &project_id, &commit, &user).await,
            &user,
        ),
        Ok(None) => error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(super) fn changes_for_commit(commit: &Value) -> Vec<Value> {
    commit
        .get("change")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| {
            commit
                .get("versionedData")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default()
}

pub(super) async fn visible_commit(
    state: &AppState,
    project_id: &str,
    commit: &Value,
    user: &UserIdentity,
) -> Value {
    let files = commit_files(commit);
    let raw = SysmlEngine::parse_workspace(&files).graph;
    let policy = rbac::resolve_user_policy(state, project_id, user).await;
    let graph = policy_filtered_graph(&files, &BTreeMap::new(), &raw, &policy).into_owned();
    let mut value = public_record(commit.clone());
    for field in ["change", "versionedData"] {
        let Some(changes) = value.get_mut(field).and_then(Value::as_array_mut) else {
            continue;
        };
        changes.retain_mut(|change| {
            let semantic_payload = change.get("payload").unwrap_or(&Value::Null);
            if semantic_payload
                .get("@type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind == "ExternalRelationship")
                && !semantic_record_visible(semantic_payload, &graph, project_id, &raw)
            {
                return false;
            }
            let Some(path) = change
                .get("payload")
                .and_then(|payload| string_field(payload, &["name", "file", "path", "fileName"]))
                .map(str::to_string)
            else {
                return true;
            };
            match project_file_for_policy(&raw, &path, &policy) {
                FileProjection::WhiteBox => true,
                FileProjection::BlackBox(content) => {
                    if let Some(payload) = change.get_mut("payload").and_then(Value::as_object_mut)
                    {
                        payload.insert("content".to_string(), json!(content));
                    }
                    true
                }
                FileProjection::Deny => false,
            }
        });
    }
    value
}

pub(crate) async fn list_changes(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let commit = match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => commit,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let commit = visible_commit(&state, &project_id, &commit, &user).await;
    page_response(changes_for_commit(&commit), &params, &uri, &user)
}

pub(crate) async fn get_change(
    State(state): State<AppState>,
    Path((project_id, commit_id, change_id)): Path<(String, String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let commit = match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => commit,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let commit = visible_commit(&state, &project_id, &commit, &user).await;
    match changes_for_commit(&commit).into_iter().find(|change| {
        change
            .get("@id")
            .and_then(Value::as_str)
            .is_some_and(|id| id == change_id)
    }) {
        Some(change) => ok_json(change, &user),
        None => error_json(StatusCode::NOT_FOUND, "DataVersion change not found", &user),
    }
}

pub(super) fn sort_file_changes(left: &Value, right: &Value) -> Vec<Value> {
    let left_files = commit_files(left);
    let right_files = commit_files(right);
    let mut names: HashSet<String> = left_files.keys().cloned().collect();
    names.extend(right_files.keys().cloned());
    let mut result = Vec::new();
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    for name in names {
        let before = left_files.get(&name);
        let after = right_files.get(&name);
        if before == after {
            continue;
        }
        let (operation, content) = match (before, after) {
            (Some(_), None) => ("delete", None),
            (None, Some(content)) => ("add", Some(content.as_str())),
            (Some(_), Some(content)) => ("update", Some(content.as_str())),
            (None, None) => continue,
        };
        result.push(json!({
            "@id": stable_uuid("diff", &format!("{left:?}:{right:?}:{name}")),
            "@type": "DataVersion",
            "name": name,
            "description": "",
            "identity": reference(&name),
            "payload": {
                "name": name,
                "content": content,
            },
            "operation": operation,
        }));
    }
    result
}

pub(super) fn sort_semantic_changes(left: &Value, right: &Value) -> Vec<Value> {
    let mut result = Vec::new();
    for (field, collection) in [
        ("_externalRelationships", "ExternalRelationship"),
        ("_projectUsages", "ProjectUsage"),
    ] {
        let before = object_map(&commit_records(left, field));
        let after = object_map(&commit_records(right, field));
        let mut ids: HashSet<String> = before.keys().cloned().collect();
        ids.extend(after.keys().cloned());
        let mut ids: Vec<String> = ids.into_iter().collect();
        ids.sort();
        for id in ids {
            let old = before.get(&id);
            let new = after.get(&id);
            if old == new {
                continue;
            }
            let operation = match (old, new) {
                (None, Some(_)) => "add",
                (Some(_), None) => "delete",
                (Some(_), Some(_)) => "update",
                (None, None) => continue,
            };
            let payload = new.or(old).cloned().unwrap_or(Value::Null);
            result.push(json!({
                "@id": stable_uuid("diff", &format!("{left:?}:{right:?}:{collection}:{id}")),
                "@type": "DataVersion",
                "name": id,
                "description": "",
                "identity": reference(&id),
                "payload": payload,
                "operation": operation,
            }));
        }
    }
    result
}

pub(super) async fn commit_diff_inner(
    state: AppState,
    project_id: String,
    commit_id: String,
    target_opt: Option<String>,
    params: HashMap<String, String>,
    uri: Uri,
    user: UserIdentity,
) -> Response {
    let commit = match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => commit,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let target_request = target_opt
        .or_else(|| {
            ["targetCommit", "compareTo", "to", "other", "commit"]
                .iter()
                .find_map(|key| params.get(*key).cloned())
        })
        .or_else(|| {
            commit
                .get("previousCommit")
                .and_then(Value::as_array)
                .and_then(|values| values.first())
                .and_then(|value| {
                    value
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| value.get("@id").and_then(Value::as_str).map(str::to_string))
                })
        });
    let Some(target_request) = target_request else {
        return page_response(Vec::new(), &params, &uri, &user);
    };
    let target = match load_commit(&state, &project_id, &target_request).await {
        Ok(Some((_, target))) => target,
        Ok(None) => {
            return error_json(StatusCode::NOT_FOUND, "Comparison commit not found", &user);
        }
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let mut visible_diff = commit.clone();
    let mut differences = sort_file_changes(&target, &commit);
    differences.extend(sort_semantic_changes(&target, &commit));
    visible_diff["change"] = json!(differences);
    visible_diff["versionedData"] = visible_diff["change"].clone();
    let visible_diff = visible_commit(&state, &project_id, &visible_diff, &user).await;
    page_response(changes_for_commit(&visible_diff), &params, &uri, &user)
}

pub(crate) async fn commit_diff(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    commit_diff_inner(state, project_id, commit_id, None, params, uri, user).await
}

pub(crate) async fn commit_diff_to(
    State(state): State<AppState>,
    Path((project_id, commit_id, target_commit_id)): Path<(String, String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    commit_diff_inner(
        state,
        project_id,
        commit_id,
        Some(target_commit_id),
        params,
        uri,
        user,
    )
    .await
}

async fn ancestor_map(
    state: &AppState,
    project_id: &str,
    start: &str,
) -> Result<BTreeMap<String, Value>, String> {
    let mut pending = vec![start.to_string()];
    let mut ancestors = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if ancestors.contains_key(&id) {
            continue;
        }
        let Some((_, commit)) = load_commit(state, project_id, &id).await? else {
            return Err(format!("commit '{id}' does not exist"));
        };
        let parents = commit
            .get("previousCommit")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|parent| {
                parent.as_str().map(str::to_string).or_else(|| {
                    parent
                        .get("@id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            });
        pending.extend(parents);
        ancestors.insert(id, commit);
    }
    Ok(ancestors)
}

fn common_ancestor(
    target: &BTreeMap<String, Value>,
    source: &BTreeMap<String, Value>,
) -> Option<String> {
    target
        .keys()
        .filter(|id| source.contains_key(*id))
        .max_by_key(|id| {
            target
                .get(*id)
                .and_then(|commit| commit.get("_createdAt").and_then(Value::as_u64))
                .unwrap_or(0)
        })
        .cloned()
}

fn three_way_merge<T: Clone + PartialEq>(
    base: &BTreeMap<String, T>,
    target: &BTreeMap<String, T>,
    source: &BTreeMap<String, T>,
) -> Result<BTreeMap<String, T>, String> {
    let mut keys: HashSet<String> = base.keys().cloned().collect();
    keys.extend(target.keys().cloned());
    keys.extend(source.keys().cloned());
    let mut merged = BTreeMap::new();
    let mut keys: Vec<String> = keys.into_iter().collect();
    keys.sort();
    for key in keys {
        let base_value = base.get(&key);
        let target_value = target.get(&key);
        let source_value = source.get(&key);
        let selected = if target_value == source_value {
            target_value
        } else if target_value == base_value {
            source_value
        } else if source_value == base_value {
            target_value
        } else {
            return Err(key);
        };
        if let Some(value) = selected {
            merged.insert(key, value.clone());
        }
    }
    Ok(merged)
}

pub(crate) async fn merge_branch(
    State(state): State<AppState>,
    Path((project_id, branch_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.branch.merge", &branch_id).await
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
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user)
        }
    };
    let Some((target_id, target)) =
        (match find_record(&state, &project_id, BRANCHES, &branch_id).await {
            Ok(value) => value,
            Err(error) => return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
        })
    else {
        return error_json(StatusCode::NOT_FOUND, "Target branch not found", &user);
    };
    let Some(source_request) = ref_field(&body, &["sourceBranch", "source", "branch", "head"])
    else {
        return error_json(StatusCode::BAD_REQUEST, "sourceBranch is required", &user);
    };
    let Some((_, source)) = (match find_record(&state, &project_id, BRANCHES, &source_request).await
    {
        Ok(value) => value,
        Err(error) => return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Source branch not found", &user);
    };
    let Some(source_commit_id) = ref_field(&source, &["head"]) else {
        return error_json(StatusCode::CONFLICT, "Source branch has no head", &user);
    };
    let Some((_, source_commit)) = (match load_commit(&state, &project_id, &source_commit_id).await
    {
        Ok(value) => value,
        Err(error) => return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Source commit not found", &user);
    };
    let target_commit = ref_field(&target, &["head"]).unwrap_or_default();
    if target_commit == source_commit_id {
        if let Err(error) = lock.release().await {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
        }
        return ok_json(public_record(target), &user);
    }
    let Some((_, target_commit_value)) =
        (match load_commit(&state, &project_id, &target_commit).await {
            Ok(value) => value,
            Err(error) => return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
        })
    else {
        return error_json(StatusCode::NOT_FOUND, "Target commit not found", &user);
    };
    let target_ancestors = match ancestor_map(&state, &project_id, &target_commit).await {
        Ok(value) => value,
        Err(error) => return error_json(StatusCode::CONFLICT, error, &user),
    };
    let source_ancestors = match ancestor_map(&state, &project_id, &source_commit_id).await {
        Ok(value) => value,
        Err(error) => return error_json(StatusCode::CONFLICT, error, &user),
    };
    let Some(base_id) = common_ancestor(&target_ancestors, &source_ancestors) else {
        return error_json(
            StatusCode::CONFLICT,
            "Branches have no common ancestor",
            &user,
        );
    };
    let Some(base) = target_ancestors
        .get(&base_id)
        .or_else(|| source_ancestors.get(&base_id))
    else {
        return error_json(StatusCode::CONFLICT, "Common ancestor not found", &user);
    };
    let merged_files = match three_way_merge(
        &commit_files(base),
        &commit_files(&target_commit_value),
        &commit_files(&source_commit),
    ) {
        Ok(value) => value,
        Err(path) => {
            return error_json(
                StatusCode::CONFLICT,
                format!("Merge conflict in file '{path}'"),
                &user,
            )
        }
    };
    let merged_relationships = match three_way_merge(
        &object_map(&commit_records(base, "_externalRelationships")),
        &object_map(&commit_records(
            &target_commit_value,
            "_externalRelationships",
        )),
        &object_map(&commit_records(&source_commit, "_externalRelationships")),
    ) {
        Ok(value) => value,
        Err(id) => {
            return error_json(
                StatusCode::CONFLICT,
                format!("Merge conflict in ExternalRelationship '{id}'"),
                &user,
            )
        }
    };
    let merged_usages = match three_way_merge(
        &object_map(&commit_records(base, "_projectUsages")),
        &object_map(&commit_records(&target_commit_value, "_projectUsages")),
        &object_map(&commit_records(&source_commit, "_projectUsages")),
    ) {
        Ok(value) => value,
        Err(id) => {
            return error_json(
                StatusCode::CONFLICT,
                format!("Merge conflict in ProjectUsage '{id}'"),
                &user,
            )
        }
    };
    let mut files_payload = serde_json::Map::new();
    let target_files = commit_files(&target_commit_value);
    for (path, content) in &merged_files {
        if target_files.get(path) != Some(content) {
            files_payload.insert(path.clone(), json!(content));
        }
    }
    for path in target_files
        .keys()
        .filter(|path| !merged_files.contains_key(*path))
    {
        files_payload.insert(path.clone(), Value::Null);
    }
    let target_relationships = object_map(&commit_records(
        &target_commit_value,
        "_externalRelationships",
    ));
    let target_usages = object_map(&commit_records(&target_commit_value, "_projectUsages"));
    let deleted_relationships = target_relationships
        .keys()
        .filter(|id| !merged_relationships.contains_key(*id))
        .cloned();
    let deleted_usages = target_usages
        .keys()
        .filter(|id| !merged_usages.contains_key(*id))
        .cloned();
    let payload = json!({
        "description": string_field(&body, &["description", "message"]).unwrap_or("Merge branch"),
        "previousCommit": target_commit,
        "branch": target_id,
        "files": files_payload,
        "externalRelationships": merged_relationships.iter()
            .filter(|(id, value)| target_relationships.get(*id) != Some(*value))
            .map(|(_, value)| value.clone()).collect::<Vec<_>>(),
        "projectUsages": merged_usages.iter()
            .filter(|(id, value)| target_usages.get(*id) != Some(*value))
            .map(|(_, value)| value.clone()).collect::<Vec<_>>(),
        "delete": deleted_relationships.chain(deleted_usages).collect::<Vec<_>>(),
    });
    let response = create_commit_impl(&state, &project_id, &user, &payload).await;
    if let Err(error) = lock.release().await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    response
}

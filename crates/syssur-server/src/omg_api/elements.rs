use super::common::{
    collect_omg_elements, commit_records, element_uuid, error_json, find_element, graph_for_commit,
    load_commit, ok_json, page_response, reference,
};
use super::{
    json, normative_element_uuid, AppState, AuthenticatedUser, DefinitionGraph, ElementId, HashMap,
    HashSet, OriginalUri, Path, Query, Response, State, StatusCode, Value,
};

pub(crate) async fn list_elements(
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
    let (_, graph) = graph_for_commit(&state, &project_id, &commit, &user).await;
    page_response(
        collect_omg_elements(&graph, &project_id),
        &params,
        &uri,
        &user,
    )
}

pub(crate) async fn get_element(
    State(state): State<AppState>,
    Path((project_id, commit_id, element_id)): Path<(String, String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let commit = match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => commit,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let (_, graph) = graph_for_commit(&state, &project_id, &commit, &user).await;
    find_element(&collect_omg_elements(&graph, &project_id), &element_id)
        .map(|element| ok_json(element, &user))
        .unwrap_or_else(|| {
            error_json(
                StatusCode::NOT_FOUND,
                format!("Element '{element_id}' not found or hidden by RBAC policy"),
                &user,
            )
        })
}

pub(crate) async fn list_roots(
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
    let (_, graph) = graph_for_commit(&state, &project_id, &commit, &user).await;
    let roots = collect_omg_elements(&graph, &project_id)
        .into_iter()
        .filter(|element| element.get("owner").is_none())
        .collect();
    page_response(roots, &params, &uri, &user)
}

pub(super) fn model_relationships(
    graph: &DefinitionGraph,
    project_id: &str,
    raw: Option<&DefinitionGraph>,
) -> Vec<Value> {
    let visible_elements = collect_omg_elements(graph, project_id);
    let visible_qualified: HashSet<String> = visible_elements
        .iter()
        .filter_map(|element| {
            element
                .get("qualifiedName")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let known_qualified: HashSet<String> = raw
        .map(|raw| collect_omg_elements(raw, project_id))
        .unwrap_or_default()
        .iter()
        .filter_map(|element| {
            element
                .get("qualifiedName")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| {
            [relationship.source.as_str(), relationship.target.as_str()]
                .into_iter()
                .all(|endpoint| {
                    !known_qualified.contains(endpoint) || visible_qualified.contains(endpoint)
                })
        })
        .map(|relationship| {
            let source_id = ElementId::new(&relationship.source);
            let target_id = ElementId::new(&relationship.target);
            json!({
                "@id": graph.element_uuids.get(&relationship.id)
                    .cloned()
                    .unwrap_or_else(|| normative_element_uuid(relationship.id.as_str(), false, false)),
                "@type": relationship.metaclass,
                "name": relationship.name.clone().unwrap_or_default(),
                "description": "",
                "source": relationship.source,
                "target": relationship.target,
                "elementEnd": [
                    reference(element_uuid(graph, &source_id)),
                    reference(element_uuid(graph, &target_id)),
                ],
            })
        })
        .collect()
}

pub(super) fn semantic_record_visible(
    record: &Value,
    graph: &DefinitionGraph,
    project_id: &str,
    raw: &DefinitionGraph,
) -> bool {
    if record
        .get("@type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind != "ExternalRelationship")
    {
        return true;
    }
    let visible_identifiers: HashSet<String> = collect_omg_elements(graph, project_id)
        .iter()
        .flat_map(|element| {
            ["@id", "qualifiedName", "name"].iter().filter_map(|key| {
                element
                    .get(*key)
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .collect();
    let known_identifiers: HashSet<String> = collect_omg_elements(raw, project_id)
        .iter()
        .flat_map(|element| {
            ["@id", "qualifiedName", "name"].iter().filter_map(|key| {
                element
                    .get(*key)
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .collect();
    !record
        .get("elementEnd")
        .map(|value| match value {
            Value::Array(values) => values.clone(),
            Value::String(text) => vec![json!(text)],
            Value::Object(_) => vec![value.clone()],
            _ => Vec::new(),
        })
        .unwrap_or_default()
        .into_iter()
        .filter_map(|endpoint| {
            endpoint.as_str().map(str::to_string).or_else(|| {
                endpoint
                    .get("@id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .any(|endpoint| {
            known_identifiers.contains(&endpoint) && !visible_identifiers.contains(&endpoint)
        })
}

pub(super) fn relationship_records(
    commit: &Value,
    graph: &DefinitionGraph,
    project_id: &str,
    raw: &DefinitionGraph,
) -> Vec<Value> {
    let mut relationships = model_relationships(graph, project_id, Some(raw));
    for relationship in commit_records(commit, "_externalRelationships") {
        if semantic_record_visible(&relationship, graph, project_id, raw) {
            relationships.push(relationship);
        }
    }
    relationships
}

pub(super) fn relationship_matches(
    relationship: &Value,
    selected: &Value,
    direction: &str,
) -> bool {
    let selected_ids: HashSet<String> = ["@id", "qualifiedName", "name"]
        .iter()
        .filter_map(|key| {
            selected
                .get(*key)
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let source_matches = selected_ids
        .iter()
        .any(|id| relationship.get("source").and_then(Value::as_str) == Some(id.as_str()));
    let target_matches = selected_ids
        .iter()
        .any(|id| relationship.get("target").and_then(Value::as_str) == Some(id.as_str()));
    let ends: Vec<String> = relationship
        .get("elementEnd")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|endpoint| {
            endpoint.as_str().map(str::to_string).or_else(|| {
                endpoint
                    .get("@id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .collect();
    let has_end = ends.iter().any(|id| selected_ids.contains(id));
    match direction {
        "in" => target_matches || (!source_matches && has_end),
        "out" => source_matches || (!target_matches && has_end),
        _ => source_matches || target_matches || has_end,
    }
}

pub(crate) async fn list_element_relationships(
    State(state): State<AppState>,
    Path((project_id, commit_id, element_id)): Path<(String, String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let direction = params
        .get("direction")
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "both".to_string());
    if !matches!(direction.as_str(), "in" | "out" | "both") {
        return error_json(
            StatusCode::BAD_REQUEST,
            "direction must be one of in, out, both",
            &user,
        );
    }
    let commit = match load_commit(&state, &project_id, &commit_id).await {
        Ok(Some((_, commit))) => commit,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Commit not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let (raw, graph) = graph_for_commit(&state, &project_id, &commit, &user).await;
    let elements = collect_omg_elements(&graph, &project_id);
    let Some(selected) = find_element(&elements, &element_id) else {
        return error_json(
            StatusCode::NOT_FOUND,
            "Element not found or hidden by RBAC policy",
            &user,
        );
    };
    let relationships = relationship_records(&commit, &graph, &project_id, &raw)
        .into_iter()
        .filter(|relationship| relationship_matches(relationship, &selected, &direction))
        .collect();
    page_response(relationships, &params, &uri, &user)
}

use super::common::{
    collect_omg_elements, commit_records, created_json, error_json, find_record, graph_for_commit,
    load_commit, load_records, no_content, now_millis, ok_json, page_response, project_exists,
    public_record, public_values, ref_field, reference, require_editor, save_record, stable_uuid,
    string_field, QUERIES,
};
use super::elements::relationship_records;
use super::{
    json, AppState, AuthenticatedUser, HashMap, HashSet, Json, Map, OriginalUri, Path,
    ProjectStore, Query, Response, State, StatusCode, UserIdentity, Value,
};

pub(super) fn value_equals(actual: &Value, expected: &Value) -> bool {
    if let (Some(actual), Some(expected)) = (
        actual
            .as_str()
            .or_else(|| actual.get("@id").and_then(Value::as_str)),
        expected
            .as_str()
            .or_else(|| expected.get("@id").and_then(Value::as_str)),
    ) {
        return actual == expected;
    }
    if let Some(array) = actual.as_array() {
        return array.iter().any(|value| value_equals(value, expected));
    }
    actual == expected
}

pub(super) fn lookup_path(value: &Value, path: &str) -> Option<Value> {
    let mut current = value;
    for component in path.split('.').filter(|component| !component.is_empty()) {
        current = current.get(component)?;
    }
    Some(current.clone())
}

pub(super) fn matches_query_filter(record: &Value, filter: &Value) -> bool {
    match filter {
        Value::Null => true,
        Value::Bool(value) => *value,
        Value::Array(values) => values
            .iter()
            .all(|constraint| matches_query_filter(record, constraint)),
        Value::Object(object) => {
            if let Some(and) = object.get("and").and_then(Value::as_array) {
                return and
                    .iter()
                    .all(|constraint| matches_query_filter(record, constraint));
            }
            if let Some(any) = object
                .get("or")
                .and_then(Value::as_array)
                .or_else(|| object.get("any").and_then(Value::as_array))
            {
                return any
                    .iter()
                    .any(|constraint| matches_query_filter(record, constraint));
            }
            if let Some(parts) = object.get("part").and_then(Value::as_array) {
                let any = string_field(filter, &["operator", "join"])
                    .is_some_and(|operator| operator.eq_ignore_ascii_case("or"));
                return if any {
                    parts
                        .iter()
                        .any(|constraint| matches_query_filter(record, constraint))
                } else {
                    parts
                        .iter()
                        .all(|constraint| matches_query_filter(record, constraint))
                };
            }
            if let Some(property) = string_field(filter, &["property", "field", "left", "path"]) {
                let expected = object.get("value").unwrap_or(&Value::Null);
                let actual = lookup_path(record, property).unwrap_or(Value::Null);
                let operator = string_field(filter, &["operator", "op"]).unwrap_or("=");
                return match operator.to_ascii_lowercase().as_str() {
                    "!=" | "ne" | "not" => !value_equals(&actual, expected),
                    "contains" => actual
                        .to_string()
                        .to_ascii_lowercase()
                        .contains(&expected.to_string().trim_matches('"').to_ascii_lowercase()),
                    "in" => expected.as_array().is_some_and(|values| {
                        values.iter().any(|item| value_equals(&actual, item))
                    }),
                    "exists" => !actual.is_null(),
                    _ => value_equals(&actual, expected),
                };
            }
            let ignored = ["operator", "join", "part", "and", "or", "any"];
            object
                .iter()
                .filter(|(key, _)| !ignored.contains(&key.as_str()))
                .all(|(property, expected)| {
                    lookup_path(record, property)
                        .is_some_and(|actual| value_equals(&actual, expected))
                })
        }
        _ => false,
    }
}

pub(super) fn project_select(record: Value, select: &[String]) -> Value {
    if select.is_empty() {
        return record;
    }
    let Some(source) = record.as_object() else {
        return record;
    };
    let mut destination = Map::new();
    for key in ["@id", "@type"] {
        if let Some(value) = source.get(key) {
            destination.insert(key.to_string(), value.clone());
        }
    }
    for key in select {
        if let Some(value) = source.get(key) {
            destination.insert(key.clone(), value.clone());
        }
    }
    Value::Object(destination)
}

pub(super) fn select_values(query: &Value) -> Vec<String> {
    match query.get("select") {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(value)) => value
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn sort_query_results(mut values: Vec<Value>, query: &Value) -> Vec<Value> {
    let Some(order) = query.get("orderBy").or_else(|| query.get("order_by")) else {
        return values;
    };
    let (field, descending) = if let Some(field) = order.as_str() {
        (
            field.trim_start_matches('-').to_string(),
            field.starts_with('-'),
        )
    } else if let Some(array) = order.as_array() {
        let field = array
            .first()
            .and_then(Value::as_str)
            .unwrap_or("@id")
            .to_string();
        (
            field.trim_start_matches('-').to_string(),
            field.starts_with('-'),
        )
    } else {
        (
            string_field(order, &["property", "field"])
                .unwrap_or("@id")
                .to_string(),
            string_field(order, &["direction"])
                .is_some_and(|direction| direction.eq_ignore_ascii_case("desc")),
        )
    };
    values.sort_by(|left, right| {
        let left = lookup_path(left, &field)
            .map(|value| value.to_string())
            .unwrap_or_default();
        let right = lookup_path(right, &field)
            .map(|value| value.to_string())
            .unwrap_or_default();
        if descending {
            right.cmp(&left)
        } else {
            left.cmp(&right)
        }
    });
    values
}

pub(super) async fn execute_query(
    state: &AppState,
    project_id: &str,
    commit_id: &str,
    query: &Value,
    user: &UserIdentity,
) -> Result<Vec<Value>, String> {
    let (_, commit) = load_commit(state, project_id, commit_id)
        .await?
        .ok_or_else(|| "Commit not found".to_string())?;
    let (raw, graph) = graph_for_commit(state, project_id, &commit, user).await;
    let mut records = collect_omg_elements(&graph, project_id);
    records.extend(relationship_records(&commit, &graph, project_id, &raw));
    records.extend(commit_records(&commit, "_projectUsages"));
    let filter = query
        .get("where")
        .or_else(|| query.get("constraint"))
        .cloned()
        .unwrap_or(Value::Null);
    let scope = query
        .get("scope")
        .and_then(|scope| {
            scope
                .as_array()
                .cloned()
                .or_else(|| Some(vec![scope.clone()]))
        })
        .unwrap_or_default();
    let scope_types: HashSet<String> = scope
        .iter()
        .filter_map(|value| {
            value.as_str().map(str::to_string).or_else(|| {
                value
                    .get("@type")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .filter(|value| !matches!(value.as_str(), "Project" | "Commit"))
        .collect();
    let select = select_values(query);
    let mut results: Vec<Value> = records
        .into_iter()
        .filter(|record| matches_query_filter(record, &filter))
        .filter(|record| {
            scope_types.is_empty()
                || record
                    .get("@type")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| scope_types.contains(kind))
        })
        .map(|record| project_select(record, &select))
        .collect();
    results = sort_query_results(results, query);
    Ok(results)
}

pub(crate) async fn list_queries(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    match load_records(&state, &project_id, QUERIES).await {
        Ok(values) => page_response(public_values(values), &params, &uri, &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(super) fn normalize_query(project_id: &str, id: String, body: &Value) -> Result<Value, String> {
    let mut query = body.as_object().cloned().ok_or("Query must be an object")?;
    query.insert("@id".to_string(), json!(id));
    query.insert("@type".to_string(), json!("Query"));
    query.entry("name".to_string()).or_insert_with(|| json!(""));
    query
        .entry("description".to_string())
        .or_insert_with(|| json!(""));
    query
        .entry("select".to_string())
        .or_insert_with(|| json!([]));
    query
        .entry("scope".to_string())
        .or_insert_with(|| json!([]));
    query
        .entry("where".to_string())
        .or_insert_with(|| Value::Null);
    query
        .entry("orderBy".to_string())
        .or_insert_with(|| Value::Null);
    query.insert(
        "owningProject".to_string(),
        reference(stable_uuid("project", project_id)),
    );
    Ok(Value::Object(query))
}

pub(crate) async fn create_query(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.query.create", &project_id).await
    {
        return *response;
    }
    if !project_exists(&state, &project_id).await {
        return error_json(StatusCode::NOT_FOUND, "Project not found", &user);
    }
    let name = string_field(&body, &["name"]).unwrap_or("");
    let requested_id = string_field(&body, &["@id", "id"]);
    let id = requested_id
        .map(str::to_string)
        .unwrap_or_else(|| stable_uuid("query", &format!("{project_id}:{name}:{}", now_millis())));
    if let Ok(Some(_)) = find_record(&state, &project_id, QUERIES, &id).await {
        return error_json(StatusCode::CONFLICT, "Query already exists", &user);
    }
    let query = match normalize_query(&project_id, id.clone(), &body) {
        Ok(query) => query,
        Err(error) => return error_json(StatusCode::BAD_REQUEST, error, &user),
    };
    if let Err(error) = save_record(&state, &project_id, QUERIES, &id, &query).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
    }
    created_json(query, &user)
}

pub(crate) async fn get_query(
    State(state): State<AppState>,
    Path((project_id, query_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    match find_record(&state, &project_id, QUERIES, &query_id).await {
        Ok(Some((_, query))) => ok_json(public_record(query), &user),
        Ok(None) => error_json(StatusCode::NOT_FOUND, "Query not found", &user),
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(crate) async fn update_query(
    State(state): State<AppState>,
    Path((project_id, query_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.query.update", &query_id).await
    {
        return *response;
    }
    let Some((record_id, existing)) =
        (match find_record(&state, &project_id, QUERIES, &query_id).await {
            Ok(value) => value,
            Err(error) => {
                return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
            }
        })
    else {
        return error_json(StatusCode::NOT_FOUND, "Query not found", &user);
    };
    let mut merged = existing.as_object().cloned().unwrap_or_default();
    if let Some(update) = body.as_object() {
        for (key, value) in update {
            if key != "@id" && key != "@type" && key != "owningProject" {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    let query = match normalize_query(&project_id, record_id.clone(), &Value::Object(merged)) {
        Ok(query) => query,
        Err(error) => return error_json(StatusCode::BAD_REQUEST, error, &user),
    };
    if let Err(error) = save_record(&state, &project_id, QUERIES, &record_id, &query).await {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
    }
    ok_json(query, &user)
}

pub(crate) async fn delete_query(
    State(state): State<AppState>,
    Path((project_id, query_id)): Path<(String, String)>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if let Err(response) =
        require_editor(&state, &project_id, &user, "omg.query.delete", &query_id).await
    {
        return *response;
    }
    let Some((record_id, _)) = (match find_record(&state, &project_id, QUERIES, &query_id).await {
        Ok(value) => value,
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    }) else {
        return error_json(StatusCode::NOT_FOUND, "Query not found", &user);
    };
    if let Err(error) = state
        .store
        .delete_api_record(&project_id, QUERIES, &record_id)
        .await
    {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, error.to_string(), &user);
    }
    no_content(&user)
}

pub(crate) async fn get_query_results(
    State(state): State<AppState>,
    Path((project_id, query_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let query = match find_record(&state, &project_id, QUERIES, &query_id).await {
        Ok(Some((_, query))) => query,
        Ok(None) => return error_json(StatusCode::NOT_FOUND, "Query not found", &user),
        Err(error) => {
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user);
        }
    };
    let commit_id = ref_field(&query, &["commit", "commitId"])
        .or_else(|| {
            query
                .get("scope")
                .and_then(|scope| ref_field(scope, &["commit"]))
        })
        .unwrap_or_else(|| "head".to_string());
    match execute_query(&state, &project_id, &commit_id, &query, &user).await {
        Ok(results) => page_response(results, &params, &uri, &user),
        Err(error) if error == "Commit not found" => {
            error_json(StatusCode::NOT_FOUND, error, &user)
        }
        Err(error) => error_json(StatusCode::INTERNAL_SERVER_ERROR, error, &user),
    }
}

pub(super) fn inline_get_query(params: &HashMap<String, String>) -> Result<Value, String> {
    if let Some(encoded) = params.get("query") {
        return serde_json::from_str(encoded).map_err(|error| error.to_string());
    }
    let mut query = Map::new();
    for (key, raw) in params {
        if key.starts_with("page[") || key == "query" || key == "commit" || key == "commitId" {
            continue;
        }
        let parsed: Value =
            serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()));
        query.insert(key.clone(), parsed);
    }
    Ok(Value::Object(query))
}

pub(crate) async fn get_query_results_commit(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let query = match inline_get_query(&params) {
        Ok(query) => query,
        Err(error) => return error_json(StatusCode::BAD_REQUEST, error, &user),
    };
    match execute_query(&state, &project_id, &commit_id, &query, &user).await {
        Ok(results) => page_response(results, &params, &uri, &user),
        Err(error) => error_json(StatusCode::NOT_FOUND, error, &user),
    }
}

pub(crate) async fn post_query_results_commit(
    State(state): State<AppState>,
    Path((project_id, commit_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(query): Json<Value>,
) -> Response {
    match execute_query(&state, &project_id, &commit_id, &query, &user).await {
        Ok(results) => page_response(results, &params, &uri, &user),
        Err(error) => error_json(StatusCode::NOT_FOUND, error, &user),
    }
}

pub(crate) async fn get_query_results_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    params: Query<HashMap<String, String>>,
    uri: OriginalUri,
    user: AuthenticatedUser,
) -> Response {
    get_query_results_commit(
        State(state),
        Path((project_id, "head".to_string())),
        params,
        uri,
        user,
    )
    .await
}

pub(crate) async fn post_query_results_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    OriginalUri(uri): OriginalUri,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(query): Json<Value>,
) -> Response {
    post_query_results_commit(
        State(state),
        Path((project_id, "head".to_string())),
        Query(params),
        OriginalUri(uri),
        AuthenticatedUser(user),
        Json(query),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_descending_order_by_normalizes_field_name() {
        let values = vec![
            json!({"@id":"a","name":"alpha"}),
            json!({"@id":"z","name":"zeta"}),
            json!({"@id":"m","name":"middle"}),
        ];
        let sorted = sort_query_results(values, &json!({"orderBy":"-name"}));
        let names: Vec<&str> = sorted
            .iter()
            .filter_map(|value| value.get("name").and_then(Value::as_str))
            .collect();
        assert_eq!(names, vec!["zeta", "middle", "alpha"]);
    }
}

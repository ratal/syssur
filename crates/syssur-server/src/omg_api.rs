//! OMG Systems Modeling API & Services Part 3 (REST/HTTP PSM) under `/api/omg/v2`.

mod commits;
mod common;
mod elements;
mod projects;
mod queries;
mod versioning;

pub(crate) use commits::create_commit;
pub(crate) use elements::{get_element, list_element_relationships, list_elements, list_roots};
pub(crate) use projects::{
    create_branch, create_project, create_tag, delete_branch, delete_project, delete_tag,
    get_branch, get_project, get_tag, list_branches, list_projects, list_tags, update_project,
};
pub(crate) use queries::{
    create_query, delete_query, get_query, get_query_results, get_query_results_commit,
    get_query_results_project, list_queries, post_query_results_commit, post_query_results_project,
    update_query,
};
pub(crate) use versioning::{
    commit_diff, commit_diff_to, get_change, get_commit, list_changes, list_commits, merge_branch,
};

use crate::{oslc, rbac, with_cors_and_identity, AppState, AuthenticatedUser};
use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};
use syssur_auth::{LocalPolicy, Role, UserIdentity};
use syssur_collab::FileDoc;
use syssur_lang::interchange::normative_element_uuid;
use syssur_lang::visibility::{policy_filtered_graph, project_file_for_policy, FileProjection};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, ElementId};
use syssur_store::{ProjectMutation, ProjectStore, StoredApiRecord, StoredFileSnapshot};

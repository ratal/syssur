//! Repository permission synchronization for GitHub, GitLab, and Gitea,
//! mapping collaborator / project member permissions into Syssur RBAC roles
//! and package visibility rules (`PolicyFileSpec`-compatible JSON).

use crate::StoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeKind {
    #[serde(rename = "github", alias = "git-hub")]
    GitHub,
    #[serde(rename = "gitlab", alias = "git-lab")]
    GitLab,
    Gitea,
}

impl ForgeKind {
    pub fn default_api_base(self) -> &'static str {
        match self {
            Self::GitHub => "https://api.github.com",
            Self::GitLab => "https://gitlab.com/api/v4",
            Self::Gitea => "http://localhost:3000/api/v1",
        }
    }

    pub fn env_token_var(self) -> &'static str {
        match self {
            Self::GitHub => "GITHUB_TOKEN",
            Self::GitLab => "GITLAB_TOKEN",
            Self::Gitea => "GITEA_TOKEN",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeRole {
    Viewer,
    Verifier,
    #[default]
    Editor,
    Admin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeVisibility {
    #[default]
    WhiteBox,
    BlackBox,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPackageRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_permission: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_user: Option<String>,
    pub package: String,
    pub visibility: ForgeVisibility,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForgeSyncConfig {
    pub kind: ForgeKind,
    #[serde(default)]
    pub api_base_url: Option<String>,
    pub repo: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub default_visibility: ForgeVisibility,
    #[serde(default)]
    pub team_package_rules: Vec<TeamPackageRule>,
    #[serde(default)]
    pub repo_packages: Vec<String>,
}

/// JSON-compatible with `syssur_cli::policy::PolicyFileSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedPolicySpec {
    pub role: ForgeRole,
    pub default_visibility: ForgeVisibility,
    pub packages: BTreeMap<String, ForgeVisibility>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedMemberPermission {
    pub username: String,
    pub forge_permission: String,
    pub role: ForgeRole,
    pub packages: BTreeMap<String, ForgeVisibility>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgePermissionSyncResult {
    pub forge: ForgeKind,
    pub repo: String,
    pub api_base_url: String,
    pub synced_at_unix: u64,
    pub members: Vec<SyncedMemberPermission>,
    pub policy_for_user: Option<SyncedPolicySpec>,
}

fn resolve_token(cfg: &ForgeSyncConfig) -> Option<String> {
    if let Some(ref t) = cfg.token {
        let trimmed = t.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(t) = std::env::var("SYSSUR_FORGE_TOKEN") {
        let trimmed = t.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(t) = std::env::var(cfg.kind.env_token_var()) {
        let trimmed = t.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

fn map_github_permission_str(perm: &str) -> (ForgeRole, bool) {
    match perm.trim().to_ascii_lowercase().as_str() {
        "admin" | "maintain" => (ForgeRole::Admin, false),
        "write" | "push" => (ForgeRole::Editor, false),
        "triage" => (ForgeRole::Verifier, false),
        "read" | "pull" => (ForgeRole::Viewer, false),
        "none" => (ForgeRole::Viewer, true),
        _ => (ForgeRole::Viewer, false),
    }
}

fn map_github_permissions_obj(item: &Value) -> (String, ForgeRole, bool) {
    if let Some(role_name) = item.get("role_name").and_then(Value::as_str) {
        let (role, denied) = map_github_permission_str(role_name);
        return (role_name.to_string(), role, denied);
    }
    let perms = item.get("permissions");
    let flag = |k: &str| {
        perms
            .and_then(|p| p.get(k))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    if flag("admin") {
        ("admin".to_string(), ForgeRole::Admin, false)
    } else if flag("maintain") {
        ("maintain".to_string(), ForgeRole::Admin, false)
    } else if flag("push") {
        ("write".to_string(), ForgeRole::Editor, false)
    } else if flag("triage") {
        ("triage".to_string(), ForgeRole::Verifier, false)
    } else if flag("pull") {
        ("read".to_string(), ForgeRole::Viewer, false)
    } else {
        ("none".to_string(), ForgeRole::Viewer, true)
    }
}

fn map_gitlab_access_level(level: i64) -> (String, ForgeRole, bool) {
    if level >= 40 {
        (format!("access_level={level}"), ForgeRole::Admin, false)
    } else if level >= 30 {
        (format!("access_level={level}"), ForgeRole::Editor, false)
    } else if level >= 20 {
        (format!("access_level={level}"), ForgeRole::Verifier, false)
    } else if level >= 10 {
        (format!("access_level={level}"), ForgeRole::Viewer, false)
    } else {
        (format!("access_level={level}"), ForgeRole::Viewer, true)
    }
}

fn map_gitea_permission_str(perm: &str) -> (ForgeRole, bool) {
    match perm.trim().to_ascii_lowercase().as_str() {
        "admin" | "owner" => (ForgeRole::Admin, false),
        "write" => (ForgeRole::Editor, false),
        "read" => (ForgeRole::Viewer, false),
        "none" => (ForgeRole::Viewer, true),
        _ => (ForgeRole::Viewer, false),
    }
}

fn map_gitea_permissions_obj(item: &Value) -> (String, ForgeRole, bool) {
    if let Some(p) = item.get("permission").and_then(Value::as_str) {
        let (role, denied) = map_gitea_permission_str(p);
        return (p.to_string(), role, denied);
    }
    let perms = item.get("permissions");
    let flag = |k: &str| {
        perms
            .and_then(|p| p.get(k))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    if flag("admin") {
        ("admin".to_string(), ForgeRole::Admin, false)
    } else if flag("push") {
        ("write".to_string(), ForgeRole::Editor, false)
    } else if flag("pull") {
        ("read".to_string(), ForgeRole::Viewer, false)
    } else {
        ("none".to_string(), ForgeRole::Viewer, true)
    }
}

pub fn map_repo_access_to_package_rules(
    role: ForgeRole,
    denied: bool,
    packages: &[String],
) -> BTreeMap<String, ForgeVisibility> {
    let vis = if denied {
        ForgeVisibility::Deny
    } else {
        match role {
            ForgeRole::Admin | ForgeRole::Editor => ForgeVisibility::WhiteBox,
            ForgeRole::Verifier | ForgeRole::Viewer => ForgeVisibility::BlackBox,
        }
    };
    packages.iter().map(|pkg| (pkg.clone(), vis)).collect()
}

fn compute_member_packages(
    username: &str,
    forge_perm: &str,
    role: ForgeRole,
    denied: bool,
    cfg: &ForgeSyncConfig,
) -> BTreeMap<String, ForgeVisibility> {
    let mut pkgs = map_repo_access_to_package_rules(role, denied, &cfg.repo_packages);
    for rule in &cfg.team_package_rules {
        let user_ok = rule
            .match_user
            .as_deref()
            .is_none_or(|u| u.eq_ignore_ascii_case(username));
        let perm_ok = rule
            .match_permission
            .as_deref()
            .is_none_or(|p| p.eq_ignore_ascii_case(forge_perm));
        if user_ok && perm_ok && !rule.package.trim().is_empty() {
            pkgs.insert(rule.package.clone(), rule.visibility);
        }
    }
    pkgs
}

fn fetch_json_sync(url: &str, headers: Vec<(String, String)>) -> Result<Value, StoreError> {
    let req = ehttp::Request::new(
        ehttp::Method::GET,
        url.to_string(),
        ehttp::Headers { headers },
    )
    .with_timeout(Some(std::time::Duration::from_secs(45)));
    let resp = ehttp::fetch_blocking(&req)
        .map_err(|e| StoreError::Git(format!("Forge HTTP request failed ({url}): {e}")))?;
    if !resp.ok {
        let body = String::from_utf8_lossy(&resp.bytes);
        return Err(StoreError::Git(format!(
            "Forge API error ({}) for {url}: {}",
            resp.status,
            body.trim()
        )));
    }
    serde_json::from_slice::<Value>(&resp.bytes)
        .map_err(|e| StoreError::Git(format!("Invalid JSON from forge API ({url}): {e}")))
}

fn forge_headers(kind: ForgeKind, token: Option<&str>) -> Vec<(String, String)> {
    let mut hdrs = vec![("User-Agent".to_string(), "syssur".to_string())];
    match kind {
        ForgeKind::GitHub => {
            hdrs.push((
                "Accept".to_string(),
                "application/vnd.github+json".to_string(),
            ));
            if let Some(tok) = token {
                hdrs.push(("Authorization".to_string(), format!("Bearer {tok}")));
            }
        }
        ForgeKind::GitLab => {
            hdrs.push(("Accept".to_string(), "application/json".to_string()));
            if let Some(tok) = token {
                hdrs.push(("PRIVATE-TOKEN".to_string(), tok.to_string()));
            }
        }
        ForgeKind::Gitea => {
            hdrs.push(("Accept".to_string(), "application/json".to_string()));
            if let Some(tok) = token {
                hdrs.push(("Authorization".to_string(), format!("token {tok}")));
            }
        }
    }
    hdrs
}

/// Queries forge permissions synchronously so callers can own one blocking admission permit.
pub fn sync_forge_permissions_blocking(
    cfg: &ForgeSyncConfig,
) -> Result<ForgePermissionSyncResult, StoreError> {
    let repo = cfg.repo.trim().trim_matches('/').to_string();
    if repo.is_empty() {
        return Err(StoreError::Git(
            "Repository slug cannot be empty".to_string(),
        ));
    }
    let api_base = cfg
        .api_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.kind.default_api_base())
        .trim_end_matches('/')
        .to_string();
    let token = resolve_token(cfg);
    let headers = forge_headers(cfg.kind, token.as_deref());

    let mut members: Vec<SyncedMemberPermission> = Vec::new();
    let mut policy_for_user: Option<SyncedPolicySpec> = None;

    match cfg.kind {
        ForgeKind::GitHub => {
            if let Some(ref target_user) = cfg.username {
                let u_enc = encode_uri_component(target_user);
                let url = format!("{api_base}/repos/{repo}/collaborators/{u_enc}/permission");
                let val = fetch_json_sync(&url, headers.clone())?;
                let perm = val
                    .get("permission")
                    .and_then(Value::as_str)
                    .unwrap_or("read");
                let (role, denied) = map_github_permission_str(perm);
                let pkgs = compute_member_packages(target_user, perm, role, denied, cfg);
                let default_vis = if denied {
                    ForgeVisibility::Deny
                } else {
                    cfg.default_visibility
                };
                policy_for_user = Some(SyncedPolicySpec {
                    role,
                    default_visibility: default_vis,
                    packages: pkgs.clone(),
                });
                members.push(SyncedMemberPermission {
                    username: target_user.clone(),
                    forge_permission: perm.to_string(),
                    role,
                    packages: pkgs,
                });
            } else {
                let url = format!("{api_base}/repos/{repo}/collaborators?per_page=100");
                let val = fetch_json_sync(&url, headers)?;
                let arr = val.as_array().ok_or_else(|| {
                    StoreError::Git("Expected array from GitHub collaborators API".to_string())
                })?;
                for item in arr {
                    let username = item
                        .get("login")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let (perm, role, denied) = map_github_permissions_obj(item);
                    let pkgs = compute_member_packages(&username, &perm, role, denied, cfg);
                    members.push(SyncedMemberPermission {
                        username,
                        forge_permission: perm,
                        role,
                        packages: pkgs,
                    });
                }
            }
        }
        ForgeKind::GitLab => {
            let encoded_repo = encode_uri_component(&repo);
            let url = format!("{api_base}/projects/{encoded_repo}/members/all?per_page=100");
            let val = fetch_json_sync(&url, headers)?;
            let arr = val.as_array().ok_or_else(|| {
                StoreError::Git("Expected array from GitLab members API".to_string())
            })?;
            for item in arr {
                let username = item
                    .get("username")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                let level = item
                    .get("access_level")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let (perm, role, denied) = map_gitlab_access_level(level);
                let pkgs = compute_member_packages(&username, &perm, role, denied, cfg);
                if cfg
                    .username
                    .as_deref()
                    .is_some_and(|u| u.eq_ignore_ascii_case(&username))
                {
                    let default_vis = if denied {
                        ForgeVisibility::Deny
                    } else {
                        cfg.default_visibility
                    };
                    policy_for_user = Some(SyncedPolicySpec {
                        role,
                        default_visibility: default_vis,
                        packages: pkgs.clone(),
                    });
                }
                members.push(SyncedMemberPermission {
                    username,
                    forge_permission: perm,
                    role,
                    packages: pkgs,
                });
            }
            if let Some(ref target_user) = cfg.username {
                if policy_for_user.is_none() {
                    let pkgs = map_repo_access_to_package_rules(
                        ForgeRole::Viewer,
                        true,
                        &cfg.repo_packages,
                    );
                    policy_for_user = Some(SyncedPolicySpec {
                        role: ForgeRole::Viewer,
                        default_visibility: ForgeVisibility::Deny,
                        packages: pkgs,
                    });
                    let _ = target_user;
                }
            }
        }
        ForgeKind::Gitea => {
            if let Some(ref target_user) = cfg.username {
                let u_enc = encode_uri_component(target_user);
                let url = format!("{api_base}/repos/{repo}/collaborators/{u_enc}/permission");
                let val = fetch_json_sync(&url, headers)?;
                let perm = val
                    .get("permission")
                    .and_then(Value::as_str)
                    .unwrap_or("read");
                let (role, denied) = map_gitea_permission_str(perm);
                let pkgs = compute_member_packages(target_user, perm, role, denied, cfg);
                let default_vis = if denied {
                    ForgeVisibility::Deny
                } else {
                    cfg.default_visibility
                };
                policy_for_user = Some(SyncedPolicySpec {
                    role,
                    default_visibility: default_vis,
                    packages: pkgs.clone(),
                });
                members.push(SyncedMemberPermission {
                    username: target_user.clone(),
                    forge_permission: perm.to_string(),
                    role,
                    packages: pkgs,
                });
            } else {
                let url = format!("{api_base}/repos/{repo}/collaborators");
                let val = fetch_json_sync(&url, headers)?;
                let arr = val.as_array().ok_or_else(|| {
                    StoreError::Git("Expected array from Gitea collaborators API".to_string())
                })?;
                for item in arr {
                    let username = item
                        .get("login")
                        .or_else(|| item.get("username"))
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let (perm, role, denied) = map_gitea_permissions_obj(item);
                    let pkgs = compute_member_packages(&username, &perm, role, denied, cfg);
                    members.push(SyncedMemberPermission {
                        username,
                        forge_permission: perm,
                        role,
                        packages: pkgs,
                    });
                }
            }
        }
    }

    let synced_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Ok(ForgePermissionSyncResult {
        forge: cfg.kind,
        repo,
        api_base_url: api_base,
        synced_at_unix,
        members,
        policy_for_user,
    })
}

/// Queries GitHub, GitLab, or Gitea permissions without blocking the Tokio worker.
pub async fn sync_forge_permissions(
    cfg: &ForgeSyncConfig,
) -> Result<ForgePermissionSyncResult, StoreError> {
    let cfg = cfg.clone();
    tokio::task::spawn_blocking(move || sync_forge_permissions_blocking(&cfg))
        .await
        .map_err(|error| StoreError::Git(format!("Forge sync task join error: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Path as AxumPath, Request};
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::{Json, Router};

    async fn mock_github_user_perm(
        AxumPath((_owner, _repo, user)): AxumPath<(String, String, String)>,
        req: Request,
    ) -> impl IntoResponse {
        if req
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            == Some("Bearer forbidden-tok")
        {
            return (StatusCode::FORBIDDEN, "Bad credentials").into_response();
        }
        let perm = match user.as_str() {
            "alice" => "admin",
            "bob" => "write",
            "veronika" => "triage",
            "guest" => "none",
            _ => "read",
        };
        Json(serde_json::json!({ "permission": perm })).into_response()
    }

    async fn mock_github_collabs() -> impl IntoResponse {
        Json(serde_json::json!([
            { "login": "alice", "role_name": "admin" },
            { "login": "bob", "permissions": { "admin": false, "push": true, "pull": true } },
            { "login": "carol", "permissions": { "admin": false, "push": false, "pull": true } }
        ]))
    }

    async fn mock_gitlab_members(
        AxumPath(project): AxumPath<String>,
        req: Request,
    ) -> impl IntoResponse {
        assert_eq!(project, "acme/sub/rover");
        assert_eq!(
            req.headers()
                .get("private-token")
                .and_then(|v| v.to_str().ok()),
            Some("gl-tok")
        );
        Json(serde_json::json!([
            { "username": "alice", "access_level": 50 },
            { "username": "bob", "access_level": 30 },
            { "username": "veronika", "access_level": 20 },
            { "username": "eve", "access_level": 10 }
        ]))
    }

    async fn mock_gitea_collabs(req: Request) -> impl IntoResponse {
        assert_eq!(
            req.headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok()),
            Some("token gt-tok")
        );
        Json(serde_json::json!([
            { "username": "gitea_admin", "permissions": { "admin": true, "push": true, "pull": true } },
            { "login": "gitea_reader", "permissions": { "admin": false, "push": false, "pull": true } }
        ]))
    }

    #[tokio::test]
    async fn syncs_permissions_from_mock_github_gitlab_and_gitea() {
        let app = Router::new()
            .route(
                "/repos/{owner}/{repo}/collaborators/{user}/permission",
                get(mock_github_user_perm),
            )
            .route(
                "/repos/{owner}/{repo}/collaborators",
                get(mock_github_collabs),
            )
            .route("/projects/{id}/members/all", get(mock_gitlab_members))
            .route(
                "/gitea/repos/{owner}/{repo}/collaborators",
                get(mock_gitea_collabs),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let base = format!("http://{addr}");

        // 1. GitHub single user with team package rule + repo_packages
        let gh_res = sync_forge_permissions(&ForgeSyncConfig {
            kind: ForgeKind::GitHub,
            api_base_url: Some(base.clone()),
            repo: "acme/rover".to_string(),
            token: Some("gh-tok".to_string()),
            username: Some("veronika".to_string()),
            default_visibility: ForgeVisibility::WhiteBox,
            team_package_rules: vec![TeamPackageRule {
                match_permission: Some("triage".to_string()),
                match_user: None,
                package: "SecretCore".to_string(),
                visibility: ForgeVisibility::Deny,
            }],
            repo_packages: vec!["RoverSystem".to_string()],
        })
        .await
        .expect("GitHub triage user sync");
        let pol = gh_res.policy_for_user.expect("policy_for_user");
        assert_eq!(pol.role, ForgeRole::Verifier);
        assert_eq!(
            pol.packages.get("RoverSystem"),
            Some(&ForgeVisibility::BlackBox)
        );
        assert_eq!(pol.packages.get("SecretCore"), Some(&ForgeVisibility::Deny));

        // 2. GitHub collaborators list
        let gh_list = sync_forge_permissions(&ForgeSyncConfig {
            kind: ForgeKind::GitHub,
            api_base_url: Some(base.clone()),
            repo: "acme/rover".to_string(),
            token: None,
            username: None,
            default_visibility: ForgeVisibility::WhiteBox,
            team_package_rules: Vec::new(),
            repo_packages: Vec::new(),
        })
        .await
        .expect("GitHub collaborators list");
        assert_eq!(gh_list.members.len(), 3);
        assert_eq!(gh_list.members[0].role, ForgeRole::Admin);
        assert_eq!(gh_list.members[1].role, ForgeRole::Editor);
        assert_eq!(gh_list.members[2].role, ForgeRole::Viewer);

        // 3. GitHub 403 error propagation
        let err = sync_forge_permissions(&ForgeSyncConfig {
            kind: ForgeKind::GitHub,
            api_base_url: Some(base.clone()),
            repo: "acme/rover".to_string(),
            token: Some("forbidden-tok".to_string()),
            username: Some("bob".to_string()),
            default_visibility: ForgeVisibility::WhiteBox,
            team_package_rules: Vec::new(),
            repo_packages: Vec::new(),
        })
        .await
        .expect_err("403 must return StoreError");
        assert!(err.to_string().contains("403"), "unexpected err: {err}");

        // 4. GitLab subgroup encoding & access levels
        let gl_res = sync_forge_permissions(&ForgeSyncConfig {
            kind: ForgeKind::GitLab,
            api_base_url: Some(base.clone()),
            repo: "acme/sub/rover".to_string(),
            token: Some("gl-tok".to_string()),
            username: Some("bob".to_string()),
            default_visibility: ForgeVisibility::WhiteBox,
            team_package_rules: Vec::new(),
            repo_packages: vec!["RoverSystem".to_string()],
        })
        .await
        .expect("GitLab sync");
        assert_eq!(gl_res.members.len(), 4);
        assert_eq!(gl_res.members[0].role, ForgeRole::Admin);
        assert_eq!(gl_res.members[1].role, ForgeRole::Editor);
        assert_eq!(gl_res.members[2].role, ForgeRole::Verifier);
        assert_eq!(gl_res.members[3].role, ForgeRole::Viewer);
        assert_eq!(
            gl_res.policy_for_user.as_ref().unwrap().role,
            ForgeRole::Editor
        );
        assert_eq!(
            gl_res.policy_for_user.unwrap().packages.get("RoverSystem"),
            Some(&ForgeVisibility::WhiteBox)
        );

        // 5. Gitea collaborators list
        let gt_res = sync_forge_permissions(&ForgeSyncConfig {
            kind: ForgeKind::Gitea,
            api_base_url: Some(format!("{base}/gitea")),
            repo: "acme/rover".to_string(),
            token: Some("gt-tok".to_string()),
            username: None,
            default_visibility: ForgeVisibility::WhiteBox,
            team_package_rules: Vec::new(),
            repo_packages: Vec::new(),
        })
        .await
        .expect("Gitea sync");
        assert_eq!(gt_res.members.len(), 2);
        assert_eq!(gt_res.members[0].role, ForgeRole::Admin);
        assert_eq!(gt_res.members[1].role, ForgeRole::Viewer);

        server.abort();
    }
}

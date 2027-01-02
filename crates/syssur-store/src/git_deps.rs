//! Cross-repository pinned Git-revision SysML v2 dependency resolver.
//!
//! Supports:
//! - Optional `syssur-deps.json` workspace manifests
//! - Inline `@GitDependency { name = "..."; repo = "..."; rev = "..."; subdir = "..."; }`
//!   annotations inside `.sysml` files
//! - Transitive resolution with cycle detection and depth limiting
//! - Direct reading from cached bare Git objects (`git ls-tree` + `git show`)
//! - Reproducible `syssur-deps.lock.json` generation and reading

use crate::StoreError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

pub const MANIFEST_FILENAME: &str = "syssur-deps.json";
pub const LOCKFILE_FILENAME: &str = "syssur-deps.lock.json";
pub const DEFAULT_MAX_DEPTH: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDependencySpec {
    pub name: String,
    pub repo: String,
    pub rev: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDepsManifest {
    #[serde(default)]
    pub dependencies: Vec<GitDependencySpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedDependency {
    pub name: String,
    pub repo: String,
    pub requested_rev: String,
    pub resolved_commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    pub file_count: usize,
    pub content_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepsLockfile {
    pub version: u32,
    pub dependencies: Vec<LockedDependency>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedDependency {
    pub name: String,
    pub repo: String,
    pub requested_rev: String,
    pub resolved_commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    pub files: BTreeMap<String, String>,
    pub content_digest: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyResolutionReport {
    pub dependencies: Vec<ResolvedDependency>,
    pub library_files: BTreeMap<String, String>,
}

pub fn parse_manifest_str(json: &str) -> Result<WorkspaceDepsManifest, StoreError> {
    serde_json::from_str::<WorkspaceDepsManifest>(json)
        .map_err(|e| StoreError::Git(format!("Invalid {MANIFEST_FILENAME} manifest: {e}")))
}

pub fn load_workspace_manifest(
    workspace_dir: &Path,
) -> Result<Option<WorkspaceDepsManifest>, StoreError> {
    let path = workspace_dir.join(MANIFEST_FILENAME);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)?;
    parse_manifest_str(&raw).map(Some)
}

fn normalize_subdir(subdir: Option<&str>) -> Option<String> {
    subdir.and_then(|s| {
        let norm = s.trim().replace('\\', "/").trim_matches('/').to_string();
        if norm.is_empty() || norm == "." {
            None
        } else {
            Some(norm)
        }
    })
}

fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "git-dep".to_string()
    } else {
        trimmed
    }
}

/// Rejects repository URLs and revisions that `git` would parse as command-line options.
///
/// Both come from untrusted models and API requests, and options such as
/// `--upload-pack=<cmd>` make `git fetch` execute an arbitrary command.
fn validate_git_operand(field: &str, value: &str) -> Result<(), StoreError> {
    if value.is_empty() || value.starts_with('-') || value.contains(char::is_control) {
        return Err(StoreError::Git(format!(
            "invalid Git dependency {field} {value:?}"
        )));
    }
    Ok(())
}

fn derive_dep_name(repo: &str) -> String {
    let trimmed = repo.trim().trim_end_matches('/');
    let tail = trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("git-dep")
        .trim_end_matches(".git");
    sanitize_name(tail)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn compute_content_digest(files: &BTreeMap<String, String>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (path, body) in files {
        feed(path.as_bytes());
        feed(&[0]);
        feed(body.as_bytes());
        feed(&[0xff]);
    }
    format!("{h:016x}")
}

fn unescape_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn extract_brace_body(src: &str, open_brace_idx: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(open_brace_idx) != Some(&b'{') {
        return None;
    }
    let mut i = open_brace_idx + 1;
    let mut depth = 1usize;
    let mut in_str = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((src[open_brace_idx + 1..i].to_string(), i + 1));
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn extract_string_attr(block: &str, attr_name: &str) -> Option<String> {
    let bytes = block.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        // Skip string literals while scanning for attribute key.
        if bytes[idx] == b'"' {
            idx += 1;
            let mut esc = false;
            while idx < bytes.len() {
                if esc {
                    esc = false;
                } else if bytes[idx] == b'\\' {
                    esc = true;
                } else if bytes[idx] == b'"' {
                    idx += 1;
                    break;
                }
                idx += 1;
            }
            continue;
        }
        if block[idx..].starts_with(attr_name) {
            let prev_ok =
                idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_');
            let after = idx + attr_name.len();
            let next_ok = after >= bytes.len()
                || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
            if prev_ok && next_ok {
                let rest = block[after..].trim_start();
                if let Some(after_eq) = rest.strip_prefix('=') {
                    let val_start = after_eq.trim_start();
                    if let Some(quoted) = val_start.strip_prefix('"') {
                        let qbytes = quoted.as_bytes();
                        let mut q = 0usize;
                        let mut esc = false;
                        while q < qbytes.len() {
                            if esc {
                                esc = false;
                            } else if qbytes[q] == b'\\' {
                                esc = true;
                            } else if qbytes[q] == b'"' {
                                return Some(unescape_quoted(&quoted[..q]));
                            }
                            q += 1;
                        }
                    }
                }
            }
        }
        idx += 1;
    }
    None
}

/// Scans `.sysml` / `.kerml` texts for inline `@GitDependency { ... }` annotations.
pub fn extract_inline_git_dependencies(files: &BTreeMap<String, String>) -> Vec<GitDependencySpec> {
    let mut seen: BTreeSet<(String, String, Option<String>)> = BTreeSet::new();
    let mut specs = Vec::new();
    const MARKER: &str = "@GitDependency";

    for content in files.values() {
        let mut cursor = 0usize;
        while let Some(rel_idx) = content[cursor..].find(MARKER) {
            let start = cursor + rel_idx + MARKER.len();
            let after_marker = &content[start..];
            let ws_len = after_marker.len() - after_marker.trim_start().len();
            let brace_pos = start + ws_len;
            if content.as_bytes().get(brace_pos) == Some(&b'{') {
                if let Some((body, next_pos)) = extract_brace_body(content, brace_pos) {
                    if let (Some(repo), Some(rev)) = (
                        extract_string_attr(&body, "repo"),
                        extract_string_attr(&body, "rev"),
                    ) {
                        let repo_t = repo.trim().to_string();
                        let rev_t = rev.trim().to_string();
                        if !repo_t.is_empty() && !rev_t.is_empty() {
                            let subdir =
                                normalize_subdir(extract_string_attr(&body, "subdir").as_deref());
                            let name = extract_string_attr(&body, "name")
                                .map(|n| sanitize_name(&n))
                                .unwrap_or_else(|| derive_dep_name(&repo_t));
                            let key = (repo_t.clone(), rev_t.clone(), subdir.clone());
                            if seen.insert(key) {
                                specs.push(GitDependencySpec {
                                    name,
                                    repo: repo_t,
                                    rev: rev_t,
                                    subdir,
                                    packages: Vec::new(),
                                    visibility: None,
                                });
                            }
                        }
                    }
                    cursor = next_pos;
                    continue;
                }
            }
            cursor = start;
        }
    }

    specs
}

/// Discovers dependencies from an optional workspace `syssur-deps.json` and inline `@GitDependency` blocks.
pub fn discover_dependencies(
    workspace_dir: Option<&Path>,
    files: &BTreeMap<String, String>,
) -> Result<Vec<GitDependencySpec>, StoreError> {
    let mut merged = Vec::new();
    let mut seen: BTreeSet<(String, String, Option<String>)> = BTreeSet::new();

    if let Some(dir) = workspace_dir {
        if let Some(manifest) = load_workspace_manifest(dir)? {
            for mut spec in manifest.dependencies {
                spec.subdir = normalize_subdir(spec.subdir.as_deref());
                if spec.name.trim().is_empty() {
                    spec.name = derive_dep_name(&spec.repo);
                } else {
                    spec.name = sanitize_name(&spec.name);
                }
                let key = (spec.repo.clone(), spec.rev.clone(), spec.subdir.clone());
                if seen.insert(key) {
                    merged.push(spec);
                }
            }
        }
    }

    for spec in extract_inline_git_dependencies(files) {
        let key = (spec.repo.clone(), spec.rev.clone(), spec.subdir.clone());
        if seen.insert(key) {
            merged.push(spec);
        }
    }

    Ok(merged)
}

async fn run_git_cmd(
    cwd: Option<&Path>,
    extra_configs: &[String],
    args: &[&str],
) -> Result<(bool, String, String), StoreError> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-c").arg("protocol.file.allow=always");
    cmd.arg("-c").arg("protocol.ext.allow=never");
    for cfg in extra_configs {
        cmd.arg("-c").arg(cfg);
    }
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.kill_on_drop(true);
    let out = cmd.output().await?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    ))
}

async fn run_git_checked(
    cwd: Option<&Path>,
    extra_configs: &[String],
    args: &[&str],
) -> Result<String, StoreError> {
    let (ok, stdout, stderr) = run_git_cmd(cwd, extra_configs, args).await?;
    if !ok {
        return Err(StoreError::Git(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(stdout)
}

fn pinned_ref_for_rev(rev: &str) -> String {
    format!("refs/syssur/pinned/{:016x}", fnv1a64(rev.as_bytes()))
}

async fn rev_parse_commit(repo_dir: &Path, spec_ref: &str) -> Result<Option<String>, StoreError> {
    let candidates = [
        format!("{spec_ref}^{{commit}}"),
        format!("origin/{spec_ref}^{{commit}}"),
        format!("refs/tags/{spec_ref}^{{commit}}"),
        format!("{}^{{commit}}", pinned_ref_for_rev(spec_ref)),
    ];
    for rev_expr in &candidates {
        let (ok, out, _) =
            run_git_cmd(Some(repo_dir), &[], &["rev-parse", "--verify", rev_expr]).await?;
        if ok {
            let sha = out.trim().to_string();
            if !sha.is_empty() {
                return Ok(Some(sha));
            }
        }
    }
    Ok(None)
}

async fn cache_pinned_ref(repo_dir: &Path, rev: &str, sha: &str) -> Result<(), StoreError> {
    let ref_name = pinned_ref_for_rev(rev);
    let _ = run_git_cmd(Some(repo_dir), &[], &["update-ref", &ref_name, sha]).await?;
    Ok(())
}

async fn ensure_bare_repo_at_rev(
    repo_url: &str,
    rev: &str,
    dep_name: &str,
    cache_root: &Path,
    offline: bool,
) -> Result<(std::path::PathBuf, String), StoreError> {
    validate_git_operand("repo", repo_url)?;
    validate_git_operand("rev", rev)?;
    tokio::fs::create_dir_all(cache_root).await?;
    let hash = fnv1a64(repo_url.as_bytes());
    let repo_dir = cache_root.join(format!("{}-{hash:016x}.git", sanitize_name(dep_name)));

    if !repo_dir.exists() {
        run_git_checked(None, &[], &["init", "--bare", &repo_dir.to_string_lossy()]).await?;
    }

    let (has_remote, current_url, _) =
        run_git_cmd(Some(&repo_dir), &[], &["remote", "get-url", "origin"]).await?;
    if !has_remote {
        run_git_checked(Some(&repo_dir), &[], &["remote", "add", "origin", repo_url]).await?;
    } else if current_url.trim() != repo_url {
        run_git_checked(
            Some(&repo_dir),
            &[],
            &["remote", "set-url", "origin", repo_url],
        )
        .await?;
    }

    if let Some(sha) = rev_parse_commit(&repo_dir, rev).await? {
        return Ok((repo_dir, sha));
    }

    if offline {
        return Err(StoreError::Git(format!(
            "Offline mode: revision '{rev}' for '{repo_url}' is not present in {}",
            repo_dir.display()
        )));
    }

    let mut fetch_configs = Vec::new();
    if repo_url.starts_with("https://") || repo_url.starts_with("http://") {
        if let Ok(token) = std::env::var("SYSSUR_GIT_TOKEN") {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                fetch_configs.push(format!("http.extraHeader=Authorization: Bearer {trimmed}"));
            }
        }
    }

    let (shallow_ok, _, _) = run_git_cmd(
        Some(&repo_dir),
        &fetch_configs,
        &["fetch", "--depth", "1", "origin", rev],
    )
    .await?;
    if shallow_ok {
        if let Some(sha) = rev_parse_commit(&repo_dir, "FETCH_HEAD").await? {
            cache_pinned_ref(&repo_dir, rev, &sha).await?;
            return Ok((repo_dir, sha));
        }
    }

    // Fallback: fetch branches and tags into the bare repo cache (handles unadvertised local SHAs/tags).
    let refspec = "+refs/heads/*:refs/remotes/origin/*";
    run_git_checked(
        Some(&repo_dir),
        &fetch_configs,
        &["fetch", "--tags", "origin", refspec],
    )
    .await?;

    if let Some(sha) = rev_parse_commit(&repo_dir, rev).await? {
        cache_pinned_ref(&repo_dir, rev, &sha).await?;
        return Ok((repo_dir, sha));
    }

    Err(StoreError::Git(format!(
        "Could not resolve pinned revision '{rev}' in repository '{repo_url}'"
    )))
}

async fn resolve_single_dependency(
    spec: &GitDependencySpec,
    cache_root: &Path,
    offline: bool,
) -> Result<(ResolvedDependency, Vec<GitDependencySpec>), StoreError> {
    let dep_name = if spec.name.trim().is_empty() {
        derive_dep_name(&spec.repo)
    } else {
        sanitize_name(&spec.name)
    };
    let clean_subdir = normalize_subdir(spec.subdir.as_deref());
    let (repo_dir, resolved_sha) =
        ensure_bare_repo_at_rev(&spec.repo, &spec.rev, &dep_name, cache_root, offline).await?;

    let tree_out = run_git_checked(
        Some(&repo_dir),
        &[],
        &["ls-tree", "-r", "--name-only", "-z", &resolved_sha],
    )
    .await?;

    let subdir_prefix = clean_subdir.as_deref().map(|s| format!("{s}/"));
    let manifest_rel = match &subdir_prefix {
        Some(p) => format!("{p}{MANIFEST_FILENAME}"),
        None => MANIFEST_FILENAME.to_string(),
    };

    let mut files = BTreeMap::new();
    let mut raw_dep_files = BTreeMap::new();
    let mut transitive_manifest_paths = Vec::new();

    for entry in tree_out.split('\0').filter(|s| !s.is_empty()) {
        if entry == manifest_rel || (subdir_prefix.is_some() && entry == MANIFEST_FILENAME) {
            transitive_manifest_paths.push(entry.to_string());
        }

        let rel_path = if let Some(ref prefix) = subdir_prefix {
            match entry.strip_prefix(prefix) {
                Some(stripped) if !stripped.is_empty() => stripped.to_string(),
                _ => continue,
            }
        } else {
            entry.to_string()
        };

        let lower = rel_path.to_ascii_lowercase();
        if !(lower.ends_with(".sysml") || lower.ends_with(".kerml")) {
            continue;
        }

        let obj_spec = format!("{resolved_sha}:{entry}");
        let content = run_git_checked(Some(&repo_dir), &[], &["show", &obj_spec]).await?;
        let virtual_path = format!("deps/{dep_name}/{rel_path}");
        raw_dep_files.insert(virtual_path.clone(), content.clone());
        files.insert(virtual_path, content);
    }

    let content_digest = compute_content_digest(&files);

    let mut child_specs = extract_inline_git_dependencies(&raw_dep_files);
    for manifest_git_path in transitive_manifest_paths {
        let obj_spec = format!("{resolved_sha}:{manifest_git_path}");
        if let Ok(raw_manifest) = run_git_checked(Some(&repo_dir), &[], &["show", &obj_spec]).await
        {
            if let Ok(manifest) = parse_manifest_str(&raw_manifest) {
                child_specs.extend(manifest.dependencies);
            }
        }
    }

    let resolved = ResolvedDependency {
        name: dep_name,
        repo: spec.repo.clone(),
        requested_rev: spec.rev.clone(),
        resolved_commit: resolved_sha,
        subdir: clean_subdir,
        files,
        content_digest,
    };
    Ok((resolved, child_specs))
}

/// Resolves direct and transitive pinned Git-revision SysML v2 dependencies with cycle detection.
pub async fn resolve_dependencies(
    specs: &[GitDependencySpec],
    cache_root: &Path,
    offline: bool,
    max_depth: usize,
) -> Result<DependencyResolutionReport, StoreError> {
    let effective_max_depth = if max_depth == 0 {
        DEFAULT_MAX_DEPTH
    } else {
        max_depth
    };
    let mut visited: BTreeSet<(String, String, Option<String>)> = BTreeSet::new();
    let mut queue: VecDeque<(GitDependencySpec, usize)> = VecDeque::new();
    for s in specs {
        queue.push_back((s.clone(), 0));
    }

    let mut report = DependencyResolutionReport::default();
    while let Some((mut spec, depth)) = queue.pop_front() {
        spec.subdir = normalize_subdir(spec.subdir.as_deref());
        let key = (spec.repo.clone(), spec.rev.clone(), spec.subdir.clone());
        if !visited.insert(key) {
            continue;
        }
        let (resolved, children) = resolve_single_dependency(&spec, cache_root, offline).await?;
        for (path, content) in &resolved.files {
            report.library_files.insert(path.clone(), content.clone());
        }
        report.dependencies.push(resolved);

        if depth + 1 < effective_max_depth {
            for child in children {
                let child_sub = normalize_subdir(child.subdir.as_deref());
                let child_key = (child.repo.clone(), child.rev.clone(), child_sub);
                if !visited.contains(&child_key) {
                    queue.push_back((child, depth + 1));
                }
            }
        }
    }

    Ok(report)
}

pub fn build_lockfile(report: &DependencyResolutionReport) -> DepsLockfile {
    let dependencies = report
        .dependencies
        .iter()
        .map(|d| LockedDependency {
            name: d.name.clone(),
            repo: d.repo.clone(),
            requested_rev: d.requested_rev.clone(),
            resolved_commit: d.resolved_commit.clone(),
            subdir: d.subdir.clone(),
            file_count: d.files.len(),
            content_digest: d.content_digest.clone(),
        })
        .collect();
    DepsLockfile {
        version: 1,
        dependencies,
    }
}

pub fn write_lockfile(path: &Path, lock: &DepsLockfile) -> Result<(), StoreError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(lock)
        .map_err(|e| StoreError::Git(format!("Lockfile JSON encode error: {e}")))?;
    std::fs::write(path, format!("{json}\n"))?;
    Ok(())
}

pub fn read_lockfile(path: &Path) -> Result<DepsLockfile, StoreError> {
    let raw = std::fs::read_to_string(path)?;
    serde_json::from_str::<DepsLockfile>(&raw)
        .map_err(|e| StoreError::Git(format!("Lockfile JSON decode error: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn git_in(dir: &Path, args: &[&str]) -> String {
        run_git_checked(Some(dir), &[], args).await.unwrap()
    }

    async fn init_temp_git_repo(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        git_in(dir, &["init"]).await;
        git_in(dir, &["config", "user.name", "Syssur Test"]).await;
        git_in(dir, &["config", "user.email", "test@syssur.local"]).await;
    }

    #[tokio::test]
    async fn option_like_repo_and_rev_never_reach_git() {
        let root = std::env::temp_dir().join(format!("syssur_git_opts_{}", std::process::id()));
        let source = root.join("source");
        init_temp_git_repo(&source).await;
        git_in(&source, &["commit", "--allow-empty", "-m", "init"]).await;
        let marker = root.join("executed");
        let injected = format!("--upload-pack=touch {}; git-upload-pack", marker.display());

        for (repo, rev) in [
            (source.display().to_string(), injected.clone()),
            (injected, "main".to_string()),
        ] {
            let spec = GitDependencySpec {
                name: "evil".into(),
                repo,
                rev,
                subdir: None,
                packages: Vec::new(),
                visibility: None,
            };
            let result = resolve_dependencies(&[spec], &root.join("cache"), false, 1).await;
            assert!(matches!(result, Err(StoreError::Git(_))), "{result:?}");
        }
        assert!(!marker.exists(), "git executed an injected command");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn resolves_pinned_git_revisions_transitively_with_subdir_cycle_guard_and_lockfile() {
        let root =
            std::env::temp_dir().join(format!("syssur_git_deps_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let base_repo = root.join("base-lib");
        let mid_repo = root.join("mid-lib");
        let cache_dir = root.join("cache");

        // Create base-lib with tag v1.0.0 containing MotorV1, then advance to v2.0.0 with MotorV2.
        init_temp_git_repo(&base_repo).await;
        std::fs::create_dir_all(base_repo.join("models")).unwrap();
        std::fs::write(
            base_repo.join("models/motor.sysml"),
            "package BaseMotor {\n    part def MotorV1;\n}\n",
        )
        .unwrap();
        // Also seed a circular reference back to mid_repo in a later test; here check subdir isolation.
        git_in(&base_repo, &["add", "-A"]).await;
        git_in(&base_repo, &["commit", "-m", "v1 motor"]).await;
        git_in(&base_repo, &["tag", "v1.0.0"]).await;
        let v1_sha = git_in(&base_repo, &["rev-parse", "HEAD"])
            .await
            .trim()
            .to_string();

        std::fs::write(
            base_repo.join("models/motor.sysml"),
            "package BaseMotor {\n    part def MotorV2;\n}\n",
        )
        .unwrap();
        git_in(&base_repo, &["add", "-A"]).await;
        git_in(&base_repo, &["commit", "-m", "v2 motor"]).await;
        git_in(&base_repo, &["tag", "v2.0.0"]).await;

        // Create mid-lib pinned to base-lib v1.0.0 via syssur-deps.json AND pointing back to mid-lib (cycle guard).
        init_temp_git_repo(&mid_repo).await;
        let mid_url = format!("file://{}", mid_repo.display());
        let base_url = format!("file://{}", base_repo.display());
        let mid_manifest = serde_json::json!({
            "dependencies": [
                {
                    "name": "base-motor",
                    "repo": base_url,
                    "rev": "v1.0.0",
                    "subdir": "models"
                },
                {
                    "name": "mid-self-cycle",
                    "repo": mid_url,
                    "rev": "HEAD"
                }
            ]
        });
        std::fs::write(
            mid_repo.join(MANIFEST_FILENAME),
            serde_json::to_string_pretty(&mid_manifest).unwrap(),
        )
        .unwrap();
        std::fs::write(
            mid_repo.join("drivetrain.sysml"),
            format!(
                "@GitDependency {{\n    name = \"base-motor\";\n    repo = \"{base_url}\";\n    rev = \"v1.0.0\";\n    subdir = \"models\";\n}}\npackage MidDrivetrain {{\n    private import BaseMotor::*;\n    part def Gearbox {{ part m : MotorV1; }}\n}}\n",
            ),
        )
        .unwrap();
        git_in(&mid_repo, &["add", "-A"]).await;
        git_in(&mid_repo, &["commit", "-m", "mid drivetrain"]).await;
        let mid_sha = git_in(&mid_repo, &["rev-parse", "HEAD"])
            .await
            .trim()
            .to_string();

        let inline_specs = extract_inline_git_dependencies(&BTreeMap::from([(
            "app.sysml".to_string(),
            format!(
                "package Top {{\n    @GitDependency {{\n        name = \"mid\";\n        repo = \"{mid_url}\";\n        rev = \"{mid_sha}\";\n    }}\n}}\n"
            ),
        )]));
        assert_eq!(inline_specs.len(), 1);
        assert_eq!(inline_specs[0].name, "mid");

        let report = resolve_dependencies(&inline_specs, &cache_dir, false, DEFAULT_MAX_DEPTH)
            .await
            .expect("resolve transitive pinned deps");
        assert!(report
            .dependencies
            .iter()
            .any(|d| d.resolved_commit == mid_sha));
        assert!(report.dependencies.len() <= 3);
        let base_res = report
            .dependencies
            .iter()
            .find(|d| d.name == "base-motor")
            .expect("resolved base-motor");
        assert_eq!(base_res.resolved_commit, v1_sha);
        assert_eq!(base_res.subdir.as_deref(), Some("models"));
        let motor_txt = base_res
            .files
            .get("deps/base-motor/motor.sysml")
            .expect("motor.sysml under deps/base-motor/");
        assert!(
            motor_txt.contains("MotorV1"),
            "expected pinned v1.0.0:\n{motor_txt}"
        );
        assert!(
            !motor_txt.contains("MotorV2"),
            "must NOT load v2.0.0:\n{motor_txt}"
        );

        // Lockfile write/read round-trip + offline resolution from cache
        let lock = build_lockfile(&report);
        let lock_path = root.join(LOCKFILE_FILENAME);
        write_lockfile(&lock_path, &lock).unwrap();
        let reloaded_lock = read_lockfile(&lock_path).unwrap();
        assert_eq!(reloaded_lock, lock);

        let offline_report =
            resolve_dependencies(&inline_specs, &cache_dir, true, DEFAULT_MAX_DEPTH)
                .await
                .expect("offline resolve from cache");
        assert_eq!(offline_report.library_files, report.library_files);

        let _ = std::fs::remove_dir_all(&root);
    }
}

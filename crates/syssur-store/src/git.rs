use crate::{validate_project_file_path, ProjectStore, StoreError};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

async fn prepare_safe_destination(
    target_dir: &Path,
    file_path: &str,
) -> Result<PathBuf, StoreError> {
    validate_project_file_path(file_path)?;
    let mut destination = target_dir.to_path_buf();
    let components: Vec<_> = Path::new(file_path).components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            continue;
        };
        destination.push(name);
        match tokio::fs::symlink_metadata(&destination).await {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(StoreError::InvalidMutation(format!(
                        "project file path traverses a symlink: {file_path}"
                    )));
                }
                if index + 1 != components.len() && !metadata.is_dir() {
                    return Err(StoreError::InvalidMutation(format!(
                        "project file path parent is not a directory: {file_path}"
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if index + 1 != components.len() {
                    tokio::fs::create_dir(&destination).await?;
                }
            }
            Err(error) => return Err(StoreError::Io(error)),
        }
    }
    Ok(destination)
}

/// Generic Git-ready `.sysml` materializer working over any [`ProjectStore`].
pub async fn materialize_store_to_dir<S: ProjectStore + ?Sized>(
    store: &S,
    project_id: &str,
    target_dir: &Path,
) -> Result<BTreeMap<String, String>, StoreError> {
    let files = store.list_files(project_id).await?;
    tokio::fs::create_dir_all(target_dir).await?;
    let mut written = BTreeMap::new();
    for f in files {
        let dest = prepare_safe_destination(target_dir, &f.file_path).await?;
        tokio::fs::write(&dest, f.content.as_bytes()).await?;
        written.insert(f.file_path, f.content);
    }
    Ok(written)
}

/// Generic pure-`.sysml` Git snapshot committer working over any [`ProjectStore`].
pub async fn commit_store_git_snapshot_as<S: ProjectStore + ?Sized>(
    store: &S,
    project_id: &str,
    repo_dir: &Path,
    message: &str,
    author_name: Option<&str>,
    author_email: Option<&str>,
) -> Result<(String, Vec<String>), StoreError> {
    tokio::fs::create_dir_all(repo_dir).await?;
    if !repo_dir.join(".git").exists() {
        run_git(repo_dir, &["init"]).await?;
        run_git(repo_dir, &["config", "user.name", "Syssur Snapshot Bot"]).await?;
        run_git(repo_dir, &["config", "user.email", "syssur@local"]).await?;
    }

    if repo_dir.join(".git").exists() {
        let tracked = run_git(repo_dir, &["ls-files", "-z"]).await?;
        let live: std::collections::BTreeSet<String> = store
            .list_files(project_id)
            .await?
            .into_iter()
            .map(|snapshot| snapshot.file_path)
            .collect();
        for path in tracked.split('\0').filter(|path| !path.is_empty()) {
            validate_project_file_path(path)?;
            if !live.contains(path) {
                let stale = repo_dir.join(path);
                match tokio::fs::remove_file(&stale).await {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(StoreError::Io(error)),
                }
            }
        }
    }

    let written = materialize_store_to_dir(store, project_id, repo_dir).await?;
    let file_list: Vec<String> = written.keys().cloned().collect();
    run_git(repo_dir, &["add", "-A"]).await?;

    let status = run_git(repo_dir, &["status", "--porcelain"]).await?;
    if status.trim().is_empty() {
        let head = run_git(repo_dir, &["rev-parse", "--short", "HEAD"])
            .await
            .unwrap_or_else(|_| "clean".to_string());
        return Ok((head.trim().to_string(), file_list));
    }

    if author_name.is_some() || author_email.is_some() {
        let clean_name = sanitize_git_field(author_name.unwrap_or(""), "Syssur User");
        let clean_email = sanitize_git_field(author_email.unwrap_or(""), "syssur@local");
        let author = format!("{clean_name} <{clean_email}>");
        run_git(repo_dir, &["commit", "--author", &author, "-m", message]).await?;
    } else {
        run_git(repo_dir, &["commit", "-m", message]).await?;
    }
    let sha = run_git(repo_dir, &["rev-parse", "--short", "HEAD"]).await?;
    Ok((sha.trim().to_string(), file_list))
}

fn sanitize_git_field(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '<' | '>'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) async fn run_git(repo_dir: &Path, args: &[&str]) -> Result<String, StoreError> {
    let mut command = tokio::process::Command::new("git");
    command.args(args).current_dir(repo_dir).kill_on_drop(true);
    let out = command.output().await?;
    if !out.status.success() {
        return Err(StoreError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

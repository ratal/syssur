use crate::CollisionStrategy;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Collision detected when importing migrated files into an existing workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionItem {
    pub original_file: String,
    pub resolved_file: Option<String>,
    pub conflicting_package: Option<String>,
    pub resolved_package: Option<String>,
    pub action: String,
}

/// Concrete file set & collision summary produced by [`plan_workspace_merge`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceMergePlan {
    /// Files to create or update in the target workspace (`filename -> content`).
    pub files_to_write: BTreeMap<String, String>,
    /// Files skipped because `CollisionStrategy::Skip` was chosen.
    pub skipped_files: Vec<String>,
    /// Detailed record of every filename or top-level package collision.
    pub collisions: Vec<CollisionItem>,
}

fn extract_top_level_packages(src: &str) -> Vec<String> {
    let mut pkgs = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = if let Some(after_quote) = rest.strip_prefix('\'') {
                after_quote
                    .split('\'')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            } else {
                rest.split(|c: char| c.is_whitespace() || c == '{' || c == ';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            if !name.is_empty() {
                pkgs.push(name);
            }
        }
    }
    pkgs
}

fn unique_filename(base: &str, used: &BTreeSet<String>) -> String {
    if !used.contains(base) {
        return base.to_string();
    }
    let stem = base.strip_suffix(".sysml").unwrap_or(base);
    let mut n = 2usize;
    loop {
        let candidate = format!("{stem}_{n}.sysml");
        if !used.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn unique_package_name(base: &str, used: &BTreeSet<String>) -> String {
    if !used.contains(base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}_{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn rename_package_declaration(src: &str, old_pkg: &str, new_pkg: &str) -> String {
    let quoted_old = format!("package '{old_pkg}'");
    let plain_old = format!("package {old_pkg}");
    let new_token = if new_pkg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        format!("package {new_pkg}")
    } else {
        format!("package '{new_pkg}'")
    };

    let mut out = String::with_capacity(src.len() + 16);
    let mut replaced = false;
    for line in src.lines() {
        if !replaced {
            let trimmed = line.trim_start();
            let indent = &line[..line.len() - trimmed.len()];
            if let Some(rest) = trimmed.strip_prefix(&quoted_old) {
                out.push_str(indent);
                out.push_str(&new_token);
                out.push_str(rest);
                out.push('\n');
                replaced = true;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix(&plain_old) {
                if rest.starts_with(char::is_whitespace)
                    || rest.starts_with('{')
                    || rest.starts_with(';')
                {
                    out.push_str(indent);
                    out.push_str(&new_token);
                    out.push_str(rest);
                    out.push('\n');
                    replaced = true;
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn extract_package_inner_body(src: &str) -> Option<&str> {
    let open = src.find('{')?;
    let close = src.rfind('}')?;
    if close <= open {
        return None;
    }
    Some(src[open + 1..close].trim())
}

fn append_into_existing_package(existing: &str, generated: &str) -> String {
    let Some(inner) = extract_package_inner_body(generated) else {
        return format!("{existing}\n{generated}");
    };
    if inner.is_empty() {
        return existing.to_string();
    }
    if let Some(close) = existing.rfind('}') {
        let before = existing[..close].trim_end();
        let after = &existing[close..];
        return format!("{before}\n\n    // Merged from SysML v1 migration\n{inner}\n{after}");
    }
    format!("{existing}\n\n{generated}")
}

/// Computes how migrated `.sysml` files should be integrated into an existing workspace.
pub fn plan_workspace_merge(
    existing_files: &BTreeMap<String, String>,
    generated_files: &BTreeMap<String, String>,
    strategy: CollisionStrategy,
) -> WorkspaceMergePlan {
    let mut used_files: BTreeSet<String> = existing_files.keys().cloned().collect();
    let mut used_pkgs: BTreeSet<String> = BTreeSet::new();
    for content in existing_files.values() {
        for p in extract_top_level_packages(content) {
            used_pkgs.insert(p);
        }
    }

    let mut files_to_write = BTreeMap::new();
    let mut skipped_files = Vec::new();
    let mut collisions = Vec::new();

    for (orig_file, content) in generated_files {
        let gen_pkgs = extract_top_level_packages(content);
        let first_pkg = gen_pkgs.first().cloned();
        let file_collides = existing_files.contains_key(orig_file);
        let pkg_collides = first_pkg.as_ref().is_some_and(|p| used_pkgs.contains(p));

        if !file_collides && !pkg_collides {
            used_files.insert(orig_file.clone());
            for p in gen_pkgs {
                used_pkgs.insert(p);
            }
            files_to_write.insert(orig_file.clone(), content.clone());
            continue;
        }

        match strategy {
            CollisionStrategy::Skip => {
                skipped_files.push(orig_file.clone());
                collisions.push(CollisionItem {
                    original_file: orig_file.clone(),
                    resolved_file: None,
                    conflicting_package: if pkg_collides { first_pkg } else { None },
                    resolved_package: None,
                    action: "skip".to_string(),
                });
            }
            CollisionStrategy::Rename => {
                let resolved_file = unique_filename(orig_file, &used_files);
                used_files.insert(resolved_file.clone());

                let mut updated = content.clone();
                let resolved_pkg = if pkg_collides {
                    if let Some(old_pkg) = &first_pkg {
                        let new_pkg = unique_package_name(old_pkg, &used_pkgs);
                        used_pkgs.insert(new_pkg.clone());
                        updated = rename_package_declaration(&updated, old_pkg, &new_pkg);
                        Some(new_pkg)
                    } else {
                        None
                    }
                } else {
                    for p in &gen_pkgs {
                        used_pkgs.insert(p.clone());
                    }
                    None
                };

                collisions.push(CollisionItem {
                    original_file: orig_file.clone(),
                    resolved_file: Some(resolved_file.clone()),
                    conflicting_package: if pkg_collides { first_pkg } else { None },
                    resolved_package: resolved_pkg,
                    action: "rename".to_string(),
                });
                files_to_write.insert(resolved_file, updated);
            }
            CollisionStrategy::Merge => {
                if let Some(existing_content) = existing_files.get(orig_file) {
                    let merged = append_into_existing_package(existing_content, content);
                    collisions.push(CollisionItem {
                        original_file: orig_file.clone(),
                        resolved_file: Some(orig_file.clone()),
                        conflicting_package: if pkg_collides { first_pkg } else { None },
                        resolved_package: None,
                        action: "merge-into-file".to_string(),
                    });
                    files_to_write.insert(orig_file.clone(), merged);
                } else if let Some(old_pkg) = &first_pkg {
                    // Package name collided in another file: merge into that existing file if found.
                    let target = existing_files
                        .iter()
                        .find(|(_, body)| extract_top_level_packages(body).contains(old_pkg));
                    if let Some((target_file, target_body)) = target {
                        let merged = append_into_existing_package(target_body, content);
                        collisions.push(CollisionItem {
                            original_file: orig_file.clone(),
                            resolved_file: Some(target_file.clone()),
                            conflicting_package: Some(old_pkg.clone()),
                            resolved_package: Some(old_pkg.clone()),
                            action: "merge-into-package".to_string(),
                        });
                        files_to_write.insert(target_file.clone(), merged);
                    } else {
                        files_to_write.insert(orig_file.clone(), content.clone());
                    }
                }
            }
        }
    }

    WorkspaceMergePlan {
        files_to_write,
        skipped_files,
        collisions,
    }
}

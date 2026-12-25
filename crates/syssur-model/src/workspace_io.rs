use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// Resource ceilings applied while discovering and reading native workspace model files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceReadLimits {
    /// Maximum number of `.sysml` and `.kerml` files.
    pub max_model_files: usize,
    /// Maximum UTF-8 byte length of one model file.
    pub max_file_bytes: u64,
    /// Maximum aggregate UTF-8 byte length of all model files.
    pub max_total_bytes: u64,
    /// Maximum number of directory entries visited during discovery.
    pub max_directory_entries: usize,
    /// Maximum directory nesting level below the workspace root.
    pub max_directory_depth: usize,
}

impl Default for WorkspaceReadLimits {
    fn default() -> Self {
        Self {
            max_model_files: 10_000,
            max_file_bytes: 8 * 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
            max_directory_entries: 100_000,
            max_directory_depth: 64,
        }
    }
}

/// Recursively reads a workspace model without following symbolic links.
///
/// Discovery and file content are bounded by `limits`; limit violations and invalid UTF-8 are
/// returned as `InvalidData` I/O errors so callers can present them to users.
pub fn read_workspace_model_files(
    root: &Path,
    limits: &WorkspaceReadLimits,
) -> io::Result<BTreeMap<String, String>> {
    validate_limits(limits)?;

    let metadata = fs::metadata(root)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Workspace path is not a directory: {}", root.display()),
        ));
    }

    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut files = BTreeMap::new();
    let mut total_bytes = 0u64;
    let mut visited_entries = 0usize;

    while let Some((directory, depth)) = pending.pop() {
        if depth > limits.max_directory_depth {
            return Err(limit_error(format!(
                "Workspace directory depth exceeds {} at {}",
                limits.max_directory_depth,
                directory.display()
            )));
        }

        let entries = fs::read_dir(&directory)?;
        for entry in entries {
            let entry = entry?;
            visited_entries = visited_entries.saturating_add(1);
            if visited_entries > limits.max_directory_entries {
                return Err(limit_error(format!(
                    "Workspace contains more than {} directory entries",
                    limits.max_directory_entries
                )));
            }

            let path = entry.path();
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with('.') || file_name == "target" || file_name == "node_modules" {
                continue;
            }

            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                if is_model_path(&path) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("Symbolic model files are not supported: {}", path.display()),
                    ));
                }
                continue;
            }
            if file_type.is_dir() {
                pending.push((path, depth + 1));
                continue;
            }
            if !file_type.is_file() || !is_model_path(&path) {
                continue;
            }
            if files.len() >= limits.max_model_files {
                return Err(limit_error(format!(
                    "Workspace contains more than {} .sysml/.kerml files",
                    limits.max_model_files
                )));
            }

            let content = read_model_source(&path, limits.max_file_bytes)?;
            total_bytes = total_bytes.saturating_add(content.len() as u64);
            if total_bytes > limits.max_total_bytes {
                return Err(limit_error(format!(
                    "Workspace model sources exceed the {} byte total limit",
                    limits.max_total_bytes
                )));
            }

            let relative = path.strip_prefix(root).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Cannot make {} relative to {}: {error}",
                        path.display(),
                        root.display()
                    ),
                )
            })?;
            files.insert(normalize_relative_path(relative), content);
        }
    }

    Ok(files)
}

/// Reads one UTF-8 model source while enforcing a hard byte ceiling.
pub fn read_model_source(path: &Path, max_file_bytes: u64) -> io::Result<String> {
    if max_file_bytes == 0 || max_file_bytes == u64::MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Model file byte limit must be between 1 and u64::MAX - 1",
        ));
    }

    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(max_file_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_file_bytes {
        return Err(limit_error(format!(
            "Model file {} exceeds the {} byte limit",
            path.display(),
            max_file_bytes
        )));
    }

    String::from_utf8(bytes).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Model file {} is not valid UTF-8: {error}", path.display()),
        )
    })
}

fn validate_limits(limits: &WorkspaceReadLimits) -> io::Result<()> {
    if limits.max_model_files == 0
        || limits.max_file_bytes == 0
        || limits.max_file_bytes == u64::MAX
        || limits.max_total_bytes == 0
        || limits.max_directory_entries == 0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Workspace read limits must be greater than zero",
        ));
    }
    Ok(())
}

fn is_model_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("sysml") || extension.eq_ignore_ascii_case("kerml")
        })
}

fn normalize_relative_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn limit_error(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "syssur-workspace-io-{label}-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_supported_files_but_enforces_file_and_count_limits() {
        let dir = TestDir::new("limits");
        fs::write(dir.0.join("vehicle.sysml"), "part def Vehicle;").unwrap();
        fs::write(dir.0.join("notes.txt"), "ignored").unwrap();

        let files = read_workspace_model_files(&dir.0, &WorkspaceReadLimits::default()).unwrap();
        assert_eq!(
            files.get("vehicle.sysml").map(String::as_str),
            Some("part def Vehicle;")
        );
        assert!(!files.contains_key("notes.txt"));

        let too_small = WorkspaceReadLimits {
            max_file_bytes: 4,
            ..WorkspaceReadLimits::default()
        };
        let error = read_workspace_model_files(&dir.0, &too_small).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("vehicle.sysml"));

        fs::write(dir.0.join("kernel.kerml"), "package Kernel;").unwrap();
        let one_file = WorkspaceReadLimits {
            max_model_files: 1,
            ..WorkspaceReadLimits::default()
        };
        let error = read_workspace_model_files(&dir.0, &one_file).unwrap_err();
        assert!(error.to_string().contains("more than 1"));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_directory_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = TestDir::new("symlink");
        fs::write(dir.0.join("root.sysml"), "package Root;").unwrap();
        symlink(&dir.0, dir.0.join("loop")).unwrap();

        let files = read_workspace_model_files(&dir.0, &WorkspaceReadLimits::default()).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files.contains_key("root.sysml"));
    }

    #[cfg(unix)]
    #[test]
    fn reports_model_file_symlinks_instead_of_silently_omitting_them() {
        use std::os::unix::fs::symlink;

        let dir = TestDir::new("file-symlink");
        fs::write(dir.0.join("root.sysml"), "package Root;").unwrap();
        symlink("root.sysml", dir.0.join("linked.sysml")).unwrap();

        let error =
            read_workspace_model_files(&dir.0, &WorkspaceReadLimits::default()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("linked.sysml"));
    }
}

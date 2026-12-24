#[cfg(not(target_arch = "wasm32"))]
use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_model_files_with_target_native() -> (Vec<(String, String)>, Option<SaveTarget>) {
    let mut out = Vec::new();
    let mut plain_paths: Vec<(String, std::path::PathBuf)> = Vec::new();
    let mut has_archive = false;
    if let Some(paths) = rfd::FileDialog::new()
        .add_filter(
            "SysML v2 / Interchange",
            &["sysml", "kerml", "json", "xmi", "sysmlx", "kermlx", "kpar"],
        )
        .pick_files()
    {
        for path in paths {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("imported.sysml")
                .to_string();
            if ext == "kpar" {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(archive) = import_kpar(&bytes) {
                        out.extend(archive.files);
                        has_archive = true;
                    }
                }
            } else if ext == "json" {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(lifted) = import_interchange_json(&text) {
                        out.extend(lifted);
                        has_archive = true;
                    }
                }
            } else if matches!(ext.as_str(), "xmi" | "sysmlx" | "kermlx") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(lifted) = import_interchange_xmi(&text) {
                        out.extend(lifted);
                        has_archive = true;
                    }
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                plain_paths.push((name.clone(), path));
                out.push((name, text));
            }
        }
    }
    let save_target = if has_archive || plain_paths.is_empty() {
        None
    } else if plain_paths.len() == 1 {
        let (workspace_file, path) = plain_paths.into_iter().next().unwrap();
        Some(SaveTarget::SingleFile {
            workspace_file,
            path,
        })
    } else {
        Some(SaveTarget::FileMap(plain_paths.into_iter().collect()))
    };
    (out, save_target)
}

#[cfg(not(target_arch = "wasm32"))]
fn sanitize_relative_path(name: &str) -> std::path::PathBuf {
    let mut rel = std::path::PathBuf::new();
    for comp in std::path::Path::new(name).components() {
        if let std::path::Component::Normal(seg) = comp {
            rel.push(seg);
        }
    }
    if rel.as_os_str().is_empty() {
        rel.push("model.sysml");
    }
    rel
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_folder_model_files(dir: &std::path::Path) -> Result<Vec<(String, String)>, String> {
    fn visit(
        root: &std::path::Path,
        cur: &std::path::Path,
        out: &mut Vec<(String, String)>,
    ) -> Result<(), String> {
        let entries = std::fs::read_dir(cur)
            .map_err(|e| format!("Failed to read directory {}: {e}", cur.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let file_name = entry.file_name();
            let fname_str = file_name.to_string_lossy();
            if fname_str.starts_with('.') || fname_str == "target" {
                continue;
            }
            if path.is_dir() {
                visit(root, &path, out)?;
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext == "sysml" || ext == "kerml" {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let content = std::fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
                    out.push((rel, content));
                }
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    visit(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) type LoadedWorkspace = (Vec<(String, String)>, SaveTarget, String);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_workspace_from_path_native(
    path: &std::path::Path,
) -> Result<LoadedWorkspace, String> {
    if !path.exists() {
        return Err(format!("Path no longer exists: {}", path.display()));
    }
    if path.is_dir() {
        let files = read_folder_model_files(path)?;
        if files.is_empty() {
            return Err(format!(
                "No .sysml or .kerml files found in {}",
                path.display()
            ));
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("workspace")
            .to_string();
        Ok((files, SaveTarget::Folder(path.to_path_buf()), name))
    } else {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.sysml")
            .to_string();
        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("model")
            .to_string();
        if ext == "kpar" {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            let archive = import_kpar(&bytes)?;
            let mut map = BTreeMap::new();
            let dir = path.parent().unwrap_or(path);
            for (k, _) in &archive.files {
                map.insert(k.clone(), dir.join(k));
            }
            Ok((archive.files, SaveTarget::FileMap(map), label))
        } else {
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            let target = SaveTarget::SingleFile {
                workspace_file: file_name.clone(),
                path: path.to_path_buf(),
            };
            Ok((vec![(file_name, content)], target, label))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_folder_model_files_native() -> Option<(std::path::PathBuf, Vec<(String, String)>)> {
    let dir = rfd::FileDialog::new().pick_folder()?;
    match read_folder_model_files(&dir) {
        Ok(files) => Some((dir, files)),
        Err(_) => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_workspace_to_target(
    target: &mut SaveTarget,
    files: &BTreeMap<String, String>,
) -> Result<usize, String> {
    if files.is_empty() {
        return Ok(0);
    }
    match target {
        SaveTarget::SingleFile {
            workspace_file,
            path,
        } => {
            let primary_content = files
                .get(workspace_file.as_str())
                .or_else(|| (files.len() == 1).then(|| files.values().next()).flatten());
            let mut count = 0usize;
            if let Some(content) = primary_content {
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&*path, content)
                    .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                count += 1;
            }
            if files.len() > 1 {
                let mut promoted = BTreeMap::new();
                promoted.insert(workspace_file.clone(), path.clone());
                let base_dir = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                for (name, content) in files {
                    if name == workspace_file {
                        continue;
                    }
                    let dest = base_dir.join(sanitize_relative_path(name));
                    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed to create directory {}: {e}", parent.display())
                        })?;
                    }
                    std::fs::write(&dest, content)
                        .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                    promoted.insert(name.clone(), dest);
                    count += 1;
                }
                *target = SaveTarget::FileMap(promoted);
            }
            Ok(count)
        }
        SaveTarget::Folder(dir) => {
            std::fs::create_dir_all(&*dir)
                .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
            let mut count = 0usize;
            for (name, content) in files {
                let dest = dir.join(sanitize_relative_path(name));
                if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&dest, content)
                    .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                count += 1;
            }
            Ok(count)
        }
        SaveTarget::FileMap(map) => {
            let fallback_dir = map
                .values()
                .next()
                .and_then(|p| p.parent())
                .filter(|p| !p.as_os_str().is_empty())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let mut count = 0usize;
            for (name, content) in files {
                let dest = map
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| fallback_dir.join(sanitize_relative_path(name)));
                if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&dest, content)
                    .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                map.entry(name.clone()).or_insert(dest);
                count += 1;
            }
            Ok(count)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_workspace_as_native(
    project_name: &str,
    active_file: &str,
    files: &BTreeMap<String, String>,
) -> Option<Result<(SaveTarget, String, usize), String>> {
    if files.len() <= 1 {
        let workspace_file = files
            .get_key_value(active_file)
            .map(|(k, _)| k.clone())
            .or_else(|| files.keys().next().cloned())
            .unwrap_or_else(|| format!("{project_name}.sysml"));
        let path = rfd::FileDialog::new()
            .set_file_name(&workspace_file)
            .add_filter("SysML v2", &["sysml", "kerml"])
            .save_file()?;
        let new_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(project_name)
            .to_string();
        let mut target = SaveTarget::SingleFile {
            workspace_file,
            path,
        };
        Some(write_workspace_to_target(&mut target, files).map(|count| (target, new_name, count)))
    } else {
        let dir = rfd::FileDialog::new()
            .set_title("Choose folder to save model")
            .pick_folder()?;
        let new_name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(project_name)
            .to_string();
        let mut target = SaveTarget::Folder(dir);
        Some(write_workspace_to_target(&mut target, files).map(|count| (target, new_name, count)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_library_files_native() -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(paths) = rfd::FileDialog::new()
        .add_filter("SysML v2 Libraries", &["sysml", "kerml", "kpar"])
        .pick_files()
    {
        for path in paths {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("library.sysml")
                .to_string();
            if ext == "kpar" {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(archive) = import_kpar(&bytes) {
                        out.extend(archive.files);
                    }
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((name, text));
            }
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_single_file(name: &str, content: &str) -> String {
    export_text_ext(name, "sysml", content)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_text_ext(name: &str, ext: &str, content: &str) -> String {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(ext, &[ext])
        .save_file()
    {
        match std::fs::write(&path, content) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(err) => format!("Export error: {err}"),
        }
    } else {
        "Export cancelled".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_binary_file(name: &str, ext: &str, bytes: &[u8]) -> String {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(ext, &[ext])
        .save_file()
    {
        match std::fs::write(&path, bytes) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(err) => format!("Export error: {err}"),
        }
    } else {
        "Export cancelled".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_all_files(files: &BTreeMap<String, String>) -> String {
    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
        let mut count = 0usize;
        for (name, content) in files {
            if std::fs::write(dir.join(name), content).is_ok() {
                count += 1;
            }
        }
        format!("Exported {count} .sysml file(s) to {}", dir.display())
    } else {
        "Export cancelled".to_string()
    }
}

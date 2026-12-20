use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use syssur_collab::{ProjectCollab, SyncMessage};
use syssur_model::DefinitionGraph;
use syssur_store::{ProjectStore, StoreBackend, StoredFileSnapshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;

#[derive(Clone, Debug)]
pub enum WorkspaceSource {
    DiskDir(PathBuf),
    DiskFile(PathBuf),
    Sqlite { db_url: String, project_id: String },
    LiveServer { ws_url: String },
    InMemory(BTreeMap<String, String>),
}

pub struct WorkspaceSession {
    pub source: WorkspaceSource,
    pub collab: ProjectCollab,
    pub files: BTreeMap<String, String>,
    pub external_libraries: BTreeMap<String, String>,
    pub graph: DefinitionGraph,
}

impl WorkspaceSession {
    pub async fn load(
        source: WorkspaceSource,
        external_libraries: BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let (collab, files) = load_source(&source).await?;
        let graph = syssur_analysis::parse_and_analyze_workspace(
            &files,
            &external_libraries,
            &syssur_lang::lint::LintOptions::default(),
        )
        .graph;
        Ok(Self {
            source,
            collab,
            files,
            external_libraries,
            graph,
        })
    }

    pub fn from_in_memory(files: BTreeMap<String, String>) -> Self {
        let mut collab = ProjectCollab::default();
        for (path, text) in &files {
            let _ = collab.open_file(path, text);
        }
        let external_libraries = BTreeMap::new();
        let graph = syssur_analysis::parse_and_analyze_workspace(
            &files,
            &external_libraries,
            &syssur_lang::lint::LintOptions::default(),
        )
        .graph;
        Self {
            source: WorkspaceSource::InMemory(files.clone()),
            collab,
            files,
            external_libraries,
            graph,
        }
    }

    pub async fn reload(&mut self) -> Result<(), String> {
        let (collab, files) = load_source(&self.source).await?;
        self.collab = collab;
        self.files = files;
        self.graph = syssur_analysis::parse_and_analyze_workspace(
            &self.files,
            &self.external_libraries,
            &syssur_lang::lint::LintOptions::default(),
        )
        .graph;
        Ok(())
    }

    pub fn parse_files(&self, files: &BTreeMap<String, String>) -> DefinitionGraph {
        syssur_analysis::parse_and_analyze_workspace(
            files,
            &self.external_libraries,
            &syssur_lang::lint::LintOptions::default(),
        )
        .graph
    }

    pub async fn commit_files(
        &mut self,
        next_files: BTreeMap<String, String>,
        changed_files: &[String],
    ) -> Result<(), String> {
        let mut pending_deltas: Vec<(String, Vec<u8>, String)> = Vec::new();
        for path in changed_files {
            if let Some(new_text) = next_files.get(path) {
                let delta_res = if self.collab.files.contains_key(path) {
                    self.collab.set_file_text(path, new_text)
                } else {
                    self.collab.open_file(path, new_text).map(|()| {
                        let bytes = self
                            .collab
                            .files
                            .get(path)
                            .and_then(|d| d.export_snapshot().ok())
                            .filter(|b| !b.is_empty());
                        bytes
                    })
                };
                match delta_res {
                    Ok(Some(bytes)) => {
                        pending_deltas.push((path.clone(), bytes, new_text.clone()));
                    }
                    Ok(None) => {
                        pending_deltas.push((path.clone(), Vec::new(), new_text.clone()));
                    }
                    Err(e) => return Err(format!("CRDT update error for {path}: {e}")),
                }
            }
        }

        let new_graph = self.parse_files(&next_files);

        match &mut self.source {
            WorkspaceSource::DiskDir(dir) => {
                for path in changed_files {
                    if let Some(content) = next_files.get(path) {
                        let dest = dir.join(sanitize_relative_path(path));
                        if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                            std::fs::create_dir_all(parent).map_err(|e| {
                                format!("Failed to create directory {}: {e}", parent.display())
                            })?;
                        }
                        std::fs::write(&dest, content)
                            .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                    }
                }
            }
            WorkspaceSource::DiskFile(file_path) => {
                if let Some(target_name) = changed_files.first() {
                    if let Some(content) = next_files.get(target_name) {
                        std::fs::write(&*file_path, content)
                            .map_err(|e| format!("Failed to write {}: {e}", file_path.display()))?;
                    }
                }
            }
            WorkspaceSource::Sqlite { db_url, project_id } => {
                let store = StoreBackend::connect(db_url, 4)
                    .await
                    .map_err(|e| format!("Database connect error: {e}"))?;
                for path in changed_files {
                    if let Some(doc) = self.collab.files.get(path) {
                        let snap = doc
                            .export_snapshot()
                            .map_err(|e| format!("CRDT snapshot error: {e}"))?;
                        store
                            .save_file_snapshot(&StoredFileSnapshot {
                                project_id: project_id.clone(),
                                file_path: path.clone(),
                                content: doc.text(),
                                crdt_snapshot: snap,
                            })
                            .await
                            .map_err(|e| format!("SQLite save error: {e}"))?;
                    }
                }
                store
                    .replace_trace_links(project_id, &new_graph.trace_links)
                    .await
                    .map_err(|e| format!("SQLite trace update error: {e}"))?;
            }
            WorkspaceSource::LiveServer { ws_url } => {
                let deltas_only: Vec<(String, Vec<u8>)> = pending_deltas
                    .iter()
                    .filter(|(_, bytes, _)| !bytes.is_empty())
                    .map(|(p, b, _)| (p.clone(), b.clone()))
                    .collect();
                if !deltas_only.is_empty() {
                    push_ws_deltas(ws_url, deltas_only).await?;
                }
            }
            WorkspaceSource::InMemory(map) => {
                *map = next_files.clone();
            }
        }

        self.files = next_files;
        self.graph = new_graph;
        Ok(())
    }
}

pub fn sanitize_relative_path(name: &str) -> PathBuf {
    let mut rel = PathBuf::new();
    for comp in Path::new(name).components() {
        if let Component::Normal(seg) = comp {
            rel.push(seg);
        }
    }
    if rel.as_os_str().is_empty() {
        rel.push("model.sysml");
    }
    rel
}

pub fn read_folder_model_files(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    fn visit(root: &Path, cur: &Path, out: &mut BTreeMap<String, String>) -> Result<(), String> {
        let entries = std::fs::read_dir(cur)
            .map_err(|e| format!("Failed to read directory {}: {e}", cur.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let fname = entry.file_name();
            let fname_str = fname.to_string_lossy();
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
                    out.insert(rel, content);
                }
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    visit(dir, dir, &mut out)?;
    Ok(out)
}

async fn load_source(
    source: &WorkspaceSource,
) -> Result<(ProjectCollab, BTreeMap<String, String>), String> {
    match source {
        WorkspaceSource::DiskDir(dir) => {
            if !dir.exists() {
                return Err(format!(
                    "Workspace directory does not exist: {}",
                    dir.display()
                ));
            }
            let files = read_folder_model_files(dir)?;
            let mut collab = ProjectCollab::default();
            for (path, text) in &files {
                let _ = collab.open_file(path, text);
            }
            Ok((collab, files))
        }
        WorkspaceSource::DiskFile(path) => {
            if !path.exists() {
                return Err(format!("Model file does not exist: {}", path.display()));
            }
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.sysml")
                .to_string();
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            let mut collab = ProjectCollab::default();
            let _ = collab.open_file(&name, &content);
            let mut files = BTreeMap::new();
            files.insert(name, content);
            Ok((collab, files))
        }
        WorkspaceSource::Sqlite { db_url, project_id } => {
            let store = StoreBackend::connect(db_url, 4)
                .await
                .map_err(|e| format!("Database connect error: {e}"))?;
            let snaps = store
                .list_files(project_id)
                .await
                .map_err(|e| format!("Database list_files error: {e}"))?;
            let mut collab = ProjectCollab::default();
            for snap in snaps {
                if !snap.crdt_snapshot.is_empty() {
                    let _ = collab.import_file_delta(&snap.file_path, &snap.crdt_snapshot);
                } else {
                    let _ = collab.open_file(&snap.file_path, &snap.content);
                }
            }
            let files = collab.snapshot_texts();
            Ok((collab, files))
        }
        WorkspaceSource::LiveServer { ws_url } => load_ws_workspace(ws_url).await,
        WorkspaceSource::InMemory(map) => {
            let mut collab = ProjectCollab::default();
            for (path, text) in map {
                let _ = collab.open_file(path, text);
            }
            Ok((collab, map.clone()))
        }
    }
}

async fn load_ws_workspace(
    ws_url: &str,
) -> Result<(ProjectCollab, BTreeMap<String, String>), String> {
    let (mut ws, _) = connect_async(ws_url)
        .await
        .map_err(|e| format!("WebSocket connect error ({ws_url}): {e}"))?;
    let mut collab = ProjectCollab::default();

    let hello = serde_json::to_string(&SyncMessage::Hello {
        versions: collab.encode_versions(),
    })
    .map_err(|e| e.to_string())?;
    ws.send(WsMessage::Text(hello.into()))
        .await
        .map_err(|e| format!("WebSocket send Hello error: {e}"))?;

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(800);
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let idle = std::time::Duration::from_millis(150).min(deadline - now);
        match tokio::time::timeout(idle, ws.next()).await {
            Ok(Some(Ok(WsMessage::Text(txt)))) => {
                if let Ok(msg) = serde_json::from_str::<SyncMessage>(&txt) {
                    match msg {
                        SyncMessage::Hello { versions } => {
                            let reply = SyncMessage::Hello {
                                versions: collab.encode_versions(),
                            };
                            if !versions.is_empty() {
                                if let Ok(json) = serde_json::to_string(&reply) {
                                    let _ = ws.send(WsMessage::Text(json.into())).await;
                                }
                            }
                        }
                        SyncMessage::Delta { file, bytes } => {
                            let _ = collab.import_file_delta(&file, &bytes);
                        }
                        SyncMessage::ReadOnlySnapshot { file, content } => {
                            let _ = collab.open_file(&file, &content);
                        }
                        _ => {}
                    }
                }
            }
            _ => break,
        }
    }
    let _ = ws.close(None).await;
    let files = collab.snapshot_texts();
    Ok((collab, files))
}

async fn push_ws_deltas(ws_url: &str, deltas: Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let (mut ws, _) = connect_async(ws_url)
        .await
        .map_err(|e| format!("WebSocket connect error ({ws_url}): {e}"))?;
    for (file, bytes) in deltas {
        let json = serde_json::to_string(&SyncMessage::Delta { file, bytes })
            .map_err(|e| e.to_string())?;
        ws.send(WsMessage::Text(json.into()))
            .await
            .map_err(|e| format!("WebSocket send Delta error: {e}"))?;
    }
    let _ = ws.close(None).await;
    Ok(())
}

/// Converts a UTF-8 byte offset in `text` to 1-based `(line, column)`.
pub fn byte_offset_to_line_col(text: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(text.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in text.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Computes a standard line-based unified diff for `file` between `before` and `after`.
pub fn unified_diff(file: &str, before: &str, after: &str) -> String {
    if before == after {
        return String::new();
    }
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let m = a.len();
    let n = b.len();

    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    #[derive(Clone)]
    enum DiffOp<'a> {
        Equal(&'a str),
        Remove(&'a str),
        Add(&'a str),
    }

    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if a[i] == b[j] {
            ops.push(DiffOp::Equal(a[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(DiffOp::Remove(a[i]));
            i += 1;
        } else {
            ops.push(DiffOp::Add(b[j]));
            j += 1;
        }
    }
    while i < m {
        ops.push(DiffOp::Remove(a[i]));
        i += 1;
    }
    while j < n {
        ops.push(DiffOp::Add(b[j]));
        j += 1;
    }

    let changed_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| (!matches!(op, DiffOp::Equal(_))).then_some(idx))
        .collect();
    if changed_indices.is_empty() {
        return String::new();
    }

    let mut out = format!("--- a/{file}\n+++ b/{file}\n");
    let ctx = 3usize;
    let mut group_start = 0usize;
    while group_start < changed_indices.len() {
        let mut group_end = group_start;
        while group_end + 1 < changed_indices.len()
            && changed_indices[group_end + 1] <= changed_indices[group_end] + ctx * 2 + 1
        {
            group_end += 1;
        }
        let win_start = changed_indices[group_start].saturating_sub(ctx);
        let win_end = (changed_indices[group_end] + ctx + 1).min(ops.len());

        let old_before = ops[..win_start]
            .iter()
            .filter(|o| !matches!(o, DiffOp::Add(_)))
            .count();
        let new_before = ops[..win_start]
            .iter()
            .filter(|o| !matches!(o, DiffOp::Remove(_)))
            .count();
        let old_len = ops[win_start..win_end]
            .iter()
            .filter(|o| !matches!(o, DiffOp::Add(_)))
            .count();
        let new_len = ops[win_start..win_end]
            .iter()
            .filter(|o| !matches!(o, DiffOp::Remove(_)))
            .count();

        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            old_before + 1,
            old_len,
            new_before + 1,
            new_len
        ));
        for op in &ops[win_start..win_end] {
            match op {
                DiffOp::Equal(line) => out.push_str(&format!(" {line}\n")),
                DiffOp::Remove(line) => out.push_str(&format!("-{line}\n")),
                DiffOp::Add(line) => out.push_str(&format!("+{line}\n")),
            }
        }
        group_start = group_end + 1;
    }

    out
}

use clap::{Subcommand, ValueEnum};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use syssur_alm::{
    build_connector, compute_sync_plan, execute_sync, export_reqif_bytes,
    extract_local_alm_records, parse_reqif_bytes, plan_sysml_edits, AlmCredentials, AlmItemKind,
    AlmProviderKind, AlmSecretStore, AlmWorkspaceConfig, AppliedItemUpdate, ConflictResolution,
    SyncActionKind, SyncDirection, SyncExecutionReport, SyncPlan, TrackerMapping,
};
use syssur_cmd::{apply_workspace_edits, TextEdit};
use syssur_lang::SysmlEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliAlmFormat {
    Human,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliAlmDirection {
    Pull,
    Push,
    Bidirectional,
}

impl From<CliAlmDirection> for SyncDirection {
    fn from(value: CliAlmDirection) -> Self {
        match value {
            CliAlmDirection::Pull => Self::Pull,
            CliAlmDirection::Push => Self::Push,
            CliAlmDirection::Bidirectional => Self::Bidirectional,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliConflictPolicy {
    Skip,
    Local,
    Remote,
}

impl From<CliConflictPolicy> for ConflictResolution {
    fn from(value: CliConflictPolicy) -> Self {
        match value {
            CliConflictPolicy::Skip => Self::Skip,
            CliConflictPolicy::Local => Self::KeepLocal,
            CliConflictPolicy::Remote => Self::TakeRemote,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliAlmItemKind {
    Requirement,
    Constraint,
}

impl From<CliAlmItemKind> for AlmItemKind {
    fn from(value: CliAlmItemKind) -> Self {
        match value {
            CliAlmItemKind::Requirement => Self::Requirement,
            CliAlmItemKind::Constraint => Self::Constraint,
        }
    }
}

#[derive(Subcommand, Clone, Debug)]
pub enum AlmSubcommand {
    /// Inspect configured ALM connections and linked @AlmItem elements
    Status {
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Compute 3-way diff between workspace .sysml and ALM without mutating either side
    Diff {
        #[arg(long)]
        connection: Option<String>,
        #[arg(long, value_enum, default_value_t = CliAlmDirection::Bidirectional)]
        direction: CliAlmDirection,
        #[arg(long)]
        fail_on_drift: bool,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Pull updated requirements & constraints from ALM into workspace .sysml files
    Pull {
        #[arg(long)]
        connection: Option<String>,
        #[arg(long)]
        apply: bool,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Push local requirement & constraint edits to ALM
    Push {
        #[arg(long)]
        connection: Option<String>,
        #[arg(long)]
        apply: bool,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Run bidirectional 3-way synchronization between workspace .sysml and ALM
    Sync {
        #[arg(long)]
        connection: Option<String>,
        #[arg(long, value_enum, default_value_t = CliConflictPolicy::Skip)]
        on_conflict: CliConflictPolicy,
        #[arg(long)]
        apply: bool,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Import requirements & constraints from a .reqif or .reqifz file into .sysml
    ReqifImport {
        file: PathBuf,
        #[arg(long, default_value = "requirements.sysml")]
        target_file: String,
        #[arg(long, default_value = "Requirements")]
        package: String,
        #[arg(long, value_enum, default_value_t = CliAlmItemKind::Requirement)]
        item_kind: CliAlmItemKind,
        #[arg(long)]
        apply: bool,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
    /// Export workspace requirements & constraints to a .reqif or .reqifz file
    ReqifExport {
        out: PathBuf,
        #[arg(long)]
        package: Option<String>,
        #[arg(long, value_enum, default_value_t = CliAlmFormat::Human)]
        format: CliAlmFormat,
    },
}

#[derive(Serialize)]
struct AlmStatusOutput {
    connections: Vec<String>,
    requirement_count: usize,
    constraint_count: usize,
    linked_alm_items: usize,
}

#[derive(Debug)]
pub struct AlmCliOutcome {
    pub has_drift: bool,
    pub output_text: String,
}

pub fn load_workspace_sysml_files(ws_root: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<(), String> {
        let entries = std::fs::read_dir(dir)
            .map_err(|e| format!("Failed to read dir {}: {e}", dir.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let fname = entry.file_name();
            if fname == ".git" || fname == ".syssur" || fname == "target" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out)?;
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext == "sysml" || ext == "kerml" {
                    let rel = path
                        .strip_prefix(root)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    let txt = std::fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
                    out.insert(rel, txt);
                }
            }
        }
        Ok(())
    }
    walk(ws_root, ws_root, &mut out)?;
    Ok(out)
}

/// Resolves an edit target below `ws_root`, rejecting `..`, absolute paths and symlinks that
/// lead outside the workspace.
fn resolve_edit_target(ws_root: &Path, rel: &str) -> Result<PathBuf, String> {
    let outside = || format!("Refusing to write '{rel}': path is outside the workspace");
    let is_relative = !rel.is_empty()
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !is_relative {
        return Err(outside());
    }
    let full = ws_root.join(rel);
    let root = std::fs::canonicalize(ws_root)
        .map_err(|e| format!("Failed to resolve {}: {e}", ws_root.display()))?;
    let existing = full
        .ancestors()
        .find(|path| path.symlink_metadata().is_ok())
        .unwrap_or(ws_root);
    match std::fs::canonicalize(existing) {
        Ok(resolved) if resolved.starts_with(&root) => Ok(full),
        _ => Err(outside()),
    }
}

/// Applies `edits` below `ws_root` and returns the number of files written.
///
/// Every edit is validated before the first file is written.
pub fn apply_edits_to_disk(ws_root: &Path, edits: &[TextEdit]) -> Result<usize, String> {
    let mut targets = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for edit in edits {
        if targets.contains_key(&edit.file) {
            continue;
        }
        let full = resolve_edit_target(ws_root, &edit.file)?;
        if full.exists() {
            let source = std::fs::read_to_string(&full)
                .map_err(|e| format!("Failed to read {}: {e}", full.display()))?;
            sources.insert(edit.file.clone(), source);
        }
        targets.insert(edit.file.clone(), full);
    }
    let changed = apply_workspace_edits(&sources, edits).map_err(|e| e.to_string())?;
    for (file, text) in &changed {
        let full = &targets[file];
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
        }
        std::fs::write(full, text)
            .map_err(|e| format!("Failed to write {}: {e}", full.display()))?;
    }
    Ok(changed.len())
}

mod commands;

pub fn run_alm_command(ws_root: &Path, cmd: AlmSubcommand) -> Result<AlmCliOutcome, String> {
    commands::run(ws_root, cmd)
}

fn select_connections<'a>(
    cfg: &'a AlmWorkspaceConfig,
    name: Option<&str>,
) -> Result<Vec<&'a syssur_alm::AlmConnectionProfile>, String> {
    if cfg.connections.is_empty() {
        return Err("No ALM connections configured in .syssur/alm.json".to_string());
    }
    match name {
        Some(target) => cfg
            .connections
            .iter()
            .find(|c| c.name == target)
            .map(|c| vec![c])
            .ok_or_else(|| format!("ALM connection '{target}' not found in .syssur/alm.json")),
        None => Ok(cfg.connections.iter().collect()),
    }
}

fn build_plans_for_selection(
    cfg: &AlmWorkspaceConfig,
    secrets: &AlmSecretStore,
    graph: &syssur_model::DefinitionGraph,
    conn_name: Option<&str>,
    direction: SyncDirection,
    conflict_policy: ConflictResolution,
) -> Result<Vec<SyncPlan>, String> {
    let conns = select_connections(cfg, conn_name)?;
    let mut plans = Vec::new();
    for prof in conns {
        let creds = secrets.resolve_credentials(prof, &AlmCredentials::default());
        let connector = build_connector(prof, &creds).map_err(|e| e.to_string())?;
        for mapping in &prof.trackers {
            let local = extract_local_alm_records(graph, mapping);
            let remote = connector.fetch_items(mapping).map_err(|e| e.to_string())?;
            let mut plan = compute_sync_plan(
                &local,
                &remote,
                direction,
                mapping,
                prof.provider,
                &prof.name,
            );
            for item in &mut plan.items {
                if item.action == SyncActionKind::Conflict {
                    item.resolution = conflict_policy;
                }
            }
            plans.push(plan);
        }
    }
    Ok(plans)
}

struct ExecuteDirectionOpts<'a> {
    conn_name: Option<&'a str>,
    direction: SyncDirection,
    conflict_policy: ConflictResolution,
    apply: bool,
    format: CliAlmFormat,
}

fn execute_direction(
    ws_root: &Path,
    cfg: &AlmWorkspaceConfig,
    secrets: &AlmSecretStore,
    files: &BTreeMap<String, String>,
    graph: &syssur_model::DefinitionGraph,
    opts: ExecuteDirectionOpts<'_>,
) -> Result<AlmCliOutcome, String> {
    let ExecuteDirectionOpts {
        conn_name,
        direction,
        conflict_policy,
        apply,
        format,
    } = opts;
    let conns = select_connections(cfg, conn_name)?;
    if !apply {
        let plans =
            build_plans_for_selection(cfg, secrets, graph, conn_name, direction, conflict_policy)?;
        return Ok(AlmCliOutcome {
            has_drift: false,
            output_text: format_plans(&plans, format)?,
        });
    }

    let mut working_files = files.clone();
    let mut total_reports: Vec<SyncExecutionReport> = Vec::new();
    for prof in conns {
        let creds = secrets.resolve_credentials(prof, &AlmCredentials::default());
        let connector = build_connector(prof, &creds).map_err(|e| e.to_string())?;
        for mapping in &prof.trackers {
            let working_parsed = SysmlEngine::parse_workspace(&working_files);
            let local = extract_local_alm_records(&working_parsed.graph, mapping);
            let remote = connector.fetch_items(mapping).map_err(|e| e.to_string())?;
            let mut plan = compute_sync_plan(
                &local,
                &remote,
                direction,
                mapping,
                prof.provider,
                &prof.name,
            );
            for item in &mut plan.items {
                if item.action == SyncActionKind::Conflict {
                    item.resolution = conflict_policy;
                }
            }
            let rep = execute_sync(
                connector.as_ref(),
                &working_files,
                &working_parsed.graph,
                mapping,
                &plan,
            )
            .map_err(|e| e.to_string())?;
            if !rep.text_edits.is_empty() {
                apply_edits_to_disk(ws_root, &rep.text_edits)?;
                let changed = apply_workspace_edits(&working_files, &rep.text_edits)
                    .map_err(|e| e.to_string())?;
                working_files.extend(changed);
            }
            total_reports.push(rep);
        }
    }

    let text = match format {
        CliAlmFormat::Json => serde_json::to_string_pretty(&total_reports)
            .map_err(|e| format!("Failed to serialize ALM reports: {e}"))?,
        CliAlmFormat::Human => {
            let (mut pc, mut pu, mut sc, mut su, mut sk) = (0, 0, 0, 0, 0);
            for r in &total_reports {
                pc += r.pulled_created;
                pu += r.pulled_updated;
                sc += r.pushed_created;
                su += r.pushed_updated;
                sk += r.skipped;
            }
            format!(
                "ALM Sync applied: pulled_new={pc}, pulled_updated={pu}, pushed_new={sc}, pushed_updated={su}, skipped={sk}"
            )
        }
    };
    Ok(AlmCliOutcome {
        has_drift: false,
        output_text: text,
    })
}

fn format_plans(plans: &[SyncPlan], format: CliAlmFormat) -> Result<String, String> {
    Ok(match format {
        CliAlmFormat::Json => serde_json::to_string_pretty(plans)
            .map_err(|e| format!("Failed to serialize ALM plans: {e}"))?,
        CliAlmFormat::Human => {
            let mut lines = Vec::new();
            for p in plans {
                lines.push(format!(
                    "== Connection '{}' / Tracker {} ({:?}) ==",
                    p.connection_name, p.tracker_id, p.direction
                ));
                for item in &p.items {
                    lines.push(format!(
                        "  [{}] {}: {}",
                        item.action.display_name(),
                        item.id_key,
                        item.summary
                    ));
                }
            }
            lines.join("\n")
        }
    })
}

fn plan_to_applied_updates(plan: &SyncPlan, mapping: &TrackerMapping) -> Vec<AppliedItemUpdate> {
    plan.items
        .iter()
        .filter_map(|i| match i.action {
            SyncActionKind::PullCreate => i.remote.as_ref().map(|rem| AppliedItemUpdate {
                element_id: None,
                element_span: None,
                alm_meta_span: None,
                is_usage: mapping.is_usage,
                record: rem.clone(),
                overwrite_content: true,
            }),
            SyncActionKind::PullUpdate => match (&i.local, &i.remote) {
                (Some(loc), Some(rem)) => Some(AppliedItemUpdate {
                    element_id: Some(loc.element_id.clone()),
                    element_span: Some(loc.span.clone()),
                    alm_meta_span: loc.alm_meta_span.clone(),
                    is_usage: loc.is_usage,
                    record: rem.clone(),
                    overwrite_content: true,
                }),
                _ => None,
            },
            SyncActionKind::Conflict if i.resolution == ConflictResolution::TakeRemote => {
                match (&i.local, &i.remote) {
                    (Some(loc), Some(rem)) => Some(AppliedItemUpdate {
                        element_id: Some(loc.element_id.clone()),
                        element_span: Some(loc.span.clone()),
                        alm_meta_span: loc.alm_meta_span.clone(),
                        is_usage: loc.is_usage,
                        record: rem.clone(),
                        overwrite_content: true,
                    }),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn workspace_root_from_source(
    source: &crate::workspace::WorkspaceSource,
) -> Option<PathBuf> {
    match source {
        crate::workspace::WorkspaceSource::DiskDir(dir) => Some(dir.clone()),
        crate::workspace::WorkspaceSource::DiskFile(file) => file.parent().map(Path::to_path_buf),
        _ => None,
    }
}

fn filter_denied_packages(
    local: Vec<syssur_alm::LocalAlmElement>,
    denied_pkgs: &std::collections::BTreeSet<String>,
) -> Vec<syssur_alm::LocalAlmElement> {
    if denied_pkgs.is_empty() {
        return local;
    }
    local
        .into_iter()
        .filter(|item| {
            let q = item.element_id.as_str();
            !denied_pkgs
                .iter()
                .any(|pkg| q == pkg || q.starts_with(&format!("{pkg}::")))
        })
        .collect()
}

pub(crate) fn mcp_alm_diff_blocking(
    ws_root: Option<PathBuf>,
    graph: syssur_model::DefinitionGraph,
    denied_pkgs: std::collections::BTreeSet<String>,
    connection: Option<String>,
    tracker: Option<String>,
    direction: SyncDirection,
) -> Result<serde_json::Value, String> {
    let root = ws_root.ok_or_else(|| {
        "ALM workspace config (.syssur/alm.json) requires a disk-backed workspace".to_string()
    })?;
    let cfg = AlmWorkspaceConfig::load_from_workspace(&root).map_err(|e| e.to_string())?;
    let secrets = AlmSecretStore::load_default_result().map_err(|e| e.to_string())?;
    let conns = select_connections(&cfg, connection.as_deref())?;
    let mut plans = Vec::new();
    for prof in conns {
        let creds = secrets.resolve_credentials(prof, &AlmCredentials::default());
        let connector = build_connector(prof, &creds).map_err(|e| e.to_string())?;
        for mapping in &prof.trackers {
            if let Some(ref tf) = tracker {
                if mapping.tracker_id != *tf && !mapping.tracker_name.eq_ignore_ascii_case(tf) {
                    continue;
                }
            }
            let local =
                filter_denied_packages(extract_local_alm_records(&graph, mapping), &denied_pkgs);
            let remote = connector.fetch_items(mapping).map_err(|e| e.to_string())?;
            let plan = compute_sync_plan(
                &local,
                &remote,
                direction,
                mapping,
                prof.provider,
                &prof.name,
            );
            plans.push(plan);
        }
    }
    let has_drift = plans.iter().any(|p| {
        p.items
            .iter()
            .any(|i| i.action != SyncActionKind::Unchanged)
    });
    Ok(serde_json::json!({
        "has_drift": has_drift,
        "plans": plans,
    }))
}

pub(crate) type StagedAlmResult<T> = Result<(T, BTreeMap<String, String>, Vec<String>), String>;

pub(crate) struct McpAlmSyncRequest {
    pub ws_root: Option<PathBuf>,
    pub files: BTreeMap<String, String>,
    pub denied_pkgs: std::collections::BTreeSet<String>,
    pub connection: Option<String>,
    pub tracker: Option<String>,
    pub direction: SyncDirection,
    pub conflict_strategy: ConflictResolution,
    pub dry_run: bool,
}

pub(crate) fn mcp_alm_sync_blocking(req: McpAlmSyncRequest) -> StagedAlmResult<serde_json::Value> {
    let McpAlmSyncRequest {
        ws_root,
        files,
        denied_pkgs,
        connection,
        tracker,
        direction,
        conflict_strategy,
        dry_run,
    } = req;
    let root = ws_root.ok_or_else(|| {
        "ALM workspace config (.syssur/alm.json) requires a disk-backed workspace".to_string()
    })?;
    let cfg = AlmWorkspaceConfig::load_from_workspace(&root).map_err(|e| e.to_string())?;
    let secrets = AlmSecretStore::load_default_result().map_err(|e| e.to_string())?;
    let conns = select_connections(&cfg, connection.as_deref())?;

    let mut working_files = files;
    let mut all_changed = std::collections::BTreeSet::new();
    let mut reports = Vec::new();
    let mut plans = Vec::new();

    for prof in conns {
        let creds = secrets.resolve_credentials(prof, &AlmCredentials::default());
        let connector = build_connector(prof, &creds).map_err(|e| e.to_string())?;
        for mapping in &prof.trackers {
            if let Some(ref tf) = tracker {
                if mapping.tracker_id != *tf && !mapping.tracker_name.eq_ignore_ascii_case(tf) {
                    continue;
                }
            }
            let parsed = SysmlEngine::parse_workspace(&working_files);
            let local = filter_denied_packages(
                extract_local_alm_records(&parsed.graph, mapping),
                &denied_pkgs,
            );
            let remote = connector.fetch_items(mapping).map_err(|e| e.to_string())?;
            let mut plan = compute_sync_plan(
                &local,
                &remote,
                direction,
                mapping,
                prof.provider,
                &prof.name,
            );
            for item in &mut plan.items {
                if item.action == SyncActionKind::Conflict {
                    item.resolution = conflict_strategy;
                }
            }
            if dry_run {
                let updates = plan_to_applied_updates(&plan, mapping);
                let edits = plan_sysml_edits(
                    &working_files,
                    &parsed.graph,
                    mapping,
                    prof.provider,
                    &updates,
                )
                .map_err(|e| e.to_string())?;
                let changed =
                    apply_workspace_edits(&working_files, &edits).map_err(|e| e.to_string())?;
                all_changed.extend(changed.keys().cloned());
                working_files.extend(changed);
                plans.push(plan);
            } else {
                let rep = execute_sync(
                    connector.as_ref(),
                    &working_files,
                    &parsed.graph,
                    mapping,
                    &plan,
                )
                .map_err(|e| e.to_string())?;
                if !rep.text_edits.is_empty() {
                    let changed = apply_workspace_edits(&working_files, &rep.text_edits)
                        .map_err(|e| e.to_string())?;
                    all_changed.extend(changed.keys().cloned());
                    working_files.extend(changed);
                }
                reports.push(rep);
            }
        }
    }

    let changed_list: Vec<String> = all_changed.into_iter().collect();
    let summary = if dry_run {
        serde_json::json!({
            "committed": false,
            "dry_run": true,
            "plans": plans,
        })
    } else {
        serde_json::json!({
            "committed": true,
            "dry_run": false,
            "reports": reports,
        })
    };
    Ok((summary, working_files, changed_list))
}

pub(crate) fn mcp_reqif_import_staged(
    files: &BTreeMap<String, String>,
    graph: &syssur_model::DefinitionGraph,
    bytes: &[u8],
    filename: &str,
    target_file: &str,
    target_package: &str,
    item_kind: AlmItemKind,
) -> StagedAlmResult<usize> {
    let remote = parse_reqif_bytes(bytes, filename).map_err(|e| e.to_string())?;
    let imported_count = remote.len();
    let mapping = TrackerMapping {
        tracker_id: "reqif".to_string(),
        tracker_name: filename.to_string(),
        item_kind,
        target_file: target_file.to_string(),
        target_package: target_package.to_string(),
        ..Default::default()
    };
    let local = extract_local_alm_records(graph, &mapping);
    let mut plan = compute_sync_plan(
        &local,
        &remote,
        SyncDirection::Pull,
        &mapping,
        AlmProviderKind::ReqIf,
        "reqif",
    );
    for item in &mut plan.items {
        if item.action == SyncActionKind::Conflict {
            item.resolution = ConflictResolution::TakeRemote;
        }
    }
    let updates = plan_to_applied_updates(&plan, &mapping);
    let edits = plan_sysml_edits(files, graph, &mapping, AlmProviderKind::ReqIf, &updates)
        .map_err(|e| e.to_string())?;
    let changed = apply_workspace_edits(files, &edits).map_err(|e| e.to_string())?;
    let changed_names = changed.keys().cloned().collect();
    let mut next_files = files.clone();
    next_files.extend(changed);
    Ok((imported_count, next_files, changed_names))
}

pub(crate) fn collect_reqif_export_records(
    graph: &syssur_model::DefinitionGraph,
    denied_pkgs: &std::collections::BTreeSet<String>,
    package_filter: Option<&str>,
) -> Vec<syssur_alm::AlmRecord> {
    let mut records = Vec::new();
    for kind in [AlmItemKind::Requirement, AlmItemKind::Constraint] {
        let mut mapping = TrackerMapping {
            item_kind: kind,
            ..Default::default()
        };
        if let Some(pkg) = package_filter {
            mapping.target_package = pkg.to_string();
        }
        for item in extract_local_alm_records(graph, &mapping) {
            if let Some(pkg) = package_filter {
                let s = item.element_id.as_str();
                if s != pkg && !s.starts_with(&format!("{pkg}::")) {
                    continue;
                }
            }
            if !denied_pkgs.is_empty()
                && denied_pkgs.iter().any(|p| {
                    item.element_id.as_str() == p
                        || item.element_id.as_str().starts_with(&format!("{p}::"))
                })
            {
                continue;
            }
            records.push(item.record);
        }
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(file: &str, start: usize) -> TextEdit {
        TextEdit {
            file: file.into(),
            start,
            end: start,
            replacement: "// synced\n".into(),
        }
    }

    #[test]
    fn edits_cannot_leave_the_workspace_and_apply_all_or_nothing() {
        let base = std::env::temp_dir().join(format!("syssur_alm_edits_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("ws");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.sysml"), "package A;\n").unwrap();
        let outside = base.join("outside.sysml");

        let mut escaping = vec![
            "../outside.sysml".to_string(),
            outside.display().to_string(),
        ];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&base, root.join("link")).unwrap();
            escaping.push("link/outside.sysml".into());
        }
        for file in escaping {
            let edits = [insert("a.sysml", 0), insert(&file, 0)];
            assert!(apply_edits_to_disk(&root, &edits).is_err(), "{file}");
        }
        let out_of_range = [insert("a.sysml", 0), insert("a.sysml", 999)];
        assert!(apply_edits_to_disk(&root, &out_of_range).is_err());
        assert!(!outside.exists());
        assert_eq!(
            std::fs::read_to_string(root.join("a.sysml")).unwrap(),
            "package A;\n"
        );

        let valid = [insert("a.sysml", 0), insert("sub/new.sysml", 0)];
        assert_eq!(apply_edits_to_disk(&root, &valid).unwrap(), 2);
        assert!(root.join("sub/new.sysml").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}

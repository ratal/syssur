use super::*;

struct CommandContext {
    config: AlmWorkspaceConfig,
    files: BTreeMap<String, String>,
    graph: syssur_model::DefinitionGraph,
    secrets: AlmSecretStore,
}

impl CommandContext {
    fn load(ws_root: &Path) -> Result<Self, String> {
        let config =
            AlmWorkspaceConfig::load_from_workspace(ws_root).map_err(|error| error.to_string())?;
        let files = load_workspace_sysml_files(ws_root)?;
        let graph = SysmlEngine::parse_workspace(&files).graph;
        let secrets = AlmSecretStore::load_default_result().map_err(|error| error.to_string())?;
        Ok(Self {
            config,
            files,
            graph,
            secrets,
        })
    }
}

struct SyncOptions {
    connection: Option<String>,
    direction: SyncDirection,
    conflict_policy: ConflictResolution,
    apply: bool,
    format: CliAlmFormat,
}

struct ReqifImportOptions {
    file: PathBuf,
    target_file: String,
    package: String,
    item_kind: CliAlmItemKind,
    apply: bool,
    format: CliAlmFormat,
}

pub(super) fn run(ws_root: &Path, command: AlmSubcommand) -> Result<AlmCliOutcome, String> {
    let context = CommandContext::load(ws_root)?;
    match command {
        AlmSubcommand::Status { format } => run_status(&context, format),
        AlmSubcommand::Diff {
            connection,
            direction,
            fail_on_drift,
            format,
        } => run_diff(&context, connection, direction, fail_on_drift, format),
        AlmSubcommand::Pull {
            connection,
            apply,
            format,
        } => run_sync(
            ws_root,
            &context,
            SyncOptions {
                connection,
                direction: SyncDirection::Pull,
                conflict_policy: ConflictResolution::TakeRemote,
                apply,
                format,
            },
        ),
        AlmSubcommand::Push {
            connection,
            apply,
            format,
        } => run_sync(
            ws_root,
            &context,
            SyncOptions {
                connection,
                direction: SyncDirection::Push,
                conflict_policy: ConflictResolution::KeepLocal,
                apply,
                format,
            },
        ),
        AlmSubcommand::Sync {
            connection,
            on_conflict,
            apply,
            format,
        } => run_sync(
            ws_root,
            &context,
            SyncOptions {
                connection,
                direction: SyncDirection::Bidirectional,
                conflict_policy: on_conflict.into(),
                apply,
                format,
            },
        ),
        AlmSubcommand::ReqifImport {
            file,
            target_file,
            package,
            item_kind,
            apply,
            format,
        } => run_reqif_import(
            ws_root,
            &context,
            ReqifImportOptions {
                file,
                target_file,
                package,
                item_kind,
                apply,
                format,
            },
        ),
        AlmSubcommand::ReqifExport {
            out,
            package,
            format,
        } => run_reqif_export(&context, out, package, format),
    }
}

fn run_status(context: &CommandContext, format: CliAlmFormat) -> Result<AlmCliOutcome, String> {
    let linked = context
        .graph
        .metadata_annotations
        .iter()
        .filter(|annotation| syssur_alm::AlmItemMeta::from_annotation(annotation).is_some())
        .count();
    let constraints = context
        .graph
        .generic_elements
        .values()
        .filter(|element| {
            matches!(
                element.kind,
                syssur_model::SysmlElementKind::Constraint
                    | syssur_model::SysmlElementKind::AssertConstraint
            )
        })
        .count();
    let status = AlmStatusOutput {
        connections: context
            .config
            .connections
            .iter()
            .map(|connection| format!("{} ({})", connection.name, connection.provider.as_str()))
            .collect(),
        requirement_count: context.graph.requirements.len(),
        constraint_count: constraints,
        linked_alm_items: linked,
    };
    let output_text = match format {
        CliAlmFormat::Json => serde_json::to_string_pretty(&status)
            .map_err(|error| format!("Failed to serialize ALM status: {error}"))?,
        CliAlmFormat::Human => format!(
            "ALM Status: {} connection(s), {} requirement(s), {} constraint(s), {} @AlmItem link(s)",
            status.connections.len(),
            status.requirement_count,
            status.constraint_count,
            status.linked_alm_items
        ),
    };
    Ok(AlmCliOutcome {
        has_drift: false,
        output_text,
    })
}

fn run_diff(
    context: &CommandContext,
    connection: Option<String>,
    direction: CliAlmDirection,
    fail_on_drift: bool,
    format: CliAlmFormat,
) -> Result<AlmCliOutcome, String> {
    let plans = build_plans_for_selection(
        &context.config,
        &context.secrets,
        &context.graph,
        connection.as_deref(),
        direction.into(),
        ConflictResolution::Skip,
    )?;
    let has_drift = fail_on_drift
        && plans.iter().any(|plan| {
            plan.items
                .iter()
                .any(|item| item.action != SyncActionKind::Unchanged)
        });
    Ok(AlmCliOutcome {
        has_drift,
        output_text: format_plans(&plans, format)?,
    })
}

fn run_sync(
    ws_root: &Path,
    context: &CommandContext,
    options: SyncOptions,
) -> Result<AlmCliOutcome, String> {
    let SyncOptions {
        connection,
        direction,
        conflict_policy,
        apply,
        format,
    } = options;
    execute_direction(
        ws_root,
        &context.config,
        &context.secrets,
        &context.files,
        &context.graph,
        ExecuteDirectionOpts {
            conn_name: connection.as_deref(),
            direction,
            conflict_policy,
            apply,
            format,
        },
    )
}

fn run_reqif_import(
    ws_root: &Path,
    context: &CommandContext,
    options: ReqifImportOptions,
) -> Result<AlmCliOutcome, String> {
    let ReqifImportOptions {
        file,
        target_file,
        package,
        item_kind,
        apply,
        format,
    } = options;
    let bytes = std::fs::read(&file)
        .map_err(|error| format!("Failed to read {}: {error}", file.display()))?;
    let filename = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("import.reqif");
    let wanted_kind: AlmItemKind = item_kind.into();
    let remote: Vec<_> = parse_reqif_bytes(&bytes, filename)
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|record| record.kind == wanted_kind)
        .collect();
    let mapping = TrackerMapping {
        tracker_id: "reqif".into(),
        tracker_name: "ReqIF".into(),
        item_kind: wanted_kind,
        target_file,
        target_package: package,
        ..Default::default()
    };
    let local = extract_local_alm_records(&context.graph, &mapping);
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
    if !apply {
        return Ok(AlmCliOutcome {
            has_drift: false,
            output_text: format_plans(&[plan], format)?,
        });
    }
    let updates = plan_to_applied_updates(&plan, &mapping);
    let edits = plan_sysml_edits(
        &context.files,
        &context.graph,
        &mapping,
        AlmProviderKind::ReqIf,
        &updates,
    )
    .map_err(|error| error.to_string())?;
    let touched = apply_edits_to_disk(ws_root, &edits)?;
    let output_text = match format {
        CliAlmFormat::Json => serde_json::to_string_pretty(&edits)
            .map_err(|error| format!("Failed to serialize ALM edits: {error}"))?,
        CliAlmFormat::Human => format!(
            "Imported {} item(s) from {} ({} edit(s) written across {} file(s))",
            updates.len(),
            file.display(),
            edits.len(),
            touched
        ),
    };
    Ok(AlmCliOutcome {
        has_drift: false,
        output_text,
    })
}

fn run_reqif_export(
    context: &CommandContext,
    out: PathBuf,
    package: Option<String>,
    format: CliAlmFormat,
) -> Result<AlmCliOutcome, String> {
    let package_filter = package.unwrap_or_default();
    let requirement_mapping = TrackerMapping {
        tracker_id: "reqif-requirements".into(),
        item_kind: AlmItemKind::Requirement,
        target_package: package_filter.clone(),
        ..Default::default()
    };
    let constraint_mapping = TrackerMapping {
        tracker_id: "reqif-constraints".into(),
        item_kind: AlmItemKind::Constraint,
        target_package: package_filter,
        ..Default::default()
    };
    let mut records: Vec<_> = extract_local_alm_records(&context.graph, &requirement_mapping)
        .into_iter()
        .map(|local| local.record)
        .collect();
    records.extend(
        extract_local_alm_records(&context.graph, &constraint_mapping)
            .into_iter()
            .map(|local| local.record),
    );
    let as_reqifz = out
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("reqifz"));
    let bytes = export_reqif_bytes(&records, "Syssur SysML v2 Export", as_reqifz)
        .map_err(|error| error.to_string())?;
    if let Some(parent) = out.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create dir {}: {error}", parent.display()))?;
    }
    std::fs::write(&out, &bytes)
        .map_err(|error| format!("Failed to write {}: {error}", out.display()))?;
    let output_text = match format {
        CliAlmFormat::Json => serde_json::json!({
            "exported": records.len(),
            "path": out.display().to_string(),
            "bytes": bytes.len(),
        })
        .to_string(),
        CliAlmFormat::Human => format!(
            "Exported {} requirement/constraint record(s) to {} ({} bytes)",
            records.len(),
            out.display(),
            bytes.len()
        ),
    };
    Ok(AlmCliOutcome {
        has_drift: false,
        output_text,
    })
}

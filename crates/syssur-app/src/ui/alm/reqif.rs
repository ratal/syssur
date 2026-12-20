use super::*;

pub(super) fn collect_all_local_records(graph: &DefinitionGraph) -> Vec<syssur_alm::AlmRecord> {
    let req_map = TrackerMapping {
        tracker_id: "reqif-requirements".into(),
        item_kind: AlmItemKind::Requirement,
        target_package: String::new(),
        ..Default::default()
    };
    let cst_map = TrackerMapping {
        tracker_id: "reqif-constraints".into(),
        item_kind: AlmItemKind::Constraint,
        target_package: String::new(),
        ..Default::default()
    };
    let mut records: Vec<_> = extract_local_alm_records(graph, &req_map)
        .into_iter()
        .map(|l| l.record)
        .collect();
    records.extend(
        extract_local_alm_records(graph, &cst_map)
            .into_iter()
            .map(|l| l.record),
    );
    records
}

pub(super) fn run_reqif_export_ui(
    graph: &DefinitionGraph,
    state: &mut AlmModalState,
) -> Option<String> {
    let records = collect_all_local_records(graph);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = rfd::FileDialog::new()
            .set_file_name("syssur-requirements.reqifz")
            .add_filter("ReqIF Archive", &["reqifz", "reqif"])
            .save_file()?;
        let as_reqifz = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("reqifz"));
        match export_reqif_bytes(&records, "Syssur SysML v2 Export", as_reqifz).and_then(|b| {
            std::fs::write(&path, b).map_err(|e| syssur_alm::AlmError::Io(e.to_string()))
        }) {
            Ok(()) => {
                let msg = format!("Exported {} items to {}", records.len(), path.display());
                state.status_msg = Some(msg.clone());
                state.error_msg = None;
                Some(msg)
            }
            Err(e) => {
                state.error_msg = Some(e.to_string());
                None
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        match export_reqif_bytes(&records, "Syssur SysML v2 Export", true) {
            Ok(bytes) => {
                if let Err(e) =
                    crate::io::trigger_browser_download_bytes("syssur-requirements.reqifz", &bytes)
                {
                    state.error_msg = Some(e);
                    None
                } else {
                    let msg = format!(
                        "Exported {} items to syssur-requirements.reqifz",
                        records.len()
                    );
                    state.status_msg = Some(msg.clone());
                    Some(msg)
                }
            }
            Err(e) => {
                state.error_msg = Some(e.to_string());
                None
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn run_reqif_import_native(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    state: &mut AlmModalState,
) -> Option<AlmUiAction> {
    let path = rfd::FileDialog::new()
        .add_filter("ReqIF", &["reqif", "reqifz", "xml"])
        .pick_file()?;
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            state.error_msg = Some(format!("Read error: {e}"));
            return None;
        }
    };
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("import.reqif");
    let mapping =
        state.config.connections[state.selected_conn].trackers[state.selected_tracker].clone();
    match import_reqif_bytes_to_action(&bytes, fname, files, graph, &mapping) {
        Ok(act) => {
            state.status_msg = Some(format!("Imported ReqIF from {}", path.display()));
            state.error_msg = None;
            Some(act)
        }
        Err(e) => {
            state.error_msg = Some(e);
            None
        }
    }
}

pub(crate) fn import_reqif_bytes_to_action(
    bytes: &[u8],
    filename: &str,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    mapping: &TrackerMapping,
) -> Result<AlmUiAction, String> {
    let remote: Vec<_> = parse_reqif_bytes(bytes, filename)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|r| r.kind == mapping.item_kind)
        .collect();
    let local = extract_local_alm_records(graph, mapping);
    let plan = compute_sync_plan(
        &local,
        &remote,
        SyncDirection::Pull,
        mapping,
        AlmProviderKind::ReqIf,
        "reqif",
    );
    let updates: Vec<AppliedItemUpdate> = plan
        .items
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
            SyncActionKind::PullUpdate | SyncActionKind::Conflict => match (&i.local, &i.remote) {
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
            _ => None,
        })
        .collect();
    let edits = plan_sysml_edits(files, graph, mapping, AlmProviderKind::ReqIf, &updates)
        .map_err(|e| e.to_string())?;
    Ok(AlmUiAction::ApplyTextEdits {
        edits,
        summary: format!("Import {} ReqIF items from {filename}", updates.len()),
    })
}

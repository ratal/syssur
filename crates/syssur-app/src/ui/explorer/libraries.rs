use super::ExplorerActions;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use egui::{RichText, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_cmd::SyssurCommand;
use syssur_lang::{parse_library_symbols, stdlib_catalog, LibraryCategory, LibrarySymbol};
use syssur_model::DefinitionGraph;

pub(super) struct LibraryTabOut {
    pub(super) select_target: Option<SelectedTarget>,
    pub(super) select_target_tab: Option<InspectorTab>,
    pub(super) unmount_lib: Option<String>,
    pub(super) mount_req_files: Option<Vec<(String, String)>>,
    pub(super) open_mount_modal: bool,
}

pub(super) struct LibrariesTabCtx<'a> {
    pub graph: &'a DefinitionGraph,
    pub active_file: &'a str,
    pub selected_target: &'a SelectedTarget,
    pub external_libraries: &'a BTreeMap<String, String>,
    pub palette: &'a ThemePalette,
    pub locale: Locale,
}

pub(super) fn render_libraries_tab(
    ui: &mut Ui,
    tab_ctx: &LibrariesTabCtx<'_>,
    lib_browser_search: &mut String,
    cached_lib_symbols: &mut BTreeMap<String, Vec<LibrarySymbol>>,
    actions: &mut ExplorerActions<'_>,
) -> LibraryTabOut {
    let LibrariesTabCtx {
        graph,
        active_file,
        selected_target,
        external_libraries,
        palette,
        locale,
    } = *tab_ctx;
    let mut out = LibraryTabOut {
        select_target: None,
        select_target_tab: None,
        unmount_lib: None,
        mount_req_files: None,
        open_mount_modal: false,
    };
    let catalog = stdlib_catalog();
    egui::CollapsingHeader::new(format!(
        "{} ({})",
        tr(locale, TextKey::StandardLibraries),
        catalog.len()
    ))
    .default_open(true)
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(lib_browser_search)
                    .desired_width(175.0)
                    .hint_text(tr(locale, TextKey::ExplorerSearchStdlibHint)),
            );
            if !lib_browser_search.is_empty()
                && ui.small_button("×").clicked()
            {
                lib_browser_search.clear();
            }
        });
        let lib_q = lib_browser_search.trim().to_ascii_lowercase();
        let default_pkg_target = graph
            .packages
            .values()
            .find(|p| p.span.file == active_file)
            .or_else(|| graph.packages.values().next())
            .map(|p| (p.name.clone(), p.span.file.clone()));

        for cat in [
            LibraryCategory::SyssurDomain,
            LibraryCategory::Systems,
            LibraryCategory::Domain,
            LibraryCategory::Kernel,
        ] {
            let entries: Vec<_> = catalog
                .iter()
                .filter(|e| e.category == cat)
                .filter(|e| {
                    lib_q.is_empty()
                        || e.package_name.to_ascii_lowercase().contains(&lib_q)
                        || e.rel_path.to_ascii_lowercase().contains(&lib_q)
                })
                .collect();
            if entries.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(format!(
                "{} ({})",
                cat.label(),
                entries.len()
            ))
            .id_salt(("stdlib_cat", cat))
            .default_open(!lib_q.is_empty())
            .show(ui, |ui| {
                for entry in entries {
                    let is_pkg_sel = matches!(
                        &selected_target,
                        SelectedTarget::LibraryItem { rel_path, symbol_name: None, .. }
                        if rel_path == &entry.rel_path
                    );
                    let resp = egui::CollapsingHeader::new(
                        RichText::new(&entry.package_name)
                            .strong()
                            .color(palette.info),
                    )
                    .id_salt(("stdlib_pkg", &entry.rel_path))
                    .default_open(false)
                    .show(ui, |ui| {
                        if let Some((ref pkg_name, ref pkg_file)) =
                            default_pkg_target
                        {
                            let import_tip = tr_args(
                                locale,
                                "explorer-insert-import-tip",
                                &[
                                    (
                                        "target",
                                        FluentValue::from(
                                            entry.package_name.as_str(),
                                        ),
                                    ),
                                    ("pkg", FluentValue::from(pkg_name.as_str())),
                                ],
                            );
                            if ui
                                .small_button(format!(
                                    "+ import {}::*",
                                    entry.package_name
                                ))
                                .on_hover_text(import_tip)
                                .clicked()
                            {
                                actions.pending_cmd =
                                    Some(SyssurCommand::AddPackageImport {
                                        file: pkg_file.clone(),
                                        package_name: pkg_name.clone(),
                                        target: format!(
                                            "{}::*",
                                            entry.package_name
                                        ),
                                        is_private: true,
                                    });
                            }
                        }
                        let symbols: &Vec<LibrarySymbol> = cached_lib_symbols
                            .entry(entry.rel_path.clone())
                            .or_insert_with(|| {
                                syssur_lang::stdlib_source(&entry.rel_path)
                                    .map(|src| {
                                        parse_library_symbols(
                                            &entry.rel_path,
                                            src,
                                            entry.category,
                                        )
                                    })
                                    .unwrap_or_default()
                            });
                        for sym in symbols
                            .iter()
                            .filter(|s| s.kind != "standard library package")
                            .take(80)
                        {
                            let sym_sel = matches!(
                                &selected_target,
                                SelectedTarget::LibraryItem { rel_path, symbol_name: Some(sn), .. }
                                if rel_path == &entry.rel_path && sn == &sym.name
                            );
                            if ui
                                .selectable_label(
                                    sym_sel,
                                    format!("{} {}", sym.kind, sym.name),
                                )
                                .clicked()
                            {
                                out.select_target =
                                    Some(SelectedTarget::LibraryItem {
                                        rel_path: entry.rel_path.clone(),
                                        package_name: entry
                                            .package_name
                                            .clone(),
                                        symbol_name: Some(sym.name.clone()),
                                        category: entry.category,
                                    });
                                out.select_target_tab = Some(InspectorTab::Details);
                            }
                        }
                    });
                    if (is_pkg_sel || resp.header_response.clicked())
                        && resp.header_response.clicked() {
                            out.select_target = Some(SelectedTarget::LibraryItem {
                                rel_path: entry.rel_path.clone(),
                                package_name: entry.package_name.clone(),
                                symbol_name: None,
                                category: entry.category,
                            });
                            out.select_target_tab = Some(InspectorTab::Details);
                        }
                }
            });
        }
    });

    ui.separator();
    egui::CollapsingHeader::new(format!(
        "{} ({})",
        tr(locale, TextKey::ExternalLibraries),
        external_libraries.len()
    ))
    .default_open(true)
    .show(ui, |ui| {
        if ui.button(tr(locale, TextKey::MountLibrary)).clicked() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let picked = crate::io::pick_library_files_native();
                if !picked.is_empty() {
                    out.mount_req_files = Some(picked);
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                out.open_mount_modal = true;
            }
        }
        for (lib_name, lib_src) in external_libraries {
            let pkg_name = std::path::Path::new(lib_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(lib_name)
                .to_string();
            ui.horizontal(|ui| {
                let sel = matches!(
                    selected_target,
                    SelectedTarget::LibraryItem { rel_path, .. } if rel_path == lib_name
                );
                if ui.selectable_label(sel, lib_name).clicked() {
                    out.select_target = Some(SelectedTarget::LibraryItem {
                        rel_path: lib_name.clone(),
                        package_name: pkg_name.clone(),
                        symbol_name: None,
                        category: LibraryCategory::External,
                    });
                    out.select_target_tab = Some(InspectorTab::Details);
                }
                if ui
                    .small_button(RichText::new("×").color(palette.danger))
                    .on_hover_text(tr(locale, TextKey::ExplorerUnmountLibTip))
                    .clicked()
                {
                    out.unmount_lib = Some(lib_name.clone());
                }
            });
            let symbols: &Vec<LibrarySymbol> = cached_lib_symbols
                .entry(lib_name.clone())
                .or_insert_with(|| {
                    parse_library_symbols(
                        lib_name,
                        lib_src,
                        LibraryCategory::External,
                    )
                });
            for sym in symbols.iter().take(12) {
                ui.label(
                    RichText::new(format!("  {} {}", sym.kind, sym.name))
                        .small()
                        .color(palette.text_muted),
                );
            }
        }
    });
    out
}

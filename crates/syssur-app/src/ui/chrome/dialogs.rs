use super::*;

impl SyssurApp {
    pub(crate) fn show_rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.modals.rename_dialog.take() else {
            return;
        };
        paint_modal_backdrop(ctx, self.settings.theme);
        let locale = self.settings.locale;
        let mut keep = true;
        let mut confirmed = false;

        egui::Window::new(tr(locale, TextKey::RenameTitle))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{} ->", dlg.old_name));
                let resp = ui.text_edit_singleline(&mut dlg.new_name);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirmed = true;
                }
                ui.horizontal(|ui| {
                    if ui.button(tr(locale, TextKey::Apply)).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr(locale, TextKey::Cancel)).clicked() {
                        keep = false;
                    }
                });
            });

        if confirmed {
            let trimmed = dlg.new_name.trim().to_string();
            if !trimmed.is_empty() && trimmed != dlg.old_name {
                self.execute_command(SyssurCommand::RenameElement {
                    file: dlg.file,
                    old_name: dlg.old_name,
                    new_name: trimmed,
                });
            }
        } else if keep {
            self.modals.rename_dialog = Some(dlg);
        }
    }

    pub(crate) fn show_split_package_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.modals.split_package_dialog.take() else {
            return;
        };
        paint_modal_backdrop(ctx, self.settings.theme);
        let locale = self.settings.locale;
        let mut keep = true;
        let mut confirmed = false;

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }

        egui::Window::new(tr(locale, TextKey::SplitPackageTitle))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                let subtitle = tr_args(
                    locale,
                    "split-pkg-subtitle",
                    &[
                        ("pkg", FluentValue::from(dlg.package_id.as_str())),
                        ("file", FluentValue::from(dlg.source_file.as_str())),
                    ],
                );
                ui.label(
                    RichText::new(subtitle)
                        .small()
                        .color(Color32::from_gray(185)),
                );
                ui.add_space(4.0);
                ui.label(tr(locale, TextKey::SplitPkgNewFile));
                ui.horizontal(|ui| {
                    let resp =
                        ui.add(TextEdit::singleline(&mut dlg.new_filename).desired_width(240.0));
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        confirmed = true;
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui.button(tr(locale, TextKey::SplitPkgBrowse)).clicked() {
                        let initial_dir = match &self.save_target {
                            Some(crate::io::SaveTarget::Folder(dir)) => Some(dir.clone()),
                            Some(crate::io::SaveTarget::SingleFile { path, .. }) => {
                                path.parent().map(std::path::Path::to_path_buf)
                            }
                            Some(crate::io::SaveTarget::FileMap(map)) => map
                                .values()
                                .next()
                                .and_then(|p| p.parent())
                                .map(std::path::Path::to_path_buf),
                            None => None,
                        };
                        let mut dialog = rfd::FileDialog::new()
                            .set_file_name(&dlg.new_filename)
                            .add_filter("SysML v2", &["sysml", "kerml"]);
                        if let Some(dir) =
                            initial_dir.as_ref().filter(|d| !d.as_os_str().is_empty())
                        {
                            dialog = dialog.set_directory(dir);
                        }
                        if let Some(picked) = dialog.save_file() {
                            dlg.custom_disk_path = Some(picked.clone());
                            if let Some(crate::io::SaveTarget::Folder(dir)) = &self.save_target {
                                if let Ok(rel) = picked.strip_prefix(dir) {
                                    dlg.new_filename = rel.to_string_lossy().replace('\\', "/");
                                } else if let Some(fname) =
                                    picked.file_name().and_then(|s| s.to_str())
                                {
                                    dlg.new_filename = fname.to_string();
                                }
                            } else if let Some(fname) = picked.file_name().and_then(|s| s.to_str())
                            {
                                dlg.new_filename = fname.to_string();
                            }
                            dlg.save_to_disk_now = true;
                        }
                    }
                });

                ui.add_space(4.0);
                if dlg.is_subpackage {
                    let add_imp_lbl = tr_args(
                        locale,
                        "split-pkg-add-import",
                        &[("pkg", FluentValue::from(dlg.package_name.as_str()))],
                    );
                    ui.checkbox(&mut dlg.add_import_in_parent, add_imp_lbl);
                }
                ui.checkbox(
                    &mut dlg.preserve_parent_imports,
                    tr(locale, TextKey::SplitPkgPreserveImports),
                );
                ui.checkbox(
                    &mut dlg.switch_to_new_file,
                    tr(locale, TextKey::SplitPkgSwitchFile),
                );
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ui.checkbox(
                        &mut dlg.save_to_disk_now,
                        tr(locale, TextKey::SplitPkgSaveDisk),
                    );
                    if let Some(dest) = &dlg.custom_disk_path {
                        let path_lbl = tr_args(
                            locale,
                            "split-pkg-disk-path",
                            &[("path", FluentValue::from(dest.display().to_string()))],
                        );
                        ui.label(
                            RichText::new(path_lbl)
                                .small()
                                .color(Color32::from_gray(170)),
                        );
                    } else if let Some(crate::io::SaveTarget::Folder(dir)) = &self.save_target {
                        let path_lbl = tr_args(
                            locale,
                            "split-pkg-disk-path",
                            &[(
                                "path",
                                FluentValue::from(
                                    dir.join(dlg.new_filename.trim()).display().to_string(),
                                ),
                            )],
                        );
                        ui.label(
                            RichText::new(path_lbl)
                                .small()
                                .color(Color32::from_gray(170)),
                        );
                    }
                }

                if let Some(err) = &dlg.error {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(err)
                            .small()
                            .color(Color32::from_rgb(245, 115, 115)),
                    );
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr(locale, TextKey::Apply)).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr(locale, TextKey::Cancel)).clicked() {
                        keep = false;
                    }
                });
            });

        if confirmed {
            let options = SplitPackageOptions {
                add_import_in_parent: dlg.add_import_in_parent,
                preserve_parent_imports: dlg.preserve_parent_imports,
            };
            match self.extract_package_to_new_file(
                &dlg.package_id,
                &dlg.new_filename,
                options,
                dlg.switch_to_new_file,
                dlg.save_to_disk_now,
                dlg.custom_disk_path.clone(),
            ) {
                Ok(()) => {}
                Err(err) => {
                    dlg.error = Some(err);
                    self.modals.split_package_dialog = Some(dlg);
                }
            }
        } else if keep {
            self.modals.split_package_dialog = Some(dlg);
        }
    }
}

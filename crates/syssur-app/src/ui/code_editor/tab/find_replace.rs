use super::super::highlight::{find_code_matches, CodeMatch};
use super::super::workspace_search::{
    matched_read_only_files, WorkspaceMatch, WorkspaceReplaceConfirmation, WorkspaceReplaceTarget,
};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorAction, InspectorDraft};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeSet;
use std::sync::Arc;
use syssur_collab::ProjectCollab;

pub(super) struct FindReplaceContext<'a> {
    pub(super) collab: &'a ProjectCollab,
    pub(super) active_file: &'a str,
    pub(super) active_text: Option<&'a str>,
    pub(super) is_library_source: bool,
    pub(super) read_only_files: &'a BTreeSet<String>,
    pub(super) locale: Locale,
}

pub(super) struct FindReplaceOutput {
    pub(super) matches: Vec<CodeMatch>,
    pub(super) active_match_index: Option<usize>,
    pub(super) action: Option<InspectorAction>,
}

pub(super) fn show(
    ui: &mut Ui,
    draft: &mut InspectorDraft,
    context: FindReplaceContext<'_>,
) -> FindReplaceOutput {
    if ui.input_mut(|i| {
        i.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::F,
        ))
    }) {
        draft.code_search_focus_req = true;
    }

    let f3_previous = ui.input_mut(|i| {
        i.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::SHIFT,
            egui::Key::F3,
        ))
    });
    let f3_next = !f3_previous
        && ui.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::NONE,
                egui::Key::F3,
            ))
        });
    let mut navigation = if f3_previous {
        Some(-1)
    } else if f3_next {
        Some(1)
    } else {
        None
    };
    let mut search_changed = false;
    let mut action = None;

    ui.horizontal_wrapped(|ui| {
        let search_id = ui.make_persistent_id("code_search_input");
        let search_response = ui.add(
            TextEdit::singleline(&mut draft.code_search)
                .id(search_id)
                .hint_text(if context.is_library_source {
                    tr(context.locale, TextKey::EditorSearchHint)
                } else {
                    tr(context.locale, TextKey::EditorWorkspaceSearchHint)
                })
                .desired_width(190.0),
        );
        if draft.code_search_focus_req {
            search_response.request_focus();
            draft.code_search_focus_req = false;
        }
        if search_response.changed() {
            search_changed = true;
            draft.code_editor.replacement_confirmation = None;
        }
        if search_response.has_focus() {
            let (enter, shift, escape) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.modifiers.shift,
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if escape {
                draft.code_search.clear();
                draft.code_search_index = 0;
                draft.code_search_scroll_pending = false;
                draft.code_editor.replacement_confirmation = None;
                search_changed = true;
            } else if enter {
                navigation = Some(if shift { -1 } else { 1 });
                search_response.request_focus();
            }
        }

        if ui
            .selectable_label(draft.code_search_case_sensitive, "Aa")
            .on_hover_text(tr(context.locale, TextKey::EditorMatchCase))
            .clicked()
        {
            draft.code_search_case_sensitive = !draft.code_search_case_sensitive;
            draft.code_editor.replacement_confirmation = None;
            search_changed = true;
        }

        let has_known_matches = !draft.code_editor.workspace_search_matches().is_empty()
            || context.is_library_source && !draft.code_search.is_empty();
        if ui
            .add_enabled(has_known_matches, egui::Button::new("▲").small())
            .on_hover_text(tr(context.locale, TextKey::EditorPrevMatch))
            .clicked()
        {
            navigation = Some(-1);
        }
        if ui
            .add_enabled(has_known_matches, egui::Button::new("▼").small())
            .on_hover_text(tr(context.locale, TextKey::EditorNextMatch))
            .clicked()
        {
            navigation = Some(1);
        }

        if !draft.code_search.is_empty()
            && ui
                .small_button("✕")
                .on_hover_text(tr(context.locale, TextKey::EditorClearSearch))
                .clicked()
        {
            draft.code_search.clear();
            draft.code_search_index = 0;
            draft.code_search_scroll_pending = false;
            draft.code_editor.replacement_confirmation = None;
            search_changed = true;
        }
    });

    let workspace_matches = refresh_matches(draft, context.collab, &context);
    if workspace_matches.is_empty() {
        draft.code_search_index = 0;
        draft.code_search_scroll_pending = false;
    } else if search_changed {
        draft.code_search_index = preferred_initial_match(&workspace_matches, context.active_file);
    } else if navigation.is_some() {
        let current = draft.code_search_index.min(workspace_matches.len() - 1);
        let delta = navigation.unwrap_or(0);
        draft.code_search_index = (current as isize + delta as isize)
            .rem_euclid(workspace_matches.len() as isize)
            as usize;
    } else {
        draft.code_search_index = draft
            .code_search_index
            .min(workspace_matches.len().saturating_sub(1));
    }

    let should_activate =
        search_changed || navigation.is_some() || draft.code_search_scroll_pending;
    if should_activate {
        activate_current_match(draft, &workspace_matches, context.active_file, &mut action);
    }

    let current_match = workspace_matches.get(draft.code_search_index);
    let current_index = current_match.map_or(0, |_| draft.code_search_index);
    if !draft.code_search.is_empty() {
        let count_label = if let Some(current) = current_match {
            format!(
                "{}/{} ({}:L{})",
                current_index + 1,
                workspace_matches.len(),
                current.file,
                current.code.line
            )
        } else {
            "0/0".to_string()
        };
        ui.label(
            RichText::new(count_label)
                .small()
                .color(if current_match.is_some() {
                    Color32::from_rgb(130, 205, 245)
                } else {
                    Color32::from_rgb(245, 115, 115)
                }),
        );
    }

    let blocked_files = matched_read_only_files(&workspace_matches, context.read_only_files);
    if !context.is_library_source {
        let mut replace_field_changed = false;
        ui.horizontal_wrapped(|ui| {
            let response = ui.add(
                TextEdit::singleline(&mut draft.code_editor.replacement_text)
                    .id(ui.make_persistent_id("workspace_replace_input"))
                    .hint_text(tr(context.locale, TextKey::EditorReplaceHint))
                    .desired_width(190.0),
            );
            replace_field_changed = response.changed();

            let selected_is_read_only =
                current_match.is_some_and(|result| context.read_only_files.contains(&result.file));
            let replace_response = ui.add_enabled(
                current_match.is_some() && !selected_is_read_only,
                egui::Button::new(tr(context.locale, TextKey::EditorReplaceCurrent)),
            );
            if selected_is_read_only {
                replace_response.clone().on_hover_text(tr_args(
                    context.locale,
                    "editor-replace-read-only",
                    &[(
                        "files",
                        FluentValue::from(current_match.unwrap().file.as_str()),
                    )],
                ));
            }
            if replace_response.clicked() {
                if let Some(selected) = current_match {
                    draft.code_editor.replacement_confirmation = None;
                    action = Some(InspectorAction::ReplaceWorkspaceText {
                        query: draft.code_search.clone(),
                        replacement: draft.code_editor.replacement_text.clone(),
                        case_sensitive: draft.code_search_case_sensitive,
                        target: WorkspaceReplaceTarget::Selected(selected.clone()),
                    });
                }
            }

            let replace_all_response = ui.add_enabled(
                !workspace_matches.is_empty() && blocked_files.is_empty(),
                egui::Button::new(tr(context.locale, TextKey::EditorReplaceAll)),
            );
            if !blocked_files.is_empty() {
                replace_all_response
                    .clone()
                    .on_hover_text(read_only_message(context.locale, &blocked_files));
            }
            if replace_all_response.clicked() {
                draft.code_editor.replacement_confirmation =
                    Some(WorkspaceReplaceConfirmation::new(
                        &draft.code_search,
                        &draft.code_editor.replacement_text,
                        draft.code_search_case_sensitive,
                        draft.code_editor.workspace_search_versions(),
                        &workspace_matches,
                        context.read_only_files,
                    ));
            }
        });
        if replace_field_changed {
            draft.code_editor.replacement_confirmation = None;
        }

        if !blocked_files.is_empty() {
            ui.label(
                RichText::new(read_only_message(context.locale, &blocked_files))
                    .small()
                    .color(Color32::from_rgb(240, 175, 75)),
            );
        }
    }

    if let Some(confirmation) = draft.code_editor.replacement_confirmation.as_ref() {
        let current = confirmation.is_current(
            &draft.code_search,
            &draft.code_editor.replacement_text,
            draft.code_search_case_sensitive,
            draft.code_editor.workspace_search_versions(),
            &blocked_files,
        );
        if !current {
            draft.code_editor.replacement_confirmation = None;
        }
    }
    show_replace_confirmation(ui, draft, context.locale, &mut action);
    ui.separator();

    let selected_match = workspace_matches.get(draft.code_search_index);
    let matches: Vec<CodeMatch> = workspace_matches
        .iter()
        .filter(|result| result.file == context.active_file)
        .map(|result| result.code.clone())
        .collect();
    let active_match_index = selected_match
        .filter(|selected| selected.file == context.active_file)
        .and_then(|selected| matches.iter().position(|code| code == &selected.code));

    FindReplaceOutput {
        matches,
        active_match_index,
        action,
    }
}

fn refresh_matches(
    draft: &mut InspectorDraft,
    collab: &ProjectCollab,
    context: &FindReplaceContext<'_>,
) -> Arc<[WorkspaceMatch]> {
    if context.is_library_source {
        Arc::from(
            context
                .active_text
                .map(|text| {
                    find_code_matches(text, &draft.code_search, draft.code_search_case_sensitive)
                        .into_iter()
                        .map(|code| WorkspaceMatch {
                            file: context.active_file.to_string(),
                            code,
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )
    } else {
        draft.code_editor.refresh_workspace_search(
            collab,
            &draft.code_search,
            draft.code_search_case_sensitive,
        );
        draft.code_editor.workspace_search_snapshot()
    }
}

fn preferred_initial_match(matches: &[WorkspaceMatch], active_file: &str) -> usize {
    matches
        .iter()
        .position(|workspace_match| workspace_match.file == active_file)
        .unwrap_or(0)
}

fn activate_current_match(
    draft: &mut InspectorDraft,
    matches: &[WorkspaceMatch],
    active_file: &str,
    action: &mut Option<InspectorAction>,
) {
    let Some(current) = matches.get(draft.code_search_index) else {
        draft.code_search_scroll_pending = false;
        return;
    };
    if current.file == active_file {
        draft.code_search_scroll_pending = true;
        return;
    }

    draft.code_search_scroll_pending = false;
    draft.code_editor.promote_recent_file(&current.file);
    draft.code_editor.pending_jump = Some((
        current.file.clone(),
        current.code.byte_start,
        current.code.byte_end,
    ));
    *action = Some(InspectorAction::SelectFile(current.file.clone()));
}

fn read_only_message(locale: Locale, files: &[String]) -> String {
    tr_args(
        locale,
        "editor-replace-read-only",
        &[("files", FluentValue::from(files.join(", ")))],
    )
}

fn show_replace_confirmation(
    ui: &Ui,
    draft: &mut InspectorDraft,
    locale: Locale,
    action: &mut Option<InspectorAction>,
) {
    let Some(confirmation) = draft.code_editor.replacement_confirmation.clone() else {
        return;
    };
    let mut cancel = false;
    let mut confirm = false;
    let occurrences: usize = confirmation.file_counts.iter().map(|item| item.count).sum();
    egui::Window::new(tr(locale, TextKey::EditorReplacePreviewTitle))
        .id(egui::Id::unique("syssur_workspace_replace_confirmation"))
        .collapsible(false)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label(tr_args(
                locale,
                "editor-replace-preview-summary",
                &[
                    ("occurrences", FluentValue::from(occurrences)),
                    ("files", FluentValue::from(confirmation.file_counts.len())),
                ],
            ));
            ui.label(
                RichText::new(tr(locale, TextKey::EditorReplaceWarning))
                    .small()
                    .color(Color32::from_rgb(240, 175, 75)),
            );
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for item in &confirmation.file_counts {
                    ui.horizontal(|ui| {
                        ui.label(&item.file);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(item.count.to_string())
                        });
                    });
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                cancel = ui
                    .button(tr(locale, TextKey::EditorReplaceCancel))
                    .clicked();
                confirm = ui
                    .button(tr(locale, TextKey::EditorReplaceConfirm))
                    .clicked();
            });
        });

    if cancel {
        draft.code_editor.replacement_confirmation = None;
    } else if confirm {
        draft.code_editor.replacement_confirmation = None;
        *action = Some(InspectorAction::ReplaceWorkspaceText {
            query: confirmation.query,
            replacement: confirmation.replacement,
            case_sensitive: confirmation.case_sensitive,
            target: WorkspaceReplaceTarget::All {
                expected_versions: confirmation.versions,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::inspector::InspectorAction;

    fn workspace_match(file: &str, start: usize, line: usize) -> WorkspaceMatch {
        WorkspaceMatch {
            file: file.to_string(),
            code: CodeMatch {
                byte_start: start,
                byte_end: start + 3,
                char_start: start,
                char_end: start + 3,
                line,
            },
        }
    }

    #[test]
    fn initial_search_prefers_the_active_file() {
        let matches = vec![
            workspace_match("a.sysml", 2, 1),
            workspace_match("b.sysml", 5, 2),
            workspace_match("b.sysml", 12, 3),
        ];

        assert_eq!(preferred_initial_match(&matches, "b.sysml"), 1);
        assert_eq!(preferred_initial_match(&matches, "missing.sysml"), 0);
    }

    #[test]
    fn cross_file_navigation_prepares_file_switch_and_selection() {
        let matches = vec![
            workspace_match("a.sysml", 2, 1),
            workspace_match("b.sysml", 14, 2),
        ];
        let mut draft = InspectorDraft::default();
        draft.code_search_index = 1;
        let mut action = None;

        activate_current_match(&mut draft, &matches, "a.sysml", &mut action);

        assert!(matches!(action, Some(InspectorAction::SelectFile(ref file)) if file == "b.sysml"));
        assert_eq!(
            draft.code_editor.pending_jump,
            Some(("b.sysml".to_string(), 14, 17))
        );
        assert!(!draft.code_search_scroll_pending);
    }

    #[test]
    fn workspace_find_replace_and_preview_render_without_panic() {
        let mut collab = ProjectCollab::default();
        collab
            .open_file("a.sysml", "package A {\n    part def OldPart;\n}\n")
            .unwrap();
        collab
            .open_file(
                "nested/b.sysml",
                "package B {\n    part oldPart : OldPart;\n}\n",
            )
            .unwrap();
        let mut draft = InspectorDraft::default();
        draft.code_search = "OldPart".to_string();
        draft.code_editor.replacement_text = "NewPart".to_string();
        let read_only_files = BTreeSet::new();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 720.0),
            )),
            ..Default::default()
        };

        let mut first_output = ctx.run_ui(raw_input.clone(), |ui| {
            let result = show(
                ui,
                &mut draft,
                FindReplaceContext {
                    collab: &collab,
                    active_file: "a.sysml",
                    active_text: Some("package A {\n    part def OldPart;\n}\n"),
                    is_library_source: false,
                    read_only_files: &read_only_files,
                    locale: Locale::En,
                },
            );
            assert_eq!(result.matches.len(), 1);
            assert_eq!(result.active_match_index, Some(0));
        });
        first_output.textures_delta.clear();

        let matches = draft.code_editor.workspace_search_matches().to_vec();
        draft.code_editor.replacement_confirmation = Some(WorkspaceReplaceConfirmation::new(
            &draft.code_search,
            &draft.code_editor.replacement_text,
            draft.code_search_case_sensitive,
            draft.code_editor.workspace_search_versions(),
            &matches,
            &read_only_files,
        ));
        let mut preview_output = ctx.run_ui(raw_input, |ui| {
            let _ = show(
                ui,
                &mut draft,
                FindReplaceContext {
                    collab: &collab,
                    active_file: "a.sysml",
                    active_text: Some("package A {\n    part def OldPart;\n}\n"),
                    is_library_source: false,
                    read_only_files: &read_only_files,
                    locale: Locale::En,
                },
            );
        });
        preview_output.textures_delta.clear();
        assert!(draft.code_editor.replacement_confirmation.is_some());
    }
}

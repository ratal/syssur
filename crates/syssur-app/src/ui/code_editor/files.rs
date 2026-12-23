use crate::i18n::{tr, Locale, TextKey};
use crate::ui::inspector::InspectorDraft;
use egui::{ScrollArea, TextEdit, Ui};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn fuzzy_file_score(path: &str, query: &str) -> Option<i32> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Some(0);
    }
    let path_lower = path.to_ascii_lowercase();
    let file_lower = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_ascii_lowercase();
    if file_lower == query {
        return Some(1200);
    }
    if file_lower.starts_with(&query) {
        return Some(1000);
    }
    if let Some(index) = file_lower.find(&query) {
        return Some(800 - index.min(200) as i32);
    }
    if let Some(index) = path_lower.find(&query) {
        return Some(600 - index.min(200) as i32);
    }
    let mut chars = query.chars().filter(|ch| !ch.is_whitespace());
    let Some(mut expected) = chars.next() else {
        return Some(0);
    };
    let mut matched = 0;
    for ch in path_lower.chars() {
        if ch == expected {
            matched += 1;
            match chars.next() {
                Some(next) => expected = next,
                None => return Some(200 + matched),
            }
        }
    }
    None
}

pub(super) fn duplicate_file_labels(files: &[String]) -> BTreeMap<String, String> {
    let mut names = BTreeMap::<String, Vec<String>>::new();
    for file in files {
        let name = Path::new(file)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(file)
            .to_string();
        names.entry(name).or_default().push(file.clone());
    }
    let mut labels = BTreeMap::new();
    for (name, paths) in names {
        let duplicate = paths.len() > 1;
        for path in paths {
            let parent = Path::new(&path)
                .parent()
                .and_then(|parent| parent.to_str())
                .filter(|parent| !parent.is_empty() && *parent != ".");
            let label = if !duplicate || parent.is_none() {
                name.clone()
            } else {
                format!("{}/{}", parent.unwrap_or(""), name)
            };
            labels.insert(path, label);
        }
    }
    labels
}

pub(super) fn file_tab_width(label: &str) -> f32 {
    (label.chars().count() as f32 * 7.0 + 28.0).clamp(68.0, 170.0)
}

pub(super) fn adaptive_file_tabs(
    recent_files: &[String],
    active_file: &str,
    labels: &BTreeMap<String, String>,
    available_width: f32,
) -> (Vec<String>, Vec<String>) {
    let mut ordered = Vec::new();
    if !active_file.is_empty() && labels.contains_key(active_file) {
        ordered.push(active_file.to_string());
    }
    for file in recent_files {
        if file != active_file && labels.contains_key(file) && !ordered.contains(file) {
            ordered.push(file.clone());
        }
    }
    let mut visible = Vec::new();
    let mut hidden = Vec::new();
    let reserved = 120.0;
    let mut used = reserved;
    for file in ordered {
        let width = labels
            .get(&file)
            .map(|label| file_tab_width(label))
            .unwrap_or(90.0);
        if visible.is_empty() || used + width + 4.0 <= available_width {
            visible.push(file);
            used += width + 4.0;
        } else {
            hidden.push(file);
        }
    }
    (visible, hidden)
}

pub(super) fn quick_open_files(
    files: &[String],
    recent_files: &[String],
    query: &str,
) -> Vec<(String, i32)> {
    let mut recent_rank: BTreeMap<&str, i32> = BTreeMap::new();
    for (index, file) in recent_files.iter().enumerate() {
        recent_rank.insert(file, -(index as i32));
    }
    let mut results: Vec<_> = files
        .iter()
        .filter_map(|file| {
            fuzzy_file_score(file, query).map(|score| {
                let rank = score * 10 + recent_rank.get(file.as_str()).copied().unwrap_or(-10000);
                (file.clone(), rank)
            })
        })
        .collect();
    results.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    results
}

pub(super) fn show_quick_open(
    ui: &mut Ui,
    draft: &mut InspectorDraft,
    files: &[String],
    locale: Locale,
) -> Option<String> {
    if ui.input_mut(|input| {
        input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::P,
        ))
    }) {
        draft.code_editor.quick_open = true;
        draft.code_editor.quick_open_query.clear();
        draft.code_editor.quick_open_selected = 0;
        draft.code_editor.quick_open_focus_requests = 2;
    }
    if !draft.code_editor.quick_open {
        return None;
    }

    let results = quick_open_files(
        files,
        &draft.code_editor.recent_files,
        &draft.code_editor.quick_open_query,
    );
    if results.is_empty() {
        draft.code_editor.quick_open_selected = 0;
    } else {
        draft.code_editor.quick_open_selected = draft
            .code_editor
            .quick_open_selected
            .min(results.len().saturating_sub(1));
    }
    let escape = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if escape {
        draft.code_editor.quick_open = false;
        return None;
    }
    let key_move = ui.input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
            Some(1_i32)
        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            Some(-1_i32)
        } else {
            None
        }
    });
    if let Some(delta) = key_move {
        if !results.is_empty() {
            let len = results.len() as i32;
            draft.code_editor.quick_open_selected =
                (draft.code_editor.quick_open_selected as i32 + delta).rem_euclid(len) as usize;
        }
    }
    let enter = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if enter {
        if let Some((file, _)) = results.get(draft.code_editor.quick_open_selected) {
            let file = file.clone();
            draft.code_editor.quick_open = false;
            draft.code_editor.promote_recent_file(&file);
            return Some(file);
        }
    }

    let mut chosen = None;
    let screen = ui.ctx().viewport_rect();
    let width = (screen.width() - 32.0).clamp(320.0, 620.0);
    let labels = duplicate_file_labels(files);
    egui::Area::new(egui::Id::unique("syssur_file_quick_open"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(
            screen.center().x - width * 0.5,
            screen.top() + 70.0,
        ))
        .default_size(egui::vec2(width, 360.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::window(ui.style())
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(width);
                    let response = ui.add(
                        TextEdit::singleline(&mut draft.code_editor.quick_open_query)
                            .id(egui::Id::unique("syssur_file_quick_open_input"))
                            .desired_width(width)
                            .hint_text(tr(locale, TextKey::EditorQuickOpenHint)),
                    );
                    if draft.code_editor.quick_open_focus_requests > 0 {
                        response.request_focus();
                        draft.code_editor.quick_open_focus_requests -= 1;
                        ui.ctx().request_repaint();
                    }
                    if response.changed() {
                        draft.code_editor.quick_open_selected = 0;
                    }
                    ui.separator();
                    if results.is_empty() {
                        ui.label(tr(locale, TextKey::EditorNoFilesFound));
                    } else {
                        ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            for (index, (file, _)) in results.iter().enumerate() {
                                let selected = index == draft.code_editor.quick_open_selected;
                                let response = ui.add_sized(
                                    [width, 27.0],
                                    egui::Button::new(
                                        labels.get(file).cloned().unwrap_or_else(|| file.clone()),
                                    )
                                    .frame(false)
                                    .selected(selected),
                                );
                                if selected {
                                    response.scroll_to_me(Some(egui::Align::Center));
                                }
                                if response.clicked() {
                                    chosen = Some(file.clone());
                                }
                            }
                        });
                    }
                });
        });
    if let Some(ref file) = chosen {
        draft.code_editor.quick_open = false;
        draft.code_editor.promote_recent_file(file);
    }
    chosen
}

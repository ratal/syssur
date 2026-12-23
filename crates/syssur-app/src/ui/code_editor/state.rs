use super::sticky_scroll::StickyScope;
use std::collections::BTreeSet;
use syssur_lang::completion::CompletionItem;
use syssur_lang::highlight::HighlightSpan;

#[derive(Clone, Debug, Default)]
pub struct CodeEditorState {
    pub cached_file: String,
    pub cached_hash: u64,
    pub cached_spans: Vec<HighlightSpan>,
    pub cached_sticky_file: String,
    pub cached_sticky_hash: u64,
    pub cached_sticky_scopes: Vec<StickyScope>,
    pub pending_jump: Option<(String, usize, usize)>,
    pub ac_open: bool,
    pub ac_selected: usize,
    pub ac_items: Vec<CompletionItem>,
    pub ac_replace_start: usize,
    pub ac_replace_end: usize,
    pub ac_dismissed_cursor: Option<usize>,
    pub ac_last_cursor_byte: Option<usize>,
    pub last_seen_len: usize,
    pub recent_files: Vec<String>,
    pub quick_open: bool,
    pub quick_open_query: String,
    pub quick_open_selected: usize,
    pub quick_open_focus_requests: u8,
}

impl CodeEditorState {
    pub(super) fn reconcile_recent_files(&mut self, files: &[String], active_file: &str) {
        let available: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        self.recent_files
            .retain(|file| available.contains(file.as_str()));
        for file in files {
            if !self.recent_files.contains(file) {
                self.recent_files.push(file.clone());
            }
        }
        self.promote_recent_file(active_file);
    }

    pub(crate) fn promote_recent_file(&mut self, file: &str) {
        if file.is_empty() {
            return;
        }
        self.recent_files.retain(|candidate| candidate != file);
        self.recent_files.insert(0, file.to_string());
    }
}

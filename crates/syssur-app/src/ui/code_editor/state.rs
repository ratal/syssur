use super::folding::FoldKey;
use super::sticky_scroll::StickyScope;
use super::workspace_search::{WorkspaceMatch, WorkspaceReplaceConfirmation, WorkspaceSearchCache};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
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
    pub(super) folded_hashes: BTreeMap<String, u64>,
    pub(super) folded_scopes: BTreeMap<String, BTreeSet<FoldKey>>,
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
    pub(super) replacement_text: String,
    pub(super) replacement_confirmation: Option<WorkspaceReplaceConfirmation>,
    pub(super) workspace_search: WorkspaceSearchCache,
}

impl CodeEditorState {
    pub(super) fn reconcile_folds(
        &mut self,
        file: &str,
        hash: u64,
        scopes: &[StickyScope],
    ) -> bool {
        let hash_changed = self.folded_hashes.insert(file.to_string(), hash) != Some(hash);
        let valid: BTreeSet<FoldKey> = scopes.iter().map(FoldKey::from_scope).collect();
        let folded = self.folded_scopes.entry(file.to_string()).or_default();
        let before = folded.clone();
        if hash_changed {
            folded.clear();
        } else {
            folded.retain(|key| valid.contains(key));
        }
        before != *folded
    }

    pub(super) fn folded_keys(&self, file: &str) -> BTreeSet<FoldKey> {
        self.folded_scopes.get(file).cloned().unwrap_or_default()
    }

    pub(super) fn toggle_fold(&mut self, file: &str, key: FoldKey) {
        let folded = self.folded_scopes.entry(file.to_string()).or_default();
        if !folded.insert(key) {
            folded.remove(&key);
        }
    }

    pub(super) fn expand_folds_containing_line(
        &mut self,
        file: &str,
        scopes: &[StickyScope],
        line: usize,
    ) -> bool {
        let Some(folded) = self.folded_scopes.get_mut(file) else {
            return false;
        };
        let old_len = folded.len();
        folded.retain(|key| {
            !scopes.iter().any(|scope| {
                FoldKey::from_scope(scope) == *key
                    && line >= scope.header_line
                    && line <= scope.close_line
            })
        });
        old_len != folded.len()
    }

    pub(super) fn clear_folds(&mut self, file: &str) {
        self.folded_scopes.remove(file);
    }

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

    pub(super) fn refresh_workspace_search(
        &mut self,
        collab: &syssur_collab::ProjectCollab,
        query: &str,
        case_sensitive: bool,
    ) {
        self.workspace_search.refresh(collab, query, case_sensitive);
    }

    pub(super) fn workspace_search_matches(&self) -> &[WorkspaceMatch] {
        self.workspace_search.matches()
    }

    pub(super) fn workspace_search_snapshot(&self) -> Arc<[WorkspaceMatch]> {
        self.workspace_search.snapshot()
    }

    pub(super) fn workspace_search_versions(&self) -> &BTreeMap<String, Vec<u8>> {
        self.workspace_search.versions()
    }

    pub(crate) fn invalidate_workspace_search(&mut self) {
        self.workspace_search.invalidate();
        self.replacement_confirmation = None;
    }
}

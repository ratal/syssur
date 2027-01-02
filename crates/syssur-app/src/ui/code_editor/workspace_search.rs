use super::highlight::{find_code_matches, CodeMatch};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use syssur_cmd::FileTextDelta;
use syssur_collab::ProjectCollab;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceMatch {
    pub(crate) file: String,
    pub(crate) code: CodeMatch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceFileMatchCount {
    pub(crate) file: String,
    pub(crate) count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkspaceSearchCache {
    initialized: bool,
    query: String,
    case_sensitive: bool,
    versions: BTreeMap<String, Vec<u8>>,
    matches: Arc<[WorkspaceMatch]>,
}

impl WorkspaceSearchCache {
    pub(crate) fn refresh(&mut self, collab: &ProjectCollab, query: &str, case_sensitive: bool) {
        let versions = collab.encode_versions();
        if self.initialized
            && self.query == query
            && self.case_sensitive == case_sensitive
            && self.versions == versions
        {
            return;
        }

        self.initialized = true;
        self.query = query.to_string();
        self.case_sensitive = case_sensitive;
        self.versions = versions;
        self.matches = if query.is_empty() {
            Arc::default()
        } else {
            Arc::from(find_workspace_matches(
                &collab.snapshot_texts(),
                query,
                case_sensitive,
            ))
        };
    }

    pub(crate) fn matches(&self) -> &[WorkspaceMatch] {
        &self.matches
    }

    pub(crate) fn snapshot(&self) -> Arc<[WorkspaceMatch]> {
        Arc::clone(&self.matches)
    }

    pub(crate) fn versions(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.versions
    }

    pub(crate) fn invalidate(&mut self) {
        self.initialized = false;
        self.matches = Arc::default();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceReplaceConfirmation {
    pub(crate) query: String,
    pub(crate) replacement: String,
    pub(crate) case_sensitive: bool,
    pub(crate) versions: BTreeMap<String, Vec<u8>>,
    pub(crate) file_counts: Vec<WorkspaceFileMatchCount>,
    pub(crate) read_only_files: Vec<String>,
}

impl WorkspaceReplaceConfirmation {
    pub(crate) fn new(
        query: &str,
        replacement: &str,
        case_sensitive: bool,
        versions: &BTreeMap<String, Vec<u8>>,
        matches: &[WorkspaceMatch],
        read_only_files: &BTreeSet<String>,
    ) -> Self {
        let file_counts = workspace_file_match_counts(matches);
        let mut blocked: Vec<String> = file_counts
            .iter()
            .filter(|item| read_only_files.contains(&item.file))
            .map(|item| item.file.clone())
            .collect();
        blocked.sort();
        Self {
            query: query.to_string(),
            replacement: replacement.to_string(),
            case_sensitive,
            versions: versions.clone(),
            file_counts,
            read_only_files: blocked,
        }
    }

    pub(crate) fn is_current(
        &self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
        versions: &BTreeMap<String, Vec<u8>>,
        read_only_files: &[String],
    ) -> bool {
        self.query == query
            && self.replacement == replacement
            && self.case_sensitive == case_sensitive
            && self.versions == *versions
            && self.read_only_files == read_only_files
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkspaceReplaceTarget {
    Selected(WorkspaceMatch),
    All {
        expected_versions: BTreeMap<String, Vec<u8>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceReplacePlan {
    pub(crate) deltas: Vec<FileTextDelta>,
    pub(crate) occurrence_count: usize,
}

impl WorkspaceReplacePlan {
    pub(crate) fn file_count(&self) -> usize {
        self.deltas.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum WorkspaceReplaceError {
    #[error("the workspace search is empty")]
    EmptyQuery,
    #[error("the workspace search has no matches")]
    NoMatches,
    #[error("the workspace changed after replacement was previewed")]
    WorkspaceChanged,
    #[error("the selected occurrence in '{file}' is stale")]
    StaleSelectedMatch { file: String },
    #[error("the replacement would not change the workspace")]
    NoChange,
    #[error("matched read-only files block replacement: {0:?}")]
    ReadOnlyFiles(Vec<String>),
}

pub(crate) fn find_workspace_matches(
    texts: &BTreeMap<String, String>,
    query: &str,
    case_sensitive: bool,
) -> Vec<WorkspaceMatch> {
    if query.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    for (file, text) in texts {
        for code in find_code_matches(text, query, case_sensitive) {
            matches.push(WorkspaceMatch {
                file: file.clone(),
                code,
            });
        }
    }
    matches
}

pub(crate) fn workspace_file_match_counts(
    matches: &[WorkspaceMatch],
) -> Vec<WorkspaceFileMatchCount> {
    let mut counts = BTreeMap::<String, usize>::new();
    for workspace_match in matches {
        *counts.entry(workspace_match.file.clone()).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(file, count)| WorkspaceFileMatchCount { file, count })
        .collect()
}

pub(crate) fn matched_read_only_files(
    matches: &[WorkspaceMatch],
    read_only_files: &BTreeSet<String>,
) -> Vec<String> {
    workspace_file_match_counts(matches)
        .into_iter()
        .filter(|item| read_only_files.contains(&item.file))
        .map(|item| item.file)
        .collect()
}

pub(crate) fn plan_workspace_replacement(
    texts: &BTreeMap<String, String>,
    actual_versions: &BTreeMap<String, Vec<u8>>,
    read_only_files: &BTreeSet<String>,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    target: &WorkspaceReplaceTarget,
) -> Result<WorkspaceReplacePlan, WorkspaceReplaceError> {
    if query.is_empty() {
        return Err(WorkspaceReplaceError::EmptyQuery);
    }

    let matches = match target {
        WorkspaceReplaceTarget::Selected(selected) => {
            let Some(text) = texts.get(&selected.file) else {
                return Err(WorkspaceReplaceError::StaleSelectedMatch {
                    file: selected.file.clone(),
                });
            };
            let current_matches = find_code_matches(text, query, case_sensitive);
            if !current_matches.contains(&selected.code) {
                return Err(WorkspaceReplaceError::StaleSelectedMatch {
                    file: selected.file.clone(),
                });
            }
            vec![selected.clone()]
        }
        WorkspaceReplaceTarget::All { expected_versions } => {
            if expected_versions != actual_versions {
                return Err(WorkspaceReplaceError::WorkspaceChanged);
            }
            let matches = find_workspace_matches(texts, query, case_sensitive);
            if matches.is_empty() {
                return Err(WorkspaceReplaceError::NoMatches);
            }
            matches
        }
    };

    let blocked_files = matched_read_only_files(&matches, read_only_files);
    if !blocked_files.is_empty() {
        return Err(WorkspaceReplaceError::ReadOnlyFiles(blocked_files));
    }

    let mut matches_by_file = BTreeMap::<String, Vec<WorkspaceMatch>>::new();
    for workspace_match in matches {
        matches_by_file
            .entry(workspace_match.file.clone())
            .or_default()
            .push(workspace_match);
    }

    let occurrence_count: usize = matches_by_file
        .values()
        .map(|file_matches| file_matches.len())
        .sum();
    let mut deltas = Vec::with_capacity(matches_by_file.len());
    for (file, file_matches) in matches_by_file {
        let before = texts
            .get(&file)
            .ok_or_else(|| WorkspaceReplaceError::StaleSelectedMatch { file: file.clone() })?;
        let mut after = before.clone();
        for workspace_match in file_matches.iter().rev() {
            let start = workspace_match.code.byte_start;
            let end = workspace_match.code.byte_end;
            if start > end
                || end > after.len()
                || !after.is_char_boundary(start)
                || !after.is_char_boundary(end)
            {
                return Err(WorkspaceReplaceError::StaleSelectedMatch { file: file.clone() });
            }
            after.replace_range(start..end, replacement);
        }
        if &after != before {
            deltas.push(FileTextDelta::modified(file, before.clone(), after));
        }
    }

    if deltas.is_empty() {
        return Err(WorkspaceReplaceError::NoChange);
    }

    Ok(WorkspaceReplacePlan {
        deltas,
        occurrence_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(file, text)| ((*file).to_string(), (*text).to_string()))
            .collect()
    }

    fn versions(texts: &BTreeMap<String, String>) -> BTreeMap<String, Vec<u8>> {
        texts
            .iter()
            .map(|(file, text)| (file.clone(), text.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn workspace_matches_are_sorted_and_preserve_utf8_spans() {
        let files = texts(&[
            ("zeta.sysml", "package Zeta {\n  part café : Café;\n}\n"),
            ("alpha.sysml", "package Alpha {\n  part pump : Pump;\n}\n"),
        ]);

        let matches = find_workspace_matches(&files, "pump", false);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].file, "alpha.sysml");
        assert_eq!(matches[0].code.line, 2);
        assert_eq!(matches[1].file, "alpha.sysml");

        let accents = find_workspace_matches(&files, "café", false);
        assert_eq!(accents.len(), 2);
        let workspace_match = &accents[0];
        assert_eq!(
            &files[&workspace_match.file]
                [workspace_match.code.byte_start..workspace_match.code.byte_end],
            "café"
        );
    }

    #[test]
    fn replace_all_plans_changed_length_edits_by_file() {
        let files = texts(&[
            ("a.sysml", "part old; // old\n"),
            ("b.sysml", "part def old { part old; }\n"),
        ]);
        let expected = versions(&files);

        let plan = plan_workspace_replacement(
            &files,
            &expected,
            &BTreeSet::new(),
            "old",
            "renamed",
            true,
            &WorkspaceReplaceTarget::All {
                expected_versions: expected.clone(),
            },
        )
        .unwrap();

        assert_eq!(plan.occurrence_count, 4);
        assert_eq!(plan.file_count(), 2);
        assert_eq!(plan.deltas[0].after, "part renamed; // renamed\n");
        assert_eq!(plan.deltas[1].after, "part def renamed { part renamed; }\n");
    }

    #[test]
    fn selected_replacement_rejects_stale_span() {
        let files = texts(&[("model.sysml", "part old; part old;\n")]);
        let matches = find_workspace_matches(&files, "old", true);
        let selected = matches[1].clone();
        let changed = texts(&[("model.sysml", "part inserted; part old;\n")]);

        let error = plan_workspace_replacement(
            &changed,
            &versions(&changed),
            &BTreeSet::new(),
            "old",
            "new",
            true,
            &WorkspaceReplaceTarget::Selected(selected),
        )
        .unwrap_err();

        assert!(matches!(
            error,
            WorkspaceReplaceError::StaleSelectedMatch { .. }
        ));
    }

    #[test]
    fn replace_all_blocks_every_edit_when_a_matched_file_is_read_only() {
        let files = texts(&[("a.sysml", "part old;\n"), ("b.sysml", "part old;\n")]);
        let actual = versions(&files);
        let read_only = BTreeSet::from(["b.sysml".to_string()]);

        let error = plan_workspace_replacement(
            &files,
            &actual,
            &read_only,
            "old",
            "new",
            true,
            &WorkspaceReplaceTarget::All {
                expected_versions: actual.clone(),
            },
        )
        .unwrap_err();

        assert_eq!(
            error,
            WorkspaceReplaceError::ReadOnlyFiles(vec!["b.sysml".to_string()])
        );
    }

    #[test]
    fn replace_all_rejects_a_changed_workspace_after_confirmation() {
        let files = texts(&[("model.sysml", "part old;\n")]);
        let before = versions(&files);
        let changed = texts(&[("model.sysml", "part inserted; part old;\n")]);

        let error = plan_workspace_replacement(
            &changed,
            &versions(&changed),
            &BTreeSet::new(),
            "old",
            "new",
            true,
            &WorkspaceReplaceTarget::All {
                expected_versions: before,
            },
        )
        .unwrap_err();

        assert_eq!(error, WorkspaceReplaceError::WorkspaceChanged);
    }
}

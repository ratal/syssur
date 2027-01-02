//! Modular SysML v2 code editor.

mod files;
mod folding;
mod state;
mod tab;
mod text;
mod workspace_search;

pub mod autocomplete;
pub mod highlight;
pub mod sticky_scroll;

pub use state::CodeEditorState;
pub use tab::{show_code_tab, CodeTabContext};
pub(crate) use workspace_search::{
    plan_workspace_replacement, WorkspaceReplaceError, WorkspaceReplaceTarget,
};

pub fn clamp_jump_selection_to_header_line(
    src: &str,
    byte_start: usize,
    byte_end: usize,
) -> (usize, usize) {
    text::clamp_jump_selection_to_header_line(src, byte_start, byte_end)
}

#[cfg(test)]
use files::{adaptive_file_tabs, duplicate_file_labels, quick_open_files};
#[cfg(test)]
use text::format_diagnostic_line;

#[cfg(test)]
mod tests {
    use super::*;
    use folding::FoldKey;
    use sticky_scroll::compute_sticky_scopes;
    use syssur_collab::ProjectCollab;
    use syssur_model::{DiagnosticItem, DiagnosticSeverity};

    #[test]
    fn clamp_jump_selection_trims_multiline_block_to_header_line() {
        let src = "package Demo {\n    part def Vehicle {\n        part wheel;\n    }\n    part car : Vehicle;\n}\n";
        let v_start = src.find("part def Vehicle").unwrap();
        let v_end = src.find("    }\n    part car").unwrap() + 5;
        let (cs, ce) = clamp_jump_selection_to_header_line(src, v_start, v_end);
        let selected: String = src.chars().skip(cs).take(ce - cs).collect();
        assert_eq!(selected, "part def Vehicle {");

        let car_start = src.find("part car : Vehicle;").unwrap();
        let car_end = car_start + "part car : Vehicle;".len();
        let (cs2, ce2) = clamp_jump_selection_to_header_line(src, car_start, car_end);
        let selected2: String = src.chars().skip(cs2).take(ce2 - cs2).collect();
        assert_eq!(selected2, "part car : Vehicle;");
    }

    #[test]
    fn format_diagnostic_line_includes_severity_location_and_message() {
        let mut collab = ProjectCollab::default();
        collab
            .open_file("vehicle.sysml", "package Vehicle {\n    part car;\n}\n")
            .unwrap();
        let diag = DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: "unresolved reference `DiagramLayout`".to_string(),
            span: syssur_model::Span::new("vehicle.sysml", 22, 26),
            rule: None,
            is_lint: false,
            fixes: Vec::new(),
        };
        let (tag_and_loc, full_line, loc) = format_diagnostic_line(&diag, &collab);
        assert_eq!(loc, "vehicle.sysml:2:5");
        assert_eq!(tag_and_loc, "[WARN] [vehicle.sysml:2:5]");
        assert_eq!(
            full_line,
            "[WARN] [vehicle.sysml:2:5] unresolved reference `DiagramLayout`"
        );
    }

    #[test]
    fn recent_files_reconcile_and_promote_the_active_file() {
        let files = vec![
            "models/a.sysml".to_string(),
            "models/b.sysml".to_string(),
            "models/c.sysml".to_string(),
        ];
        let mut state = CodeEditorState {
            recent_files: vec!["deleted.sysml".into(), "models/c.sysml".into()],
            ..Default::default()
        };

        state.reconcile_recent_files(&files, "models/b.sysml");

        assert_eq!(
            state.recent_files.first().map(String::as_str),
            Some("models/b.sysml")
        );
        assert!(!state.recent_files.contains(&"deleted.sysml".to_string()));
        assert_eq!(state.recent_files.len(), files.len());
    }

    #[test]
    fn folded_ranges_persist_until_source_changes() {
        let source = "package Demo {\n    part child;\n}\n";
        let scopes = compute_sticky_scopes(source);
        let key = FoldKey::from_scope(&scopes[0]);
        let mut state = CodeEditorState::default();

        assert!(!state.reconcile_folds("demo.sysml", 1, &scopes));
        state.toggle_fold("demo.sysml", key);
        assert!(state.folded_keys("demo.sysml").contains(&key));
        assert!(!state.reconcile_folds("demo.sysml", 1, &scopes));
        assert!(state.folded_keys("demo.sysml").contains(&key));

        assert!(state.reconcile_folds("demo.sysml", 2, &scopes));
        assert!(state.folded_keys("demo.sysml").is_empty());
    }

    #[test]
    fn duplicate_basenames_include_a_distinguishing_parent() {
        let files = vec![
            "vehicle/powertrain/model.sysml".to_string(),
            "vehicle/safety/model.sysml".to_string(),
            "vehicle/overview.sysml".to_string(),
        ];
        let labels = duplicate_file_labels(&files);

        assert_eq!(
            labels["vehicle/powertrain/model.sysml"],
            "vehicle/powertrain/model.sysml"
        );
        assert_eq!(
            labels["vehicle/safety/model.sysml"],
            "vehicle/safety/model.sysml"
        );
        assert_eq!(labels["vehicle/overview.sysml"], "overview.sysml");
    }

    #[test]
    fn adaptive_tabs_keep_the_active_file_visible_and_overflow_the_rest() {
        let files = vec![
            "active.sysml".to_string(),
            "very-long-recent-model-name.sysml".to_string(),
            "short.sysml".to_string(),
        ];
        let labels = duplicate_file_labels(&files);
        let (visible, hidden) = adaptive_file_tabs(&files, "active.sysml", &labels, 210.0);

        assert_eq!(visible.first().map(String::as_str), Some("active.sysml"));
        assert!(!hidden.contains(&"active.sysml".to_string()));
        assert_eq!(visible.len() + hidden.len(), files.len());
    }

    #[test]
    fn quick_open_fuzzy_scores_rank_filename_matches_and_recent_files() {
        let files = vec![
            "models/powertrain/controller.sysml".to_string(),
            "models/safety/braking.sysml".to_string(),
            "models/vehicle.sysml".to_string(),
        ];
        let filename_match =
            quick_open_files(&files, &["models/safety/braking.sysml".into()], "brak");
        assert_eq!(
            filename_match.first().map(|(file, _)| file.as_str()),
            Some("models/safety/braking.sysml")
        );
        let no_query = quick_open_files(&files, &["models/safety/braking.sysml".into()], "");
        assert_eq!(
            no_query.first().map(|(file, _)| file.as_str()),
            Some("models/safety/braking.sysml")
        );
    }
}

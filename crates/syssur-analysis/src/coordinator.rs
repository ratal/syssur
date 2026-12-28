//! Generation-tagged coordination for live parse-and-analyze snapshots.

use std::collections::BTreeMap;
use std::sync::Arc;

use syssur_lang::{lint::LintOptions, LivePreviewMode};
use syssur_model::DefinitionGraph;

use crate::parse_and_analyze_workspace_graph_live;

#[derive(Clone, Debug, PartialEq, Eq)]
struct AnalysisRequest {
    files: BTreeMap<String, String>,
    external_libraries: BTreeMap<String, String>,
    lint_options: LintOptions,
}

impl AnalysisRequest {
    fn new(
        files: &BTreeMap<String, String>,
        external_libraries: &BTreeMap<String, String>,
        lint_options: &LintOptions,
    ) -> Self {
        Self {
            files: files.clone(),
            external_libraries: external_libraries.clone(),
            lint_options: lint_options.clone(),
        }
    }
}

/// Immutable result published by [`ParseAnalyzeCoordinator`].
#[derive(Debug)]
pub struct WorkspaceAnalysisSnapshot {
    pub graph: Arc<DefinitionGraph>,
    pub preview_mode: LivePreviewMode,
    generation: u64,
}

impl WorkspaceAnalysisSnapshot {
    /// Monotonically identifies cache invalidation and newly computed snapshots.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// Result of one coordinator request, including whether the immutable snapshot was reused.
#[derive(Debug)]
pub struct CoordinatedAnalysis {
    pub snapshot: Arc<WorkspaceAnalysisSnapshot>,
    pub cache_hit: bool,
}

struct CacheEntry {
    request: AnalysisRequest,
    snapshot: Arc<WorkspaceAnalysisSnapshot>,
}

/// Coordinates synchronous workspace parse-and-analyze work with a bounded one-entry cache.
///
/// The cached request stores the exact input maps rather than only hashes, so hash collisions
/// cannot cause a stale graph to be reused. Generations change only when a new snapshot is
/// computed or the cache is explicitly invalidated.
#[derive(Default)]
pub struct ParseAnalyzeCoordinator {
    cache: Option<CacheEntry>,
    generation: u64,
}

impl ParseAnalyzeCoordinator {
    /// Parses and analyzes the workspace, or reuses the latest identical immutable snapshot.
    pub fn analyze_live(
        &mut self,
        files: &BTreeMap<String, String>,
        external_libraries: &BTreeMap<String, String>,
        lint_options: &LintOptions,
    ) -> CoordinatedAnalysis {
        let request = AnalysisRequest::new(files, external_libraries, lint_options);
        if let Some(entry) = &self.cache {
            if entry.request == request {
                return CoordinatedAnalysis {
                    snapshot: Arc::clone(&entry.snapshot),
                    cache_hit: true,
                };
            }
        }

        let parsed =
            parse_and_analyze_workspace_graph_live(files, external_libraries, lint_options);
        self.advance_generation();
        let snapshot = Arc::new(WorkspaceAnalysisSnapshot {
            graph: Arc::new(parsed.graph),
            preview_mode: parsed.preview_mode,
            generation: self.generation,
        });
        self.cache = Some(CacheEntry {
            request,
            snapshot: Arc::clone(&snapshot),
        });

        CoordinatedAnalysis {
            snapshot,
            cache_hit: false,
        }
    }

    /// Clears the cached snapshot. The next identical request is forced through parsing.
    pub fn invalidate(&mut self) {
        if self.cache.take().is_some() {
            self.advance_generation();
        }
    }

    /// Current request generation, including explicit invalidations.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn advance_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::RelationshipKind;

    fn files(source: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("model.sysml".to_string(), source.to_string())])
    }

    #[test]
    fn identical_requests_reuse_the_same_snapshot() {
        let mut coordinator = ParseAnalyzeCoordinator::default();
        let inputs = files("package CacheHit { part def Sensor; }\n");

        let cold = coordinator.analyze_live(&inputs, &BTreeMap::new(), &LintOptions::default());
        let warm = coordinator.analyze_live(&inputs, &BTreeMap::new(), &LintOptions::default());

        assert!(!cold.cache_hit);
        assert!(warm.cache_hit);
        assert_eq!(warm.snapshot.generation(), cold.snapshot.generation());
        assert!(Arc::ptr_eq(&cold.snapshot, &warm.snapshot));
    }

    #[test]
    fn graph_only_snapshots_preserve_resolved_semantic_relationships() {
        let mut coordinator = ParseAnalyzeCoordinator::default();
        let inputs = files("package Projection { part def Component; part sensor : Component; }\n");

        let result = coordinator.analyze_live(&inputs, &BTreeMap::new(), &LintOptions::default());

        assert!(result
            .snapshot
            .graph
            .semantic
            .relationships
            .iter()
            .any(|relationship| {
                relationship.kind == RelationshipKind::FeatureTyping
                    && relationship.source == "Projection::sensor"
                    && relationship.target == "Projection::Component"
            }));
    }

    #[test]
    fn input_and_explicit_invalidation_replace_the_snapshot() {
        let mut coordinator = ParseAnalyzeCoordinator::default();
        let original = files("package CacheHit { part def Sensor; }\n");
        let changed = files("package CacheHit { part def Actuator; }\n");
        let options = LintOptions::default();

        let first = coordinator.analyze_live(&original, &BTreeMap::new(), &options);
        let second = coordinator.analyze_live(&changed, &BTreeMap::new(), &options);
        assert!(!second.cache_hit);
        assert!(second.snapshot.generation() > first.snapshot.generation());
        assert!(!Arc::ptr_eq(&first.snapshot, &second.snapshot));

        coordinator.invalidate();
        let third = coordinator.analyze_live(&changed, &BTreeMap::new(), &options);
        assert!(!third.cache_hit);
        assert!(third.snapshot.generation() > second.snapshot.generation());
        assert!(!Arc::ptr_eq(&second.snapshot, &third.snapshot));
    }

    #[test]
    fn lint_options_participate_in_cache_invalidation() {
        let mut coordinator = ParseAnalyzeCoordinator::default();
        let inputs = files("package CacheOptions { part def Sensor; }\n");

        let linted = coordinator.analyze_live(&inputs, &BTreeMap::new(), &LintOptions::default());
        let unlinted = coordinator.analyze_live(
            &inputs,
            &BTreeMap::new(),
            &LintOptions {
                enabled: false,
                config_json: None,
            },
        );

        assert!(linted.snapshot.generation() < unlinted.snapshot.generation());
        assert!(!unlinted.cache_hit);
    }
}

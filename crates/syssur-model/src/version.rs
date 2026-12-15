//! Compile-time SemVer and build provenance shared across all Syssur crates and binaries.

use serde::{Deserialize, Serialize};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("SYSSUR_GIT_SHA");
pub const GIT_DIRTY: bool = matches!(env!("SYSSUR_GIT_DIRTY").as_bytes(), b"true");
pub const BUILD_DATE: &str = env!("SYSSUR_BUILD_DATE");
pub const BUILD_TARGET: &str = env!("SYSSUR_BUILD_TARGET");
pub const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("SYSSUR_GIT_SHA"),
    " ",
    env!("SYSSUR_BUILD_DATE"),
    ")"
);

/// Structured build metadata exposed via server health checks and diagnostics copy output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildInfo {
    pub version: String,
    pub git_sha: String,
    pub dirty: bool,
    pub build_date: String,
    pub target: String,
}

/// Returns the structured compile-time build metadata for this binary/WASM module.
pub fn build_info() -> BuildInfo {
    BuildInfo {
        version: APP_VERSION.to_string(),
        git_sha: GIT_SHA.to_string(),
        dirty: GIT_DIRTY,
        build_date: BUILD_DATE.to_string(),
        target: BUILD_TARGET.to_string(),
    }
}

/// Compact version pill label displayed in UI status bars (`vX.Y.Z`).
pub fn short_label() -> String {
    format!("v{APP_VERSION}")
}

/// Formats multi-line build diagnostics text suitable for clipboard copy / bug reports.
pub fn about_clipboard_text(runtime: &str, host_extension_version: Option<&str>) -> String {
    let dirty_suffix = if GIT_DIRTY { "+dirty" } else { "" };
    let mut lines = vec![
        format!("Syssur v{APP_VERSION}"),
        format!("Commit: {GIT_SHA}{dirty_suffix}"),
        format!("Build Date: {BUILD_DATE}"),
        format!("Target: {BUILD_TARGET}"),
        format!("Runtime: {runtime}"),
    ];
    if let Some(ext_ver) = host_extension_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("VS Code Extension: v{ext_ver}"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_info_populates_semver_and_formats_about_text() {
        fn assert_serde<T: Serialize + for<'de> Deserialize<'de>>() {}
        assert_serde::<BuildInfo>();

        let parts: Vec<&str> = APP_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "expected SemVer X.Y.Z, got {APP_VERSION}");
        assert!(parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())));
        assert!(LONG_VERSION.contains(APP_VERSION));
        assert!(!GIT_SHA.is_empty());
        assert!(!BUILD_DATE.is_empty());

        let info = build_info();
        assert_eq!(info.version, APP_VERSION);
        assert_eq!(info.git_sha, GIT_SHA);
        assert_eq!(info.build_date, BUILD_DATE);

        assert_eq!(short_label(), format!("v{APP_VERSION}"));
        let clip = about_clipboard_text("Desktop", Some("0.1.0"));
        assert!(clip.contains(&format!("Syssur v{APP_VERSION}")));
        assert!(clip.contains("Runtime: Desktop"));
        assert!(clip.contains("VS Code Extension: v0.1.0"));
    }
}

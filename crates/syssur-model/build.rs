use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    for var in [
        "SYSSUR_GIT_SHA",
        "SYSSUR_GIT_DIRTY",
        "SYSSUR_BUILD_DATE",
        "GITHUB_SHA",
        "SOURCE_DATE_EPOCH",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let git_dir = Path::new("../../.git");
    let head_path = git_dir.join("HEAD");
    if head_path.exists() {
        println!("cargo:rerun-if-changed={}", head_path.display());
        if let Ok(head_contents) = std::fs::read_to_string(&head_path) {
            if let Some(rel_ref) = head_contents.trim().strip_prefix("ref: ") {
                let ref_path = git_dir.join(rel_ref.trim());
                if ref_path.exists() {
                    println!("cargo:rerun-if-changed={}", ref_path.display());
                }
            }
        }
    }

    let git_sha = non_empty_env("SYSSUR_GIT_SHA")
        .map(|s| s.chars().take(7).collect::<String>())
        .or_else(|| {
            non_empty_env("GITHUB_SHA").map(|s| s.chars().take(7).collect::<String>())
        })
        .or_else(|| run_git(&["rev-parse", "--short=7", "HEAD"]))
        .unwrap_or_else(|| "unknown".to_string());

    let git_dirty = non_empty_env("SYSSUR_GIT_DIRTY").unwrap_or_else(|| {
        match run_git(&["status", "--porcelain", "--untracked-files=no"]) {
            Some(out) if !out.is_empty() => "true".to_string(),
            _ => "false".to_string(),
        }
    });

    let build_date = non_empty_env("SYSSUR_BUILD_DATE")
        .or_else(|| {
            non_empty_env("SOURCE_DATE_EPOCH")
                .and_then(|v| v.parse::<i64>().ok())
                .map(format_utc_date)
        })
        .or_else(|| run_git(&["show", "-s", "--format=%cs", "HEAD"]))
        .unwrap_or_else(|| {
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            format_utc_date(secs)
        });

    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());

    println!("cargo:rustc-env=SYSSUR_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=SYSSUR_GIT_DIRTY={git_dirty}");
    println!("cargo:rustc-env=SYSSUR_BUILD_DATE={build_date}");
    println!("cargo:rustc-env=SYSSUR_BUILD_TARGET={target}");
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn run_git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Converts Unix seconds to UTC `YYYY-MM-DD` using Howard Hinnant's `civil_from_days`.
fn format_utc_date(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

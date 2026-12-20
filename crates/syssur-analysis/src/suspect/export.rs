use super::*;

/// Formats the Suspect Links report as RFC 4180 CSV.
pub fn format_suspect_csv(report: &SuspectReport) -> String {
    let mut out = String::from(
        "LinkId,Kind,Upstream,Downstream,Status,Hops,RootCause,PropagationPath,BaselineFp,CurrentFp,DiffSummary,Reviewer\n",
    );
    for l in &report.links {
        let diff_txt: Vec<String> = l
            .diffs
            .iter()
            .map(|d| format!("{}: '{}' -> '{}'", d.field, d.before, d.after))
            .collect();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            crate::csv::csv_escape(&l.id),
            crate::csv::csv_escape(l.kind.label()),
            crate::csv::csv_escape(&l.upstream_name),
            crate::csv::csv_escape(&l.downstream_name),
            crate::csv::csv_escape(l.status.label()),
            l.hops,
            crate::csv::csv_escape(
                l.root_cause_id
                    .as_ref()
                    .map(|r| r.short_name())
                    .unwrap_or("")
            ),
            crate::csv::csv_escape(&l.propagation_path.join(" -> ")),
            crate::csv::csv_escape(l.baseline_fingerprint.as_deref().unwrap_or("")),
            crate::csv::csv_escape(&l.current_fingerprint),
            crate::csv::csv_escape(&diff_txt.join("; ")),
            crate::csv::csv_escape(
                l.last_review
                    .as_ref()
                    .map(|r| r.reviewer.as_str())
                    .unwrap_or("")
            ),
        ));
    }
    out
}

/// Formats the Suspect Links report as GitHub-flavored Markdown.
pub fn format_suspect_markdown(report: &SuspectReport) -> String {
    let mut out = format!(
        "### Suspect Links Report\n\n\
         - **Direct Suspect:** {}\n\
         - **Transitive Suspect:** {}\n\
         - **Clean:** {}\n\
         - **Unbaselined:** {}\n\n\
         | Kind | Upstream | Downstream | Status | Hops | Path | Semantic Diff |\n\
         |---|---|---|---|---|---|---|\n",
        report.direct_suspect_count,
        report.transitive_suspect_count,
        report.clean_count,
        report.unbaselined_count,
    );
    for l in &report.links {
        let diffs = if l.diffs.is_empty() {
            "—".to_string()
        } else {
            l.diffs
                .iter()
                .map(|d| format!("{}: `{}` -> `{}`", d.field, d.before, d.after))
                .collect::<Vec<_>>()
                .join("<br>")
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            l.kind.label(),
            l.upstream_name.replace('|', "\\|"),
            l.downstream_name.replace('|', "\\|"),
            l.status.label(),
            l.hops,
            l.propagation_path.join(" -> ").replace('|', "\\|"),
            diffs.replace('|', "\\|"),
        ));
    }
    out
}

/// Returns a deterministic UTC ISO-8601 timestamp string (`YYYY-MM-DDTHH:MM:SSZ`) without extra deps.
pub fn utc_timestamp_now() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        let hh = sod / 3600;
        let mm = (sod % 3600) / 60;
        let ss = sod % 60;
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
    }
    #[cfg(target_arch = "wasm32")]
    {
        "wasm-session".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

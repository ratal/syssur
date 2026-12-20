use crate::*;

pub(crate) fn print_lint_human(rep: &LintReport) {
    println!(
        "Lint: {} ({} error(s), {} warning(s), {} info, {} hint(s))",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.error_count,
        rep.warning_count,
        rep.info_count,
        rep.hint_count
    );
    for d in &rep.diagnostics {
        let badge = match &d.rule {
            Some(r) => format!("[{}:{r}]", d.severity),
            None => format!("[{}]", d.severity),
        };
        println!(
            "  {badge} {}:{}:{} — {}",
            d.file, d.line, d.column, d.message
        );
    }
}

pub(crate) fn print_trace_human(rep: &TraceabilityReport) {
    println!(
        "Traceability: {} (reqs={}, satisfy={:.1}% ({}/{}), verify={:.1}% ({}/{}), cross_pkg_links={})",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.total_requirements,
        rep.satisfy_coverage_pct,
        rep.satisfied_count,
        rep.total_requirements,
        rep.verify_coverage_pct,
        rep.verified_count,
        rep.total_requirements,
        rep.cross_package_links
    );
    if !rep.uncovered_requirements.is_empty() {
        println!(
            "  Uncovered requirements: {}",
            rep.uncovered_requirements.join(", ")
        );
    }
}

pub(crate) fn print_verify_human(rep: &VerifyReport) {
    println!(
        "Verify: {} (total={}, satisfied={}, violated={}, undecided={})",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.total,
        rep.satisfied,
        rep.violated,
        rep.undecided
    );
    for v in &rep.verdicts {
        let extra = v
            .reason
            .as_ref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        println!(
            "  [{}] {} ({}:{}){}",
            v.status, v.name, v.file, v.line, extra
        );
    }
}

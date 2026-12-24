#!/usr/bin/env python3
"""Correct and enrich raw OMG audit output without overstating conformance."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from collections import Counter
from pathlib import Path

DIAGNOSTIC_RE = re.compile(r"^(.*):(\d+): (.*)$")
DEFAULT_IDENTITY = "target/omg-conformance/audit_identity.json"
DEFAULT_REPORT = "target/omg-conformance/report.json"
DEFAULT_MARKDOWN = "target/omg-conformance/report.md"
DEFAULT_XMI_MARKDOWN = "target/omg-conformance/xmi_implied_diff.md"
DEFAULT_KNOWN_GAPS = "tools/omg-conformance/upstream_known_gaps.json"
DEFAULT_PRODUCTION_COVERAGE = "target/omg-conformance/production_coverage.json"
DEFAULT_PART2A_REQUIREMENTS = "tools/omg-conformance/part2a_requirements.json"


def diagnostic_fingerprint(file: str, offset: int, message: str) -> str:
    raw = f"{file}\0{offset}\0{message}".encode("utf-8")
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def parse_diagnostic(value: str) -> tuple[str, int, str]:
    match = DIAGNOSTIC_RE.match(value)
    if not match:
        raise ValueError(f"diagnostic has unexpected shape: {value!r}")
    return match.group(1), int(match.group(2)), match.group(3)


def known_gap_scope_matches(known: dict, identity: dict) -> bool:
    scope = known.get("scope", {})
    return (
        scope.get("release_revision") == identity["release"]["revision"]
        and scope.get("toolkit_revision") == identity["toolkit"]["revision"]
    )


def exact_known_fingerprints(known: dict, identity: dict) -> set[str]:
    if not known_gap_scope_matches(known, identity):
        return set()
    fingerprints = set()
    for item in known.get("parse_diagnostics", []):
        fingerprint = diagnostic_fingerprint(
            item["file"], int(item["offset"]), item["message"]
        )
        if item.get("fingerprint") != fingerprint:
            raise ValueError(
                f"invalid known-gap fingerprint for {item.get('file')}:{item.get('offset')}"
            )
        fingerprints.add(fingerprint)
    return fingerprints


def classify_diagnostics(
    values: list[str], known_fingerprints: set[str]
) -> tuple[list[str], list[str]]:
    local: list[str] = []
    upstream: list[str] = []
    for value in values:
        file, offset, message = parse_diagnostic(value)
        target = (
            upstream
            if diagnostic_fingerprint(file, offset, message) in known_fingerprints
            else local
        )
        target.append(value)
    return local, upstream


def workspace_has_local_gap(workspace: dict) -> bool:
    return any(
        workspace.get(field)
        for field in (
            "parse_errors",
            "missing_elements",
            "shape_mismatches",
            "missing_edges",
            "svg_errors",
        )
    )


def recompute_summaries(report: dict) -> None:
    def aggregate(items: list[dict]) -> dict:
        result = {
            "workspaces": len(items),
            "pass_workspaces": 0,
            "upstream_blocked_workspaces": 0,
            "syssur_gap_workspaces": 0,
            "parse_errors": 0,
            "upstream_parse_errors": 0,
            "missing_elements": 0,
            "shape_mismatches": 0,
            "missing_edges": 0,
            "svg_errors": 0,
        }
        for workspace in items:
            if workspace_has_local_gap(workspace):
                result["syssur_gap_workspaces"] += 1
            elif workspace.get("upstream_parse_errors"):
                result["upstream_blocked_workspaces"] += 1
            else:
                result["pass_workspaces"] += 1
            for name in (
                "parse_errors",
                "upstream_parse_errors",
                "missing_elements",
                "shape_mismatches",
                "missing_edges",
                "svg_errors",
            ):
                result[name] += len(workspace.get(name, []))
        return result

    report["suites"] = {
        suite: aggregate(
            [w for w in report.get("workspaces", []) if w["suite"] == suite]
        )
        for suite in sorted({w["suite"] for w in report.get("workspaces", [])})
    }
    report["by_theme"] = {}
    for suite, theme in sorted(
        {(w["suite"], w["theme"]) for w in report.get("workspaces", [])}
    ):
        items = [
            w
            for w in report.get("workspaces", [])
            if w["suite"] == suite and w["theme"] == theme
        ]
        key = f"{suite}/{theme}"
        report["by_theme"][key] = aggregate(items)


def normalize_report(
    report: dict, identity: dict, known: dict, raw_status: int | None
) -> dict:
    fingerprints = exact_known_fingerprints(known, identity)
    scope_matches = known_gap_scope_matches(known, identity)
    for workspace in report.get("workspaces", []):
        raw = list(workspace.get("parse_errors", [])) + list(
            workspace.get("upstream_parse_errors", [])
        )
        local, upstream = classify_diagnostics(raw, fingerprints)
        workspace["parse_errors"] = sorted(local)
        workspace["upstream_parse_errors"] = sorted(upstream)
    recompute_summaries(report)
    local_gap_workspaces = sum(
        workspace_has_local_gap(workspace) for workspace in report.get("workspaces", [])
    )
    exact_upstream_diagnostics = sum(
        len(workspace.get("upstream_parse_errors", []))
        for workspace in report.get("workspaces", [])
    )
    report["audit_type"] = "language corpus and rendering audit"
    report["conformance_claim"] = (
        "The assertions in this report do not establish normative OMG conformance."
    )
    report["identity"] = identity
    report["known_gap_scope"] = {
        "matches_current_identity": scope_matches,
        "classification": "exact diagnostic fingerprint" if scope_matches else "disabled",
        "release_revision": known.get("scope", {}).get("release_revision"),
        "toolkit_revision": known.get("scope", {}).get("toolkit_revision"),
        "registered_diagnostics": len(known.get("parse_diagnostics", [])),
        "matched_diagnostics": exact_upstream_diagnostics,
    }
    report["raw_test_exit_status"] = raw_status
    report["verdict"] = {
        "label": "clean local audit" if local_gap_workspaces == 0 else "local audit gaps",
        "local_gap_workspaces": local_gap_workspaces,
        "exact_upstream_blocked_diagnostics": exact_upstream_diagnostics,
        "strict_gate": local_gap_workspaces == 0 and raw_status in (None, 0),
    }
    return report


def render_markdown(report: dict) -> str:
    identity = report["identity"]
    release = identity["release"]
    corpus = identity["corpus"]
    toolkit = identity["toolkit"]
    suites = report.get("suites", {})
    lines = [
        "# OMG Language Corpus and Rendering Audit",
        "",
        "> This corpus-usability and rendering audit is not an OMG conformance oracle.",
        "",
        "## Pinned Identity",
        "",
        f"- Release revision: `{release['revision']}`",
        f"- Toolkit revision: `{toolkit['revision']}`",
        f"- Syssur revision: `{identity['syssur_revision']}` "
        f"({'dirty worktree' if identity.get('syssur_worktree_dirty') else 'clean worktree'})",
        "- Inventory-derived release corpus: "
        f"**{corpus['sysml_source_files']} files / "
        f"{corpus['audit_workspaces']} audit workspaces**",
        "- Metamodel URIs: "
        + ", ".join(f"`{uri}`" for uri in release["library_metadata"]["metamodel_uris"]),
        "",
        "### Specification documents",
        "",
    ]
    for doc in release["docs"]:
        lines.append(
            f"- `{doc['path']}`: {doc.get('version') or 'version unknown'}, "
            f"release {doc.get('release') or 'unknown'}, "
            f"{doc.get('cover_date') or 'date unknown'} "
            f"(SHA-256 `{doc['sha256']}`)"
        )
    lines.extend(
        [
            "",
            "## Claim Scope",
            "",
            "| Dimension | Evidence from this harness | Claim |",
            "| --- | --- | --- |",
            "| Abstract syntax | metaclass and XMI inventory checks | not fully proven |",
            "| Textual syntax | corpus parsing and diagnostic counts | broad usability evidence |",
            "| Graphical syntax | scene/SVG assertions and snapshots | partial implementation evidence |",
            "| Semantics | representative normalized standard-library differential | partial evidence |",
            "| Model interchange | representative implied-XMI library facts | partial evidence |",
            "| Domain libraries | ISQ included in representative XMI differential | representative evidence |",
            "| REST/OSLC | outside scope | not evaluated |",
            "| Part 2b transformation | outside this report | not evaluated |",
            "",
            "## BNF Production Evidence",
            "",
        ]
    )
    production_coverage = report.get("production_coverage")
    if production_coverage:
        summary = production_coverage["summary"]
        lines.extend(
            [
                "- Revision-scoped inventory: "
                f"**{summary['production_count']} productions / "
                f"{summary['alternative_count']} top-level alternatives**",
                "- Production evidence: "
                f"**{summary['productions_covered']} covered**, "
                f"**{summary['productions_partial']} partial**, "
                f"**{summary['productions_unsupported']} unsupported**",
                "- Alternative evidence: "
                f"**{summary['alternatives_covered']} covered**, "
                f"**{summary['alternatives_unsupported']} unsupported**",
                "",
            ]
        )
    else:
        lines.extend(
            [
                "_Production coverage manifest was not generated; this report makes "
                "no production-level completeness claim._",
                "",
            ]
        )
    part2a = report.get("part2a_requirements")
    if part2a:
        summary = part2a["crosschecks"]
        lines.extend(
            [
                "## Part 2a Phase 0 Requirements Contract",
                "",
                "- Revision-pinned requirements: "
                f"**{len(part2a['requirements'])}**",
                f"- Drift cross-checks: **{'PASS' if summary['valid'] else 'FAIL'}**",
                "- Statuses: "
                + ", ".join(
                    f"**{status}={count}**"
                    for status, count in sorted(
                        Counter(
                            requirement["status"]
                            for requirement in part2a["requirements"]
                        ).items()
                    )
                ),
                "- This Phase 0 inventory is not an OMG conformance verdict.",
                "",
            ]
        )
    else:
        lines.extend(
            [
                "## Part 2a Phase 0 Requirements Contract",
                "",
                "_The checked Part 2a requirements inventory was not attached._",
                "",
            ]
        )
    lines.extend(
        [
            "## Audited Suites",
            "",
            "| Suite | Workspaces | Clean | Exact upstream-blocked | Local gaps |",
            "| --- | ---: | ---: | ---: | ---: |",
        ]
    )
    for suite, summary in suites.items():
        lines.append(
            f"| `{suite}` | {summary['workspaces']} | {summary['pass_workspaces']} | "
            f"{summary['upstream_blocked_workspaces']} | "
            f"{summary['syssur_gap_workspaces']} |"
        )
    verdict = report["verdict"]
    lines.extend(
        [
            "",
            "## Verdict",
            "",
            f"- Result: **{verdict['label']}**",
            f"- Local-gap workspaces: **{verdict['local_gap_workspaces']}**",
            "- Exact upstream diagnostics: "
            f"**{verdict['exact_upstream_blocked_diagnostics']}**",
            f"- Raw Rust test exit status: `{report['raw_test_exit_status']}`",
            "",
            "## Workspaces with Local Gaps",
            "",
        ]
    )
    gap_workspaces = [w for w in report["workspaces"] if workspace_has_local_gap(w)]
    if not gap_workspaces:
        lines.append("No local audit gaps were detected in the selected suites.")
    for workspace in gap_workspaces:
        lines.append(f"### `{workspace['id']}`")
        lines.append("")
        for field in (
            "parse_errors",
            "missing_elements",
            "shape_mismatches",
            "missing_edges",
            "svg_errors",
        ):
            values = workspace.get(field, [])
            if values:
                lines.append(f"- **{field}** ({len(values)}):")
                lines.extend(f"  - `{value}`" for value in values)
        lines.append("")
    blocked = [w for w in report["workspaces"] if w.get("upstream_parse_errors")]
    if blocked:
        lines.extend(["## Exact Revision-Scoped Upstream Diagnostics", ""])
        for workspace in blocked:
            lines.append(f"- `{workspace['id']}`")
            lines.extend(
                f"  - `{diagnostic}`"
                for diagnostic in workspace["upstream_parse_errors"]
            )
    return "\n".join(lines).rstrip() + "\n"


def render_xmi_inventory(identity: dict) -> str:
    inventory = identity["xmi_inventory"]
    release = identity["release"]
    lines = [
        "# Official Release XMI Inventory and Smoke-Check Context",
        "",
        "> This is a live inventory, not a differential XMI conformance oracle.",
        "",
        f"- Release revision: `{release['revision']}`",
        f"- Inventory root: `{inventory['root']}`",
        f"- XMI files: **{inventory['files']}**",
        f"- Named elements observed: **{inventory['named_elements']}**",
        f"- Implied relationships observed: **{inventory['implied_relationships']}**",
        f"- XMI parse errors: **{len(inventory['parse_errors'])}**",
        "",
        "The associated Rust smoke test additionally checks that Syssur can parse its "
        "bundled standard library; it does not compare Syssur XMI semantics to this "
        "official inventory.",
        "",
        "## Metaclass Occurrences",
        "",
        "| Metaclass | Occurrences |",
        "| --- | ---: |",
    ]
    lines.extend(
        f"| `{name}` | {count} |"
        for name, count in inventory["metaclass_occurrences"].items()
    )
    if inventory["parse_errors"]:
        lines.extend(["", "## Inventory Parse Errors", ""])
        lines.extend(f"- `{error}`" for error in inventory["parse_errors"])
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--identity", default=DEFAULT_IDENTITY)
    parser.add_argument("--report", default=DEFAULT_REPORT)
    parser.add_argument("--markdown", default=DEFAULT_MARKDOWN)
    parser.add_argument("--known-gaps", default=DEFAULT_KNOWN_GAPS)
    parser.add_argument("--xmi-markdown", default=DEFAULT_XMI_MARKDOWN)
    parser.add_argument("--production-coverage", default=DEFAULT_PRODUCTION_COVERAGE)
    parser.add_argument("--part2a-requirements", default=DEFAULT_PART2A_REQUIREMENTS)
    parser.add_argument("--raw-status", type=int)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument(
        "--write-xmi-inventory",
        action="store_true",
        help="write an inventory only when no normalized differential report exists",
    )
    args = parser.parse_args()

    try:
        identity = json.loads(Path(args.identity).read_text(encoding="utf-8"))
        report = json.loads(Path(args.report).read_text(encoding="utf-8"))
        known = json.loads(Path(args.known_gaps).read_text(encoding="utf-8"))
        normalize_report(report, identity, known, args.raw_status)
        coverage_path = Path(args.production_coverage)
        if coverage_path.is_file():
            report["production_coverage"] = json.loads(
                coverage_path.read_text(encoding="utf-8")
            )
        requirements_path = Path(args.part2a_requirements)
        if requirements_path.is_file():
            requirements = json.loads(requirements_path.read_text(encoding="utf-8"))
            expected_release = identity["release"]["revision"]
            expected_toolkit = identity["toolkit"]["revision"]
            if (
                requirements.get("revision", {}).get("release") != expected_release
                or requirements.get("revision", {}).get("toolkit") != expected_toolkit
            ):
                raise ValueError(
                    "Part 2a requirements inventory revision does not match audit identity"
                )
            if not requirements.get("crosschecks", {}).get("valid"):
                raise ValueError("Part 2a requirements inventory has drift errors")
            report["part2a_requirements"] = requirements
        Path(args.report).write_text(
            json.dumps(report, indent=2) + "\n", encoding="utf-8"
        )
        Path(args.markdown).write_text(render_markdown(report), encoding="utf-8")
        differential_json = Path(args.xmi_markdown).with_suffix(".json")
        if args.write_xmi_inventory and not Path(differential_json).is_file():
            Path(args.xmi_markdown).write_text(
                render_xmi_inventory(identity), encoding="utf-8"
            )
    except (OSError, ValueError, json.JSONDecodeError, KeyError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    print(
        f"Wrote corrected audit reports: "
        f"{report['verdict']['local_gap_workspaces']} local-gap workspaces, "
        f"{report['verdict']['exact_upstream_blocked_diagnostics']} exact upstream diagnostics"
    )
    if args.strict and not report["verdict"]["strict_gate"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

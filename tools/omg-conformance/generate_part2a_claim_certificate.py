#!/usr/bin/env python3
"""Generate the revision-scoped OMG SysML Part 2a claim certificate."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_REQUIREMENTS = REPO_ROOT / "tools/omg-conformance/part2a_requirements.json"
DEFAULT_IDENTITY = REPO_ROOT / "target/omg-conformance/audit_identity.json"
DEFAULT_AUDIT = REPO_ROOT / "target/omg-conformance/report.json"
DEFAULT_XMI = REPO_ROOT / "target/omg-conformance/xmi_implied_diff.json"
DEFAULT_LIBRARY = REPO_ROOT / "target/omg-conformance/library_phase6.json"
DEFAULT_PRODUCTION = REPO_ROOT / "target/omg-conformance/production_coverage.json"
DEFAULT_TEXTUAL_BLOCKERS = (
    REPO_ROOT / "tools/omg-conformance/textual_production_blockers.json"
)
DEFAULT_LIBRARY_BLOCKERS = (
    REPO_ROOT / "tools/omg-conformance/library_phase6_blockers.json"
)
DEFAULT_OUTPUT = REPO_ROOT / "target/omg-conformance/part2a_claim_certificate.json"
DEFAULT_MARKDOWN = REPO_ROOT / "target/omg-conformance/part2a_claim_certificate.md"

SUITE_COMMANDS = {
    "abstract-syntax-crud": [
        "cargo test -p syssur-model canonical",
        "cargo test -p syssur-lang --lib canonical",
    ],
    "textual": [
        "cargo test -p syssur-lang --test textual_production_conformance",
        "cargo test -p syssur-lang --test shape_items_coverage",
    ],
    "graphical": [
        "cargo test -p syssur-export --test graphical_notation_conformance",
        "RUSTFLAGS=-D warnings cargo test -p syssur-export --test omg_conformance_audit -- --ignored --nocapture",
    ],
    "semantic": [
        "cargo test -p syssur-lang --test semantic_phase4",
        "cargo test -p syssur-lang --test omg_stdlib_xmi_conformance -- --ignored --nocapture",
    ],
    "interchange": [
        "cargo test -p syssur-lang --test interchange_phase5",
        "cargo test -p syssur-lang --test kpar_conformance -- --test-threads=1",
    ],
    "libraries": [
        "cargo test -p syssur-lang --test library_phase6 -- --test-threads=1",
    ],
    "full-integration": [
        "SYSSUR_OMG_SUITE=all cargo test -p syssur-export --test omg_conformance_audit -- --ignored --nocapture",
        "python3 tools/omg-conformance/generate_part2a_claim_certificate.py",
    ],
}


def read_json(path: Path) -> dict[str, Any]:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise ValueError(f"cannot read evidence file {path}: {exc}") from exc
    except json.JSONDecodeError as exc:
        raise ValueError(f"invalid JSON in evidence file {path}: {exc}") from exc


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(command: list[str]) -> str:
    try:
        result = subprocess.run(
            command, cwd=REPO_ROOT, check=False, capture_output=True, text=True
        )
    except OSError:
        return "unavailable"
    output = result.stdout.strip() or result.stderr.strip()
    return output.splitlines()[0] if output else "unavailable"


def numeric_sum(workspaces: list[dict[str, Any]], field: str) -> int:
    return sum(len(workspace.get(field, [])) for workspace in workspaces)


def comparison_summary(value: dict[str, Any]) -> dict[str, int]:
    return {
        key: len(value.get(key, []))
        for key in ("matched", "missing", "unexpected", "mismatched")
    }


def library_summary(
    report: dict[str, Any], blocker_registry: dict[str, Any]
) -> dict[str, Any]:
    def xmi(value: list[dict[str, Any]]) -> dict[str, Any]:
        return {
            "artifacts": len(value),
            "elements": sum(int(item["elements"]) for item in value),
            "missing_uuid_ids": sum(
                len(item.get("missing_uuid_ids", []))
                or int(item.get("missing_uuid_count", 0))
                for item in value
            ),
            "artifacts_with_missing_uuids": sum(
                bool(item.get("missing_uuid_ids"))
                or bool(item.get("missing_uuid_count"))
                for item in value
            ),
            "artifacts_with_canonical_blockers": sum(
                item.get("canonical_blocker") is not None for item in value
            ),
        }

    return {
        "text_files": report["official_text_files"],
        "base_xmi_files": report["official_base_xmi_files"],
        "implied_xmi_files": report["official_implied_xmi_files"],
        "kpar_files": report["official_kpar_files"],
        "diagnostics": len(report["diagnostics"]),
        "base_xmi": xmi(report["base_xmi"]),
        "implied_xmi": xmi(report["implied_xmi"]),
        "kpar_blockers": len(report["kpar_blockers"]),
        "official_prepared_canonical_blocker": report.get(
            "official_prepared_canonical_blocker",
            blocker_registry.get("official_prepared_canonical_blocker"),
        ),
    }


def requirement_rows(requirements: list[dict[str, Any]]) -> list[dict[str, Any]]:
    rows = []
    for requirement in requirements:
        rows.append(
            {
                "id": requirement["id"],
                "dimension": requirement["dimension"],
                "type": requirement["type"],
                "clause": requirement["clause"],
                "status": requirement["status"],
                "status_reviewed": requirement["status_reviewed"],
                "reason": requirement["status_reason"],
                "implementation_evidence": requirement.get(
                    "implementation_evidence", []
                ),
            }
        )
    return rows


def dimension_summaries(
    requirements: list[dict[str, Any]]
) -> dict[str, dict[str, Any]]:
    result = {}
    for dimension in sorted({item["dimension"] for item in requirements}):
        rows = [item for item in requirements if item["dimension"] == dimension]
        statuses = Counter(item["status"] for item in rows)
        result[dimension] = {
            "requirements": len(rows),
            "status_counts": dict(sorted(statuses.items())),
            "passing": sum(
                statuses[status] for status in ("verified", "not-applicable")
            ),
            "blocking": sum(
                statuses[status]
                for status in ("partial", "unsupported", "blocked-upstream")
            ),
        }
    return result


def build_blockers(
    audit: dict[str, Any],
    production: dict[str, Any],
    requirements: dict[str, Any],
    textual_blockers: dict[str, Any],
    xmi: dict[str, Any],
    library: dict[str, Any],
    library_blockers: dict[str, Any],
    identity: dict[str, Any],
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    workspaces = audit.get("workspaces", [])
    graphical = {
        "workspaces": len(workspaces),
        "passed": sum(
            not any(
                workspace.get(field)
                for field in (
                    "parse_errors",
                    "missing_elements",
                    "shape_mismatches",
                    "missing_edges",
                    "svg_errors",
                )
            )
            for workspace in workspaces
        ),
        "local_gap_workspaces": sum(
            any(
                workspace.get(field)
                for field in (
                    "parse_errors",
                    "missing_elements",
                    "shape_mismatches",
                    "missing_edges",
                    "svg_errors",
                )
            )
            for workspace in workspaces
        ),
        "parse_errors": numeric_sum(workspaces, "parse_errors"),
        "exact_upstream_parse_diagnostics": numeric_sum(
            workspaces, "upstream_parse_errors"
        ),
        "missing_elements": numeric_sum(workspaces, "missing_elements"),
        "shape_mismatches": numeric_sum(workspaces, "shape_mismatches"),
        "missing_edges": numeric_sum(workspaces, "missing_edges"),
        "svg_errors": numeric_sum(workspaces, "svg_errors"),
    }
    production_summary = production["summary"]
    requirement_summary = Counter(
        requirement["status"] for requirement in requirements["requirements"]
    )
    textual = {
        "alternatives": sum(
            1
            for item in requirements["requirements"]
            if item["dimension"] == "textual-syntax"
        ),
        "verified": sum(
            item["dimension"] == "textual-syntax"
            and item["status"] == "verified"
            for item in requirements["requirements"]
        ),
        "unsupported": sum(
            item["dimension"] == "textual-syntax"
            and item["status"] == "unsupported"
            for item in requirements["requirements"]
        ),
        "blocked_upstream": sum(
            item["dimension"] == "textual-syntax"
            and item["status"] == "blocked-upstream"
            for item in requirements["requirements"]
        ),
        "exact_parser_formatter_blockers": len(textual_blockers["blockers"]),
        "known_ambiguous_reference_sites": requirements["crosschecks"][
            "phase2_textual"
        ]["known_ambiguous_reference_count"],
    }
    semantic = {
        "corpus_files": len(xmi["corpus"]),
        "elements": comparison_summary(xmi["elements"]),
        "relationships": comparison_summary(xmi["relationships"]),
        "unsupported_xmi": xmi["unsupported_xmi"],
        "unsupported_syssur": xmi["unsupported_syssur"],
    }
    libraries = library_summary(library, library_blockers)
    blockers = []
    blocking_requirements = sum(
        requirement_summary[status]
        for status in ("partial", "unsupported", "blocked-upstream")
    )
    if blocking_requirements:
        blockers.append(
            {
                "id": "REQUIREMENT-STATUS",
                "status": "blocking",
                "detail": "Only verified/not-applicable requirements may pass a full Part 2a claim.",
                "counts": dict(sorted(requirement_summary.items())),
            }
        )
    if graphical["passed"] != graphical["workspaces"] or any(
        graphical[field]
        for field in (
            "parse_errors",
            "missing_elements",
            "shape_mismatches",
            "missing_edges",
            "svg_errors",
        )
    ):
        blockers.append(
            {
                "id": "GRAPHICAL-STRICT-AUDIT",
                "status": "blocking",
                "detail": "The independent strict workspace audit is not clean.",
                **graphical,
            }
        )
    if textual["unsupported"] or textual["blocked_upstream"]:
        blockers.append(
            {
                "id": "TEXTUAL-ALTERNATIVES",
                "status": "blocking",
                "detail": "Unsupported or revision-blocked textual alternatives remain.",
                **textual,
            }
        )
    if any(
        semantic[category][field]
        for category in ("elements", "relationships")
        for field in ("missing", "unexpected", "mismatched")
    ) or semantic["unsupported_xmi"] or semantic["unsupported_syssur"]:
        blockers.append(
            {
                "id": "SEMANTIC-XMI-DIFFERENTIAL",
                "status": "blocking",
                "detail": "The full 94-file official implied-XMI differential is non-empty.",
                **semantic,
            }
        )
    xmi_drift = (
        libraries["base_xmi"]["missing_uuid_ids"]
        or libraries["implied_xmi"]["missing_uuid_ids"]
        or libraries["base_xmi"]["artifacts_with_canonical_blockers"]
        or libraries["implied_xmi"]["artifacts_with_canonical_blockers"]
    )
    if xmi_drift:
        blockers.extend(
            [
                {
                    "id": "INTERCHANGE-OFFICIAL-XMI",
                    "status": "blocking",
                    "detail": "Official XMI identity and schema/semantic facts drift from the toolkit prepared library.",
                    "base_xmi_missing_uuid_ids": libraries["base_xmi"][
                        "missing_uuid_ids"
                    ],
                    "implied_xmi_missing_uuid_ids": libraries["implied_xmi"][
                        "missing_uuid_ids"
                    ],
                    "base_xmi_canonical_blocked_artifacts": libraries["base_xmi"][
                        "artifacts_with_canonical_blockers"
                    ],
                    "implied_xmi_canonical_blocked_artifacts": libraries[
                        "implied_xmi"
                    ]["artifacts_with_canonical_blockers"],
                },
                {
                    "id": "LIBRARY-UUID-XMI",
                    "status": "blocking",
                    "detail": "Base and implied official XMI library artifacts retain UUID/canonical blockers.",
                    **libraries,
                },
            ]
        )
    if libraries["official_prepared_canonical_blocker"]:
        blockers.append(
            {
                "id": "LIBRARY-PREPARED-CANONICAL-DRIFT",
                "status": "blocking",
                "detail": "Syssur prepared-library canonical facts differ from the official canonical text model.",
                "canonical_blocker": libraries[
                    "official_prepared_canonical_blocker"
                ],
            }
        )
    if identity.get("syssur_worktree_dirty"):
        blockers.append(
            {
                "id": "DIRTY-SYSSUR-WORKTREE",
                "status": "blocking",
                "detail": "A full claim requires a pinned clean Syssur revision.",
            }
        )
    evidence = {
        "graphical_strict_audit": graphical,
        "textual": textual,
        "semantic_phase4": requirements["crosschecks"]["phase4_semantic"],
        "semantic_xmi": semantic,
        "library": libraries,
        "production": production_summary,
    }
    return blockers, evidence


def build_certificate(
    requirements_path: Path,
    identity_path: Path,
    audit_path: Path,
    xmi_path: Path,
    library_path: Path,
    production_path: Path,
    textual_blockers_path: Path,
    library_blockers_path: Path,
    suite_statuses_path: Path | None = None,
) -> dict[str, Any]:
    inputs = [
        requirements_path,
        identity_path,
        audit_path,
        xmi_path,
        library_path,
        production_path,
        textual_blockers_path,
        library_blockers_path,
    ]
    if suite_statuses_path is not None:
        inputs.append(suite_statuses_path)
    documents = [read_json(path) for path in inputs]
    (
        requirements,
        identity,
        audit,
        xmi,
        library,
        production,
        textual_blockers,
        library_blockers,
    ) = documents[:8]
    suite_statuses = documents[8] if suite_statuses_path is not None else None
    revision = requirements["revision"]
    if not requirements.get("crosschecks", {}).get("valid"):
        raise ValueError("Part 2a requirements inventory has drift errors")
    expected = {
        "release": revision["release"],
        "toolkit": revision["toolkit"],
    }
    observed = {
        "identity_release": identity["release"]["revision"],
        "identity_toolkit": identity["toolkit"]["revision"],
        "xmi_release": xmi["release_revision"],
        "xmi_toolkit": xmi["toolkit_revision"],
        "library_release": library["release_revision"],
        "library_registry_release": library_blockers["release_revision"],
        "library_registry_toolkit": library_blockers["toolkit_revision"],
    }
    if observed["identity_release"] != expected["release"]:
        raise ValueError("audit identity release revision does not match requirements")
    if observed["identity_toolkit"] != expected["toolkit"]:
        raise ValueError("audit identity toolkit revision does not match requirements")
    if observed["xmi_release"] != expected["release"] or observed["xmi_toolkit"] != expected["toolkit"]:
        raise ValueError("semantic XMI report revision does not match requirements")
    if (
        observed["library_release"] != expected["release"]
        or observed["library_registry_release"] != expected["release"]
        or observed["library_registry_toolkit"] != expected["toolkit"]
    ):
        raise ValueError("library report revision does not match requirements")

    statuses = Counter(
        requirement["status"] for requirement in requirements["requirements"]
    )
    blockers, evidence = build_blockers(
        audit,
        production,
        requirements,
        textual_blockers,
        xmi,
        library,
        library_blockers,
        identity,
    )
    if suite_statuses is not None:
        failed_suites = {
            name: status
            for name, status in suite_statuses.items()
            if not isinstance(status, int) or status != 0
        }
        if failed_suites:
            blockers.append(
                {
                    "id": "INDEPENDENT-SUITE-FAILURE",
                    "status": "blocking",
                    "detail": "One or more independent Part 2a suites exited nonzero.",
                    "failed_suites": failed_suites,
                }
            )
    total = len(requirements["requirements"])
    passing = statuses["verified"] + statuses["not-applicable"]
    fully_conformant = passing == total and not blockers
    certificate = {
        "schema_version": 1,
        "certificate_type": "OMG SysML Part 2a claim",
        "generator_version": "1.0.0",
        "claim": {
            "fully_conformant": fully_conformant,
            "release_gate_passed": fully_conformant,
            "result": "PASS" if fully_conformant else "FAIL",
            "public_wording": (
                "Syssur is fully conformant with the pinned OMG SysML Part 2a inputs."
                if fully_conformant
                else "Syssur is not fully conformant with OMG SysML Part 2a; verified and partial implementation evidence does not establish a full claim."
            ),
            "scope": "Abstract syntax, CRUD, textual syntax, graphical syntax, semantics, model interchange, and Systems Model Library including Clause 9 libraries.",
            "exclusions": [
                "OMG SysML Part 2b transformation",
                "Systems Modeling API Services",
                "OSLC API conformance",
            ],
        },
        "revision": {
            **revision,
            "syssur": identity["syssur_revision"],
            "syssur_worktree_dirty": identity.get("syssur_worktree_dirty", True),
            "evidence_observed_revisions": observed,
        },
        "aggregate": {
            "requirements": total,
            "passing_requirements": passing,
            "blocking_requirements": total - passing,
            "status_counts": dict(sorted(statuses.items())),
            "full_claim_blocker_count": len(blockers),
        },
        "dimensions": dimension_summaries(requirements["requirements"]),
        "evidence": evidence,
        "blockers": blockers,
        "suite_statuses": suite_statuses or {},
        "suites": [
            {"name": name, "independent": True, "commands": commands}
            for name, commands in SUITE_COMMANDS.items()
        ],
        "environment": {
            "os": platform.system(),
            "platform": platform.platform(),
            "architecture": platform.machine(),
            "python": tool_version([sys.executable, "--version"]),
            "rustc": tool_version(["rustc", "--version"]),
            "cargo": tool_version(["cargo", "--version"]),
            "variables": {
                name: os.environ.get(name)
                for name in (
                    "CARGO_TERM_COLOR",
                    "RUSTFLAGS",
                    "SYSSUR_OMG_RELEASE_DIR",
                    "SYSSUR_OMG_SUITE",
                )
                if name in os.environ
            },
        },
        "inputs": [
            {
                "path": (
                    str(path.resolve().relative_to(REPO_ROOT))
                    if path.resolve().is_relative_to(REPO_ROOT)
                    else str(path.resolve())
                ),
                "sha256": sha256(path),
                "bytes": path.stat().st_size,
            }
            for path in inputs
        ],
        "requirements": requirement_rows(requirements["requirements"]),
    }
    return certificate


def render_markdown(certificate: dict[str, Any]) -> str:
    claim = certificate["claim"]
    aggregate = certificate["aggregate"]
    revision = certificate["revision"]
    evidence = certificate["evidence"]
    lines = [
        "# OMG SysML Part 2a Claim Certificate",
        "",
        f"> **{claim['result']}** — {claim['public_wording']}",
        "",
        "## Pinned Identity",
        "",
        f"- Specification: `{revision['specification']}`",
        f"- Release revision: `{revision['release']}`",
        f"- Toolkit revision: `{revision['toolkit']}`",
        f"- Syssur revision: `{revision['syssur']}`",
        f"- Syssur worktree: **{'dirty' if revision['syssur_worktree_dirty'] else 'clean'}**",
        "",
        "## Claim Result",
        "",
        "| Measure | Result |",
        "| --- | ---: |",
        f"| Fully Part 2a conformant | **{str(claim['fully_conformant']).lower()}** |",
        f"| Requirements passing | {aggregate['passing_requirements']}/{aggregate['requirements']} |",
        f"| Blocking requirements | {aggregate['blocking_requirements']} |",
        f"| Independent blocker groups | {aggregate['full_claim_blocker_count']} |",
        "",
        "## Exact Verified Blockers",
        "",
    ]
    graphical = evidence["graphical_strict_audit"]
    textual = evidence["textual"]
    semantic = evidence["semantic_xmi"]
    library = evidence["library"]
    lines.extend(
        [
            f"- Graphical strict audit: **{graphical['passed']}/{graphical['workspaces']} pass**; "
            f"**{graphical['missing_elements']} missing elements**, "
            f"**{graphical['shape_mismatches']} shape mismatches**, and "
            f"**{graphical['missing_edges']} missing edge**.",
            f"- Textual syntax: **{textual['verified']} verified**, "
            f"**{textual['unsupported']} unsupported alternatives**, and "
            f"**{textual['blocked_upstream']} blocked-upstream alternative**; "
            f"{textual['exact_parser_formatter_blockers']} executable parser/formatter "
            "blockers remain.",
            "- Semantic XMI elements: "
            + ", ".join(
                f"**{count} {name}**"
                for name, count in semantic["elements"].items()
            )
            + ".",
            "- Semantic XMI relationships: "
            + ", ".join(
                f"**{count} {name}**"
                for name, count in semantic["relationships"].items()
            )
            + ".",
            f"- Library XMI UUID drift: **{library['base_xmi']['missing_uuid_ids']}** "
            f"base-XMI IDs and **{library['implied_xmi']['missing_uuid_ids']}** "
            "implied-XMI IDs are absent or drifted; "
            f"{library['base_xmi']['artifacts_with_canonical_blockers']}/"
            f"{library['base_xmi_files']} base and "
            f"{library['implied_xmi']['artifacts_with_canonical_blockers']}/"
            f"{library['implied_xmi_files']} implied artifacts retain canonical blockers.",
            "- Prepared-library canonical drift: "
            f"`{library['official_prepared_canonical_blocker'] or 'none'}`.",
            "",
            "## Requirement Statuses",
            "",
        ]
    )
    for status, count in aggregate["status_counts"].items():
        lines.append(f"- `{status}`: **{count}**")
    lines.extend(
        [
            "",
            "## Gate Policy",
            "",
            "A release claim requires every requirement to be `verified` or "
            "`not-applicable`, a clean worktree, zero strict graphical and semantic "
            "differences, and zero interchange/library identity blockers. Statuses "
            "are derived from reviewed evidence and are never promoted around a blocker.",
            "",
            "## Machine-Readable Detail",
            "",
            "The JSON certificate contains each requirement's reviewed status, "
            "evidence, exact commands, environment, input hashes, and blocker counts.",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--requirements", type=Path, default=DEFAULT_REQUIREMENTS)
    parser.add_argument("--identity", type=Path, default=DEFAULT_IDENTITY)
    parser.add_argument("--audit", type=Path, default=DEFAULT_AUDIT)
    parser.add_argument("--xmi", type=Path, default=DEFAULT_XMI)
    parser.add_argument("--library", type=Path, default=DEFAULT_LIBRARY)
    parser.add_argument("--production", type=Path, default=DEFAULT_PRODUCTION)
    parser.add_argument(
        "--textual-blockers", type=Path, default=DEFAULT_TEXTUAL_BLOCKERS
    )
    parser.add_argument(
        "--library-blockers", type=Path, default=DEFAULT_LIBRARY_BLOCKERS
    )
    parser.add_argument(
        "--suite-statuses",
        type=Path,
        default=None,
        help="optional JSON exit-status evidence from independent full suites",
    )
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--markdown", type=Path, default=DEFAULT_MARKDOWN)
    parser.add_argument(
        "--require-full",
        action="store_true",
        help="exit nonzero unless the certificate establishes full Part 2a conformance",
    )
    args = parser.parse_args()
    try:
        certificate = build_certificate(
            args.requirements,
            args.identity,
            args.audit,
            args.xmi,
            args.library,
            args.production,
            args.textual_blockers,
            args.library_blockers,
            args.suite_statuses,
        )
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.markdown.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(
            json.dumps(certificate, indent=2, sort_keys=False) + "\n",
            encoding="utf-8",
        )
        args.markdown.write_text(render_markdown(certificate), encoding="utf-8")
    except (ValueError, KeyError, TypeError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2
    print(
        f"Wrote Part 2a claim certificate: {certificate['claim']['result']}; "
        f"{certificate['aggregate']['full_claim_blocker_count']} blocker groups, "
        f"{certificate['aggregate']['blocking_requirements']} blocking requirements"
    )
    if args.require_full and not certificate["claim"]["fully_conformant"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

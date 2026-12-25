#!/usr/bin/env python3
"""Generate the revision-scoped OMG SysML Part 2b claim certificate."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_REQUIREMENTS = REPO_ROOT / "tools/omg-conformance/part2b_requirements.json"
DEFAULT_PART2A_CERTIFICATE = (
    REPO_ROOT / "target/omg-conformance/part2a_claim_certificate.json"
)
DEFAULT_OUTPUT = REPO_ROOT / "target/omg-conformance/part2b_claim_certificate.json"
DEFAULT_MARKDOWN = REPO_ROOT / "target/omg-conformance/part2b_claim_certificate.md"

SUITE_COMMANDS = {
    "contract": [
        "python3 tools/omg-conformance/generate_part2b_requirements.py --check",
        "python3 -m unittest tools/omg-conformance/tests/test_part2b_requirements.py -v",
    ],
    "source-model": [
        "cargo test -p syssur-migrate --test source_model",
    ],
    "runtime": [
        "cargo test -p syssur-migrate --lib runtime::tests",
        "cargo test -p syssur-migrate --lib foundations::tests",
        "cargo test -p syssur-migrate --lib evaluator::tests",
    ],
    "library": [
        "cargo test -p syssur-migrate --lib library::tests",
    ],
    "full-integration": [
        "cargo test -p syssur-migrate --lib --test source_model",
        "python3 tools/omg-conformance/generate_part2b_claim_certificate.py",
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


def git(*args: str) -> str | None:
    result = subprocess.run(
        ["git", *args],
        cwd=REPO_ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout.strip() if result.returncode == 0 else None


def suite_failures(statuses: dict[str, Any] | None) -> list[dict[str, Any]]:
    if statuses is None:
        return [{"id": "MISSING-SUITE-STATUS", "exit_code": None}]
    result = []
    for item in statuses.get("suites", statuses.get("commands", [])):
        exit_code = item.get("exit_code")
        if exit_code not in (0, "0"):
            result.append(
                {
                    "id": item.get("id") or item.get("command") or "unknown",
                    "exit_code": exit_code,
                }
            )
    return result


def requirement_rows(requirements: dict[str, Any]) -> list[dict[str, Any]]:
    rows = []
    for requirement in requirements["requirements"]:
        rows.append(
            {
                "id": requirement["id"],
                "clause": requirement["clause"],
                "name": requirement["name"],
                "type": requirement["type"],
                "kind": requirement["kind"],
                "status": requirement["status"],
                "status_reviewed": requirement["status_reviewed"],
                "status_reason": requirement["status_reason"],
                "implementation_evidence": requirement.get(
                    "implementation_evidence", []
                ),
            }
        )
    return rows


def build_blockers(
    requirements: dict[str, Any],
    part2a: dict[str, Any] | None,
    suite_statuses: dict[str, Any] | None,
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    rows = requirements["requirements"]
    statuses = Counter(row["status"] for row in rows)
    crosschecks = requirements.get("crosschecks", {})
    blockers: list[dict[str, Any]] = []
    blocking_statuses = sum(
        statuses[status]
        for status in (
            "partial",
            "unsupported",
            "blocked-upstream",
            "blocked-specification",
        )
    )
    if blocking_statuses:
        blockers.append(
            {
                "id": "REQUIREMENT-STATUS",
                "status": "blocking",
                "detail": (
                    "Full Part 2b conformance permits only verified or reviewed "
                    "not-applicable requirements."
                ),
                "counts": dict(sorted(statuses.items())),
            }
        )
    blocked_units = [
        row
        for row in rows
        if row["type"].endswith("-unit")
        and row["status"] == "blocked-specification"
    ]
    missing_dependencies = crosschecks.get("missing_dependency_names", [])
    if blocked_units or missing_dependencies or requirements.get("specification_gaps"):
        blockers.append(
            {
                "id": "NORMATIVE-SPECIFICATION",
                "status": "blocking",
                "detail": (
                    "The pinned PDF contains unspecified mappings and references "
                    "to unnamed mapping dependencies."
                ),
                "blocked_units": [
                    {"clause": row["clause"], "name": row["name"]}
                    for row in blocked_units
                ],
                "gap_markers": len(requirements.get("specification_gaps", [])),
                "missing_dependencies": missing_dependencies,
            }
        )
    library_members = [
        row for row in rows if row["type"] == "v1-library-member"
    ]
    library_unverified = [
        row for row in library_members if row["status"] != "verified"
    ]
    if library_unverified:
        blockers.append(
            {
                "id": "SYSMLV1-LIBRARY",
                "status": "blocking",
                "detail": (
                    "The exact Clause 7.3.2 library is not yet cleanly validated "
                    "and hash-locked as target-model evidence."
                ),
                "members": len(library_members),
                "unverified": len(library_unverified),
                "known_upstream_diagnostics": 2,
            }
        )
    if part2a is None:
        blockers.append(
            {
                "id": "MISSING-PART2A-PREREQUISITE",
                "status": "blocking",
                "detail": "Part 2b requires a conformant Part 2a target model.",
            }
        )
    elif not part2a.get("claim", {}).get("fully_conformant", False):
        blockers.append(
            {
                "id": "PART2A-PREREQUISITE",
                "status": "blocking",
                "detail": "The Part 2a target-model certificate is not passing.",
                "part2a_result": part2a.get("claim", {}).get("result"),
                "part2a_blockers": part2a.get("aggregate", {}).get(
                    "full_claim_blocker_count"
                ),
            }
        )
    failed_suites = suite_failures(suite_statuses)
    if failed_suites:
        blockers.append(
            {
                "id": "INDEPENDENT-SUITES",
                "status": "blocking",
                "detail": "Every independent Part 2b suite must exit successfully.",
                "failures": failed_suites,
            }
        )
    dirty = bool(git("status", "--porcelain"))
    if dirty:
        blockers.append(
            {
                "id": "DIRTY-SYSSUR-WORKTREE",
                "status": "blocking",
                "detail": "A release claim requires a pinned clean Syssur revision.",
            }
        )
    evidence = {
        "named_units": crosschecks.get("named_units"),
        "unique_named_units": crosschecks.get("unique_named_units"),
        "helper_operations": crosschecks.get("helper_operations"),
        "library_members": crosschecks.get("library_members"),
        "blocked_units": crosschecks.get("blocked_units"),
        "specification_gap_markers": crosschecks.get(
            "specification_gap_markers"
        ),
        "missing_dependencies": len(missing_dependencies),
        "partial_units": crosschecks.get("partial_units"),
        "suite_failures": failed_suites,
    }
    return blockers, evidence


def build_certificate(
    requirements_path: Path,
    part2a_path: Path | None,
    suite_statuses_path: Path | None,
) -> dict[str, Any]:
    requirements = read_json(requirements_path)
    if not requirements.get("crosschecks", {}).get("valid"):
        raise ValueError("Part 2b requirements inventory has drift errors")
    part2a = (
        read_json(part2a_path)
        if part2a_path is not None and part2a_path.is_file()
        else None
    )
    suite_statuses = (
        read_json(suite_statuses_path)
        if suite_statuses_path is not None and suite_statuses_path.is_file()
        else None
    )
    blockers, evidence = build_blockers(
        requirements, part2a, suite_statuses
    )
    rows = requirement_rows(requirements)
    passing = sum(
        row["status"] in {"verified", "not-applicable"} for row in rows
    )
    fully_conformant = passing == len(rows) and not blockers
    revision = requirements["revision"]
    source_hashes = {
        "requirements": sha256(requirements_path),
        "migration_runtime": sha256(
            REPO_ROOT / "crates/syssur-migrate/src/runtime.rs"
        ),
        "contract_evaluator": sha256(
            REPO_ROOT / "crates/syssur-migrate/src/evaluator.rs"
        ),
        "source_model": sha256(
            REPO_ROOT / "crates/syssur-migrate/src/v1_ir.rs"
        ),
        "sysml_v1_library": sha256(
            REPO_ROOT / "crates/syssur-migrate/sysml_v1_library.sysml"
        ),
    }
    result = "PASS" if fully_conformant else "FAIL"
    public_wording = (
        "Syssur is fully conformant with the pinned OMG SysML Part 2b transformation specification."
        if fully_conformant
        else "Syssur is not fully conformant with the pinned OMG SysML Part 2b transformation specification; the infrastructure and partial evidence do not establish a full claim."
    )
    return {
        "schema_version": 1,
        "certificate_type": "OMG SysML Part 2b claim",
        "revision": {
            **revision,
            "syssur_revision": git("rev-parse", "HEAD"),
            "syssur_worktree_dirty": bool(git("status", "--porcelain")),
            "platform": platform.platform(),
            "python": platform.python_version(),
        },
        "claim": {
            "result": result,
            "fully_conformant": fully_conformant,
            "public_wording": public_wording,
        },
        "aggregate": {
            "requirements": len(rows),
            "passing": passing,
            "blocking_requirements": len(rows) - passing,
            "full_claim_blocker_count": len(blockers),
        },
        "evidence": evidence,
        "source_hashes": source_hashes,
        "blockers": blockers,
        "requirements": rows,
        "suite_statuses": suite_statuses,
    }


def render_markdown(certificate: dict[str, Any]) -> str:
    claim = certificate["claim"]
    aggregate = certificate["aggregate"]
    evidence = certificate["evidence"]
    lines = [
        "# OMG SysML Part 2b claim certificate",
        "",
        f"> **{claim['result']}** — {claim['public_wording']}",
        "",
        "| Measure | Value |",
        "| --- | ---: |",
        f"| Requirements | {aggregate['requirements']} |",
        f"| Passing requirements | {aggregate['passing']} |",
        f"| Blocking requirements | {aggregate['blocking_requirements']} |",
        f"| Normative named units | {evidence['named_units']} |",
        f"| Partially executed named units | {evidence['partial_units']} |",
        f"| Unique named units | {evidence['unique_named_units']} |",
        f"| Blocked named units | {evidence['blocked_units']} |",
        f"| Unresolved PDF dependencies | {evidence['missing_dependencies']} |",
        f"| Independent blocker groups | {aggregate['full_claim_blocker_count']} |",
        "",
        "## Pinned revisions",
        "",
        f"- Release: `{certificate['revision']['release']}`",
        f"- Part 2b PDF: `{certificate['revision']['release_pdf']['sha256']}`",
        f"- Syssur: `{certificate['revision']['syssur_revision']}`",
        "",
        "## Blockers",
        "",
    ]
    for blocker in certificate["blockers"]:
        lines.append(f"- **{blocker['id']}** — {blocker['detail']}")
    lines.extend(
        [
            "",
            "## Claim policy",
            "",
            "A release claim is permitted only when every requirement is verified "
            "or explicitly reviewed as not applicable, every independent suite has "
            "a zero exit status, the Part 2a prerequisite passes, the exact "
            "`SysMLv1Library` is clean, and the pinned specification contains no "
            "unresolved normative mapping or dependency blocker.",
        ]
    )
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--requirements", type=Path, default=DEFAULT_REQUIREMENTS)
    parser.add_argument(
        "--part2a-certificate", type=Path, default=DEFAULT_PART2A_CERTIFICATE
    )
    parser.add_argument("--suite-statuses", type=Path)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--markdown", type=Path, default=DEFAULT_MARKDOWN)
    parser.add_argument("--require-full", action="store_true")
    args = parser.parse_args()
    certificate = build_certificate(
        args.requirements, args.part2a_certificate, args.suite_statuses
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        json.dumps(certificate, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    args.markdown.parent.mkdir(parents=True, exist_ok=True)
    args.markdown.write_text(render_markdown(certificate), encoding="utf-8")
    print(
        f"Wrote Part 2b claim certificate: {certificate['claim']['result']}; "
        f"{certificate['aggregate']['full_claim_blocker_count']} blocker groups"
    )
    if args.require_full and not certificate["claim"]["fully_conformant"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

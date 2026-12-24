#!/usr/bin/env python3
"""Generate revision-scoped BNF inventories and an explicit coverage manifest.

The manifest records only evidence explicitly registered in
``production_coverage_evidence.json``.  Missing evidence is reported as
``unsupported``, never inferred from a similarly named implementation.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from collections import Counter
from pathlib import Path

try:
    from audit_identity import derive_toolkit, git, sha256
except ModuleNotFoundError:
    from .audit_identity import derive_toolkit, git, sha256

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"
DEFAULT_EVIDENCE = Path(__file__).with_name("production_coverage_evidence.json")

SOURCES = (
    {
        "id": "sysml-textual",
        "file": "SysML-textual-bnf.kebnf",
        "start": re.compile(
            r"^([A-Z][a-zA-Z0-9_]*)\s*(?::\s*[A-Z][a-zA-Z0-9_]*)?\s*=(.*)$"
        ),
        "clause": re.compile(r"^//\s*Clause\s+(.+)$"),
    },
    {
        "id": "kerml-textual",
        "file": "KerML-textual-bnf.kebnf",
        "start": re.compile(
            r"^([A-Z][a-zA-Z0-9_]*)\s*(?::\s*[A-Z][a-zA-Z0-9_]*)?\s*=(.*)$"
        ),
        "clause": re.compile(r"^//\s*Clause\s+(.+)$"),
    },
    {
        "id": "sysml-graphical",
        "file": "SysML-graphical-bnf.kgbnf",
        "start": re.compile(r"^([a-zA-Z0-9_-]+)\s*=\|?\s*(.*)$"),
        "clause": re.compile(r"^//\s*Clause\s+(.+)$"),
    },
)


def split_top_level_alternatives(expression: str) -> list[str]:
    """Split a production body at syntactic, not quoted/nested, ``|`` tokens."""
    parts: list[str] = []
    current: list[str] = []
    quote: str | None = None
    escaped = False
    depth = 0
    i = 0
    while i < len(expression):
        char = expression[i]
        if quote:
            current.append(char)
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == quote:
                quote = None
            i += 1
            continue
        if char in {"'", '"'}:
            quote = char
            current.append(char)
        elif char in "([{":
            depth += 1
            current.append(char)
        elif char in ")]}":
            depth = max(0, depth - 1)
            current.append(char)
        elif char == "|" and depth == 0:
            value = " ".join("".join(current).split()).strip()
            if value:
                parts.append(value)
            current = []
        else:
            current.append(char)
        i += 1
    value = " ".join("".join(current).split()).strip()
    if value:
        parts.append(value)
    return parts


def parse_source(source: dict, release_dir: Path) -> dict:
    path = release_dir / "bnf" / source["file"]
    if not path.is_file():
        raise FileNotFoundError(f"Missing normative BNF: {path}")

    declarations: list[dict] = []
    current: dict | None = None
    clause: str | None = None
    for line_number, raw in enumerate(
        path.read_text(encoding="utf-8", errors="strict").splitlines(), 1
    ):
        stripped = raw.strip()
        clause_match = source["clause"].match(stripped)
        if clause_match:
            clause = clause_match.group(1).strip()
            continue
        start_match = source["start"].match(stripped)
        if start_match:
            if current is not None:
                declarations.append(current)
            current = {
                "name": start_match.group(1),
                "clause": clause,
                "line": line_number,
                "body": [start_match.group(2).strip()],
            }
            continue
        if current is None or not stripped or stripped.startswith("//"):
            continue
        current["body"].append(stripped)
    if current is not None:
        declarations.append(current)

    grouped: dict[str, dict] = {}
    for declaration in declarations:
        body = " ".join(declaration["body"])
        alternatives = split_top_level_alternatives(body)
        entry = grouped.setdefault(
            declaration["name"],
            {
                "id": f"{source['id']}:{declaration['name']}",
                "name": declaration["name"],
                "declarations": [],
                "alternatives": [],
            },
        )
        entry["declarations"].append(
            {
                "clause": declaration["clause"],
                "line": declaration["line"],
                "alternative_count": len(alternatives),
            }
        )
        for expression in alternatives:
            index = len(entry["alternatives"]) + 1
            entry["alternatives"].append(
                {
                    "id": f"{entry['id']}:{index}",
                    "index": index,
                    "expression": expression,
                    "line": declaration["line"],
                    "clause": declaration["clause"],
                }
            )

    productions = sorted(grouped.values(), key=lambda item: item["name"])
    return {
        "id": source["id"],
        "file": str(path.relative_to(release_dir)),
        "source_sha256": sha256(path),
        "source_bytes": path.stat().st_size,
        "production_count": len(productions),
        "declaration_count": len(declarations),
        "alternative_count": sum(len(p["alternatives"]) for p in productions),
        "productions": productions,
    }


def load_evidence(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if data.get("schema_version") != 1 or not isinstance(data.get("evidence"), list):
        raise ValueError(f"Unsupported coverage evidence schema in {path}")
    return data


def validate_evidence_references(evidence: dict, all_alternative_ids: set[str]) -> None:
    seen_ids: set[str] = set()
    seen_alternatives: set[str] = set()
    for item in evidence["evidence"]:
        evidence_id = item.get("id")
        if not evidence_id or evidence_id in seen_ids:
            raise ValueError(f"Duplicate or missing evidence id: {evidence_id!r}")
        seen_ids.add(evidence_id)
        alternatives = item.get("alternatives")
        if not isinstance(alternatives, list) or not alternatives:
            raise ValueError(f"Evidence {evidence_id} has no alternative IDs")
        unknown = sorted(set(alternatives) - all_alternative_ids)
        if unknown:
            raise ValueError(f"Evidence {evidence_id} references unknown IDs: {unknown}")
        duplicates = sorted(seen_alternatives.intersection(alternatives))
        if duplicates:
            raise ValueError(
                f"Alternative IDs are claimed by multiple evidence records: {duplicates}"
            )
        seen_alternatives.update(alternatives)
        if not item.get("implementation") and not item.get("tests") and not item.get("oracles"):
            raise ValueError(f"Evidence {evidence_id} has no traceable artifact")
        for kind in ("implementation", "tests", "oracles"):
            references = item.get(kind, [])
            if not isinstance(references, list):
                raise ValueError(f"Evidence {evidence_id} {kind} must be a list")
            for reference in references:
                if not isinstance(reference, dict) or not reference.get("path"):
                    raise ValueError(f"Evidence {evidence_id} has invalid {kind} reference")
                path = REPO_ROOT / reference["path"]
                if not path.is_file():
                    raise ValueError(f"Evidence {evidence_id} missing file: {reference['path']}")
                marker = reference.get("marker")
                if marker:
                    text = path.read_text(encoding="utf-8", errors="replace")
                    if marker not in text:
                        raise ValueError(
                            f"Evidence {evidence_id} marker {marker!r} not found in "
                            f"{reference['path']}"
                        )


def build_manifest(sources: list[dict], evidence: dict) -> dict:
    all_ids = {
        alternative["id"]
        for source in sources
        for production in source["productions"]
        for alternative in production["alternatives"]
    }
    validate_evidence_references(evidence, all_ids)
    claimed_by: dict[str, list[str]] = {}
    evidence_by_id = {item["id"]: item for item in evidence["evidence"]}
    for item in evidence["evidence"]:
        for alternative_id in item["alternatives"]:
            claimed_by.setdefault(alternative_id, []).append(item["id"])

    entries: list[dict] = []
    alt_counts: Counter[str] = Counter()
    for source in sources:
        for production in source["productions"]:
            alternatives = []
            for alternative in production["alternatives"]:
                evidence_ids = claimed_by.get(alternative["id"], [])
                alt_status = "covered" if evidence_ids else "unsupported"
                alt_counts[alt_status] += 1
                alternatives.append(
                    {
                        "id": alternative["id"],
                        "index": alternative["index"],
                        "status": alt_status,
                        "evidence_ids": evidence_ids,
                        "unsupported_reason": (
                            None
                            if evidence_ids
                            else "No production-specific implementation, test, or oracle evidence is registered."
                        ),
                    }
                )
            covered = sum(a["status"] == "covered" for a in alternatives)
            if covered == len(alternatives) and alternatives:
                status = "covered"
            elif covered:
                status = "partial"
            else:
                status = "unsupported"
            entry = {
                "source": source["id"],
                "id": production["id"],
                "name": production["name"],
                "status": status,
                "alternative_count": len(alternatives),
                "covered_alternative_count": covered,
                "alternative_statuses": alternatives,
                "evidence_ids": sorted(
                    {
                        evidence_id
                        for alternative in alternatives
                        for evidence_id in alternative["evidence_ids"]
                    }
                ),
            }
            entries.append(entry)

    production_counts = Counter(entry["status"] for entry in entries)
    return {
        "schema_version": 1,
        "scope_note": (
            "Revision-scoped production evidence inventory, not full OMG conformance. "
            "Only explicitly registered alternatives are covered."
        ),
        "evidence_source": str(DEFAULT_EVIDENCE.relative_to(REPO_ROOT)),
        "evidence": [evidence_by_id[key] for key in sorted(evidence_by_id)],
        "source_inventories": [
            {
                "id": source["id"],
                "file": source["file"],
                "source_sha256": source["source_sha256"],
                "production_count": source["production_count"],
                "alternative_count": source["alternative_count"],
            }
            for source in sources
        ],
        "summary": {
            "production_count": len(entries),
            "productions_covered": production_counts["covered"],
            "productions_partial": production_counts["partial"],
            "productions_unsupported": production_counts["unsupported"],
            "alternative_count": sum(alt_counts.values()),
            "alternatives_covered": alt_counts["covered"],
            "alternatives_unsupported": alt_counts["unsupported"],
        },
        "productions": entries,
    }


def render_markdown(inventory: dict, manifest: dict) -> str:
    summary = manifest["summary"]
    lines = [
        "# OMG BNF Production Coverage",
        "",
        "> This is a revision-scoped evidence inventory, not a full conformance claim.",
        "",
        f"- Release revision: `{inventory['release_revision']}`",
        f"- Inventory alternatives: **{summary['alternative_count']}**",
        "- Production status: "
        f"**{summary['productions_covered']} covered**, "
        f"**{summary['productions_partial']} partial**, "
        f"**{summary['productions_unsupported']} unsupported**",
        "- Alternative status: "
        f"**{summary['alternatives_covered']} covered**, "
        f"**{summary['alternatives_unsupported']} unsupported**",
        "",
        "## Source Inventories",
        "",
        "| Grammar | File SHA-256 | Productions | Alternatives |",
        "| --- | --- | ---: | ---: |",
    ]
    for source in inventory["sources"]:
        lines.append(
            f"| `{source['id']}` | `{source['source_sha256'][:12]}…` | "
            f"{source['production_count']} | {source['alternative_count']} |"
        )
    lines.extend(["", "## Remaining Unsupported Productions", ""])
    unsupported = [
        entry
        for entry in manifest["productions"]
        if entry["status"] == "unsupported"
    ]
    partial = [
        entry for entry in manifest["productions"] if entry["status"] == "partial"
    ]
    if not unsupported:
        lines.append("_None registered as fully unsupported._")
    else:
        for entry in unsupported:
            lines.append(
                f"- `{entry['id']}` ({entry['alternative_count']} alternatives): "
                "no registered production-specific evidence"
            )
    if partial:
        lines.extend(["", "## Partial Productions", ""])
        for entry in partial:
            lines.append(
                f"- `{entry['id']}`: {entry['covered_alternative_count']}/"
                f"{entry['alternative_count']} alternatives traced"
            )
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", str(DEFAULT_RELEASE_DIR)),
    )
    parser.add_argument("--evidence", default=str(DEFAULT_EVIDENCE))
    parser.add_argument(
        "--inventory-output",
        default="target/omg-conformance/production_inventory.json",
    )
    parser.add_argument(
        "--manifest-output",
        default="target/omg-conformance/production_coverage.json",
    )
    parser.add_argument(
        "--report-output",
        default="target/omg-conformance/production_coverage.md",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="validate inventory/evidence completeness without relying on report files",
    )
    args = parser.parse_args()

    release_dir = Path(args.release_dir)
    try:
        sources = [parse_source(source, release_dir) for source in SOURCES]
        inventory = {
            "schema_version": 1,
            "scope_note": (
                "Generated inventory of every named production and top-level BNF "
                "alternative; not a conformance verdict."
            ),
            "release_revision": git(release_dir.resolve(), "rev-parse", "HEAD"),
            "toolkit_revision": derive_toolkit()["revision"],
            "sources": sources,
        }
        evidence = load_evidence(Path(args.evidence))
        manifest = build_manifest(sources, evidence)
        manifest["release_revision"] = inventory["release_revision"]
        manifest["toolkit_revision"] = inventory["toolkit_revision"]
        if args.check:
            if not manifest["release_revision"]:
                raise ValueError(f"release directory is not a Git checkout: {release_dir}")
            for source in sources:
                if source["production_count"] == 0 or source["alternative_count"] == 0:
                    raise ValueError(f"Incomplete inventory for {source['id']}")
                empty = [
                    production["id"]
                    for production in source["productions"]
                    if not production["alternatives"]
                ]
                if empty:
                    raise ValueError(
                        f"Inventory contains productions without alternatives for "
                        f"{source['id']}: {empty}"
                    )
            expected = sum(
                source["alternative_count"] for source in inventory["sources"]
            )
            actual = manifest["summary"]["alternative_count"]
            if actual != expected:
                raise ValueError(
                    f"Manifest has {actual} alternatives; inventory has {expected}"
                )
        for output_name, data in (
            (args.inventory_output, inventory),
            (args.manifest_output, manifest),
        ):
            output = Path(output_name)
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        report = Path(args.report_output)
        report.parent.mkdir(parents=True, exist_ok=True)
        report.write_text(render_markdown(inventory, manifest), encoding="utf-8")
    except (FileNotFoundError, ValueError, json.JSONDecodeError, OSError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    summary = manifest["summary"]
    print(
        "Generated production coverage: "
        f"{summary['production_count']} productions / "
        f"{summary['alternative_count']} alternatives; "
        f"{summary['productions_covered']} covered, "
        f"{summary['productions_partial']} partial, "
        f"{summary['productions_unsupported']} unsupported productions"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

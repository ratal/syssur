#!/usr/bin/env python3
"""Generate the revision-pinned OMG Part 2b normative requirements inventory."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

try:
    from audit_identity import derive_toolkit, git, sha256
except ModuleNotFoundError:
    from .audit_identity import derive_toolkit, git, sha256

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"
DEFAULT_PDF = DEFAULT_RELEASE_DIR / "doc" / "2b-SysML_v1_to_v2_Transformation.pdf"
DEFAULT_INVENTORY = Path(__file__).with_name("part2b_requirements.json")
DEFAULT_REPORT = Path("target/omg-conformance/part2b_requirements.md")
GENERATOR_VERSION = "1.1.0"
SCHEMA_VERSION = 1

ALLOWED_STATUSES = (
    "verified",
    "blocked-specification",
    "blocked-upstream",
    "partial",
    "unsupported",
    "not-applicable",
)
UNIT_HEADING_RE = re.compile(
    r"^\s*(7\.(?:4|5|6|7|8)(?:\.\d+)+)\s+"
    r"([A-Za-z][A-Za-z0-9_]*(?:_Init|_Factory|_Mapping))\s*$"
)
CLAUSE_HEADING_RE = re.compile(r"^\s*(\d+(?:\.\d+)+)\s+(.+?)\s*$")
DEPENDENCY_RE = re.compile(r"\b[A-Za-z][A-Za-z0-9_]*(?:_Init|_Factory|_Mapping)\b")
OPERATION_RE = re.compile(
    r"^\s*[•·]\s*"
    r"(?:(?P<owner>[A-Za-z][A-Za-z0-9_]*)::)?"
    r"(?P<name>[A-Za-z][A-Za-z0-9_]*)"
    r"\s*(?P<rest>.*)$"
)
ASSOCIATION_TO_RE = re.compile(
    r"^\s*[•·]\s*to\s*:\s*([A-Za-z][A-Za-z0-9_]*)\s*\["
)
CREATE_TO_RE = re.compile(
    r"^\s*[•·]\s*create\s*\(.*?\)\s*:\s*([A-Za-z][A-Za-z0-9_]*)\s*\["
)
LIBRARY_MEMBER_RE = re.compile(
    r"^\s*(action|metadata)\s+def\s+('?[A-Za-z][A-Za-z0-9_]*'?)"
)
ENUM_RE = re.compile(r"^\s*enum\s+def\s+([A-Za-z][A-Za-z0-9_]*)")
HELPER_OPERATION_RE = re.compile(
    r"^\s*[•·]\s*([A-Za-z][A-Za-z0-9_]*)\s*\((.*)$"
)
BLOCKER_RE = re.compile(
    r"(?:not specified yet|mapping is not specified|SYSML21-542)",
    re.IGNORECASE,
)

EXPECTED_UNIT_COUNTS = {
    "7.4": 78,
    "7.5": 43,
    "7.6": 18,
    "7.7": 579,
    "7.8": 185,
}

FOUNDATION_CONCEPTS = (
    (
        "UniqueMapping",
        "A unique mapping produces one target for a source regardless of repeated "
        "getMapped calls.",
    ),
    (
        "Factory",
        "A factory creates a target without a source element and takes typed, "
        "multiplicity-aware create parameters.",
    ),
    (
        "Mapping",
        "A regular mapping is explicitly called and creates a fresh target for "
        "each invocation; regular and qualified getMapped plus collection mapping "
        "populate every non-derived target property.",
    ),
    (
        "MainMapping",
        "A main mapping runs implicitly for every in-scope source matching its type "
        "and mutually exclusive filter, producing at most one target.",
    ),
    (
        "Initializer",
        "An initializer supplies inheritable computations and defaults for target "
        "properties.",
    ),
)

MANUAL_EXTRACTION_GAPS = (
    {
        "id": "p2b-duplicate-heading-cross-index",
        "source": "Clauses 7.7.5 and 7.7.9",
        "issue": "ChangeTriggerReferenceUsage_Mapping and "
        "TimeTriggerReferenceUsage_Mapping each occur in two numbered sections.",
        "policy": "Retain both normative occurrences with distinct clause-qualified "
        "IDs and a duplicate-name cross-index; never collapse them by name alone.",
    },
    {
        "id": "p2b-pdf-layout",
        "source": "Part 2b PDF, Clauses 7.2-7.8",
        "issue": "PDF layout wraps OCL and table cells without semantic boundaries.",
        "policy": "Generated section text is source evidence, not executable OCL. "
        "Implementations require reviewed declarative interpretations.",
    },
    {
        "id": "p2b-pending-overview-tables",
        "source": "SYSML21-542 markers in Clauses 7.7-7.8",
        "issue": "The PDF marks overview-table revision work as pending.",
        "policy": "The detailed mapping specifications remain authoritative. "
        "Overview markers are inventoried and cannot hide missing detailed rules.",
    },
)


def canonical_json(data: object) -> str:
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def relative(path: Path, root: Path = REPO_ROOT) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


def requirement_id(kind: str, identity: str) -> str:
    raw = "\0".join(("part-2b", kind, identity)).encode()
    return f"P2B-{hashlib.sha256(raw).hexdigest()[:20].upper()}"


def extract_pdf_lines(path: Path) -> list[dict]:
    pdftotext = shutil.which("pdftotext")
    if not pdftotext:
        raise FileNotFoundError("pdftotext is required for local PDF extraction")
    result = subprocess.run(
        [pdftotext, "-layout", str(path), "-"],
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"pdftotext failed for {path}: {result.stderr.strip() or result.stdout.strip()}"
        )
    rows: list[dict] = []
    for page_number, page in enumerate(result.stdout.split("\f"), 1):
        for line_number, text in enumerate(page.splitlines(), 1):
            rows.append(
                {
                    "page": page_number,
                    "page_line": line_number,
                    "text": text,
                }
            )
    return rows


def locate_body(rows: list[dict]) -> int:
    for index, row in enumerate(rows):
        if (
            row["page"] > 5
            and row["text"].strip() == "7.2 Foundations"
        ):
            return index
    raise ValueError("Part 2b body heading 7.2 Foundations was not found")


def heading_rows(rows: list[dict]) -> list[dict]:
    body_start = locate_body(rows)
    result = []
    for index, row in enumerate(rows[body_start:], body_start):
        match = UNIT_HEADING_RE.match(row["text"])
        if not match:
            continue
        clause, name = match.groups()
        result.append(
            {
                "index": index,
                "clause": clause,
                "name": name,
                "row": row,
            }
        )
    return result


def section_lines(section: list[dict]) -> list[str]:
    return [row["text"].rstrip() for row in section]


def labelled_content(lines: list[str], label: str) -> list[str]:
    try:
        index = next(i for i, line in enumerate(lines) if line.strip() == label)
    except StopIteration:
        return []
    labels = {
        "Description",
        "General Classes",
        "General Mappings",
        "Association Ends",
        "Operations",
        "Constraints",
        "Owned Mappings",
        "Mapping Source",
        "Mapping Target",
        "Applicable filters",
        "Mapping rules",
        "Factory Parameters",
    }
    result = []
    for line in lines[index + 1 :]:
        stripped = line.strip()
        if stripped in labels:
            break
        if stripped.startswith("Systems Modeling Language") or re.fullmatch(
            r"\d+\s+Systems Modeling Language v2\.1, Beta 2, Part 2", stripped
        ):
            continue
        if re.fullmatch(r"Systems Modeling Language v2\.1, Beta 2, Part 2\s+\d+", stripped):
            continue
        if stripped:
            result.append(stripped)
    return result


def clean_lines(lines: list[str]) -> list[str]:
    cleaned = []
    for line in lines:
        if line == "(none)":
            continue
        if line.startswith("In addition to the inherited rules"):
            continue
        cleaned.append(line)
    return cleaned


def list_references(lines: list[str]) -> list[str]:
    result = []
    for line in lines:
        match = re.match(r"^\s*(?:[•·]\s*)?([A-Za-z][A-Za-z0-9_]*)\b", line)
        if not match:
            continue
        name = match.group(1)
        if (
            name.endswith(("_Init", "_Factory", "_Mapping"))
            or name
            in {"Mapping", "Factory", "Initializer", "UniqueMapping", "MainMapping"}
        ) and name not in result:
            result.append(name)
    return result


def operation_specs(lines: list[str]) -> list[dict]:
    operations = []
    current: dict | None = None
    for line in lines:
        match = OPERATION_RE.match(line)
        if match:
            current = {
                "owner": match.group("owner"),
                "name": match.group("name"),
                "signature": match.group("rest").strip(),
                "body": [],
            }
            operations.append(current)
            continue
        if current and line.strip() and not line.startswith(("In addition", "Applicable")):
            current["body"].append(line.strip())
    for operation in operations:
        operation["body"] = "\n".join(operation["body"]).strip()
        operation["dependencies"] = sorted(
            set(DEPENDENCY_RE.findall(operation["body"]))
        )
        operation["abstract"] = "{abstract}" in operation["signature"]
    return operations


def target_metaclass(lines: list[str]) -> str | None:
    target_lines = labelled_content(lines, "Mapping Target")
    if target_lines:
        return target_lines[0].split()[-1]
    for line in lines:
        match = ASSOCIATION_TO_RE.match(line)
        if match:
            return match.group(1)
    for line in lines:
        match = CREATE_TO_RE.match(line)
        if match:
            return match.group(1)
    return None


def normalized_text(lines: list[str]) -> str:
    return "\n".join(
        line.strip()
        for line in lines
        if line.strip()
        and not line.strip().startswith("Systems Modeling Language v2.1")
        and not re.fullmatch(
            r"\d+\s+Systems Modeling Language v2\.1, Beta 2, Part 2",
            line.strip(),
        )
    ).strip()


def unit_kind(name: str) -> str:
    if name.endswith("_Init"):
        return "initializer"
    if name.endswith("_Factory"):
        return "factory"
    return "mapping"


def mapping_kind(lines: list[str], general: list[str]) -> str:
    general_text = " ".join(general)
    if "MainMapping" in general_text:
        return "main"
    if "UniqueMapping" in general_text:
        return "unique"
    if "Mapping" in general:
        return "regular"
    return "mapping"


def resolve_mapping_kinds(requirements: list[dict]) -> None:
    by_name: dict[str, list[dict]] = defaultdict(list)
    for requirement in requirements:
        if requirement["type"] == "mapping-unit":
            by_name[requirement["name"]].append(requirement)
    for _ in range(len(by_name) + 1):
        changed = False
        for name, definitions in by_name.items():
            candidate_kinds = {
                candidate["kind"]
                for candidate in definitions
                if candidate["kind"] in {"regular", "unique", "main"}
            }
            if not candidate_kinds:
                inherited = set()
                for definition in definitions:
                    for parent in definition["details"]["general_mappings"]:
                        for candidate in by_name.get(parent, []):
                            if candidate["kind"] in {"regular", "unique", "main"}:
                                inherited.add(candidate["kind"])
                if "main" in inherited:
                    candidate_kinds = {"main"}
                elif "unique" in inherited:
                    candidate_kinds = {"unique"}
                elif "regular" in inherited:
                    candidate_kinds = {"regular"}
            if candidate_kinds:
                resolved = (
                    "main"
                    if "main" in candidate_kinds
                    else "unique"
                    if "unique" in candidate_kinds
                    else "regular"
                )
                for definition in definitions:
                    if definition["kind"] != resolved:
                        definition["kind"] = resolved
                        changed = True
        if not changed:
            break
    for definitions in by_name.values():
        for definition in definitions:
            if definition["kind"] == "mapping":
                definition["kind"] = "regular"


def build_unit_requirement(
    heading: dict,
    section: list[dict],
    duplicate_names: dict[str, list[str]],
) -> dict:
    lines = section_lines(section)
    name = heading["name"]
    kind = unit_kind(name)
    general_label = "General Mappings" if kind == "mapping" else "General Classes"
    general = list_references(labelled_content(lines, general_label))
    source = clean_lines(labelled_content(lines, "Mapping Source"))
    target = target_metaclass(lines)
    filters = clean_lines(labelled_content(lines, "Applicable filters"))
    owned = list_references(labelled_content(lines, "Owned Mappings"))
    operations_label = "Mapping rules" if kind == "mapping" else "Operations"
    operations = operation_specs(labelled_content(lines, operations_label))
    body = normalized_text(lines)
    dependencies = sorted(
        (set(general) | set(owned) | set(DEPENDENCY_RE.findall(body)))
        - {name}
    )
    blockers = sorted(
        set(match.group(0).lower() for match in BLOCKER_RE.finditer(body))
    )
    blocked = any(
        "not specified" in item or "SYSML21-542" in item for item in blockers
    )
    status = "blocked-specification" if blocked else "partial"
    source_locator = (
        f"PDF page {heading['row']['page']}, extracted line "
        f"{heading['row']['page_line']}"
    )
    identity = heading["clause"]
    return {
        "id": requirement_id(f"{kind}-unit", identity),
        "clause": heading["clause"],
        "name": name,
        "kind": kind if kind != "mapping" else mapping_kind(lines, general),
        "source": {
            "path": "SysML-v2-Release/doc/2b-SysML_v1_to_v2_Transformation.pdf",
            "locator": source_locator,
            "table": None,
        },
        "type": f"{kind}-unit",
        "dimension": "transformation",
        "details": {
            "source_type": " ".join(source) if source else None,
            "target_type": target,
            "general_mappings": general,
            "owned_mappings": owned,
            "dependencies": dependencies,
            "qualifiers": sorted(
                set(
                    re.findall(
                        r"getMapped\([^)]*,\s*([^)]+)\)",
                        body,
                    )
                )
            ),
            "filters": "\n".join(filters) if filters else None,
            "operations": operations,
            "duplicate_occurrences": duplicate_names.get(name, []),
            "blocked_markers": blockers,
            "specification_text": body,
        },
        "evidence_expectations": [
            "A positive abstract-model fixture independently reviewed against the PDF OCL.",
            "A negative/filter fixture where the rule has an applicable filter.",
            "Canonical target properties, ownership, references, and multiplicities validated.",
            "Dependency and property-rule evidence linked to this clause-qualified requirement ID.",
        ],
        "status": status,
        "status_reviewed": True,
        "status_reason": (
            "The pinned PDF does not specify this transformation unit."
            if blocked
            else (
                "The contract-driven evaluator executes this unit and records "
                "operation completeness, but independent PDF-reviewed target facts "
                "do not yet establish semantic conformance."
            )
        ),
        "implementation_evidence": (
            []
            if blocked
            else [
                "crates/syssur-migrate/src/evaluator.rs",
                "cargo test -p syssur-migrate --lib evaluator::tests",
            ]
        ),
    }


def body_slice(rows: list[dict], start_exact: str, end_exact: str | None) -> list[dict]:
    start = next(
        index
        for index, row in enumerate(rows)
        if index >= locate_body(rows) and row["text"].strip() == start_exact
    )
    if end_exact is None:
        return rows[start:]
    end = next(
        index
        for index in range(start + 1, len(rows))
        if rows[index]["text"].strip() == end_exact
    )
    return rows[start:end]


def foundation_requirements(rows: list[dict]) -> list[dict]:
    overview = body_slice(rows, "7.2.1 Overview", "7.2.2 Foundational class specifications")
    overview_text = normalized_text(section_lines(overview))
    result = [
        {
            "id": requirement_id("foundation", "7.2.1"),
            "clause": "7.2.1",
            "name": "Foundations overview",
            "kind": "foundation",
            "source": {
                "path": "SysML-v2-Release/doc/2b-SysML_v1_to_v2_Transformation.pdf",
                "locator": f"PDF page {overview[0]['page']}",
                "table": None,
            },
            "type": "foundation-requirement",
            "dimension": "runtime-semantics",
            "details": {"specification_text": overview_text},
            "evidence_expectations": [
                "Transformation runtime tests for explicit, unique, and implicit dispatch."
            ],
            "status": "unsupported",
            "status_reviewed": True,
            "status_reason": "Normative runtime behavior is inventoried but not yet verified.",
        }
    ]
    for name, summary in FOUNDATION_CONCEPTS:
        clause = {
            "UniqueMapping": "7.2.2.1",
            "Factory": "7.2.2.2",
            "Mapping": "7.2.2.3",
            "MainMapping": "7.2.2.4",
            "Initializer": "7.2.2.5",
        }[name]
        section_start = f"{clause} {name}"
        next_clause = (
            next(
                candidate
                for candidate in (
                    f"{c} {n}"
                    for c, n in (
                        ("7.2.2.2", "Factory"),
                        ("7.2.2.3", "Mapping"),
                        ("7.2.2.4", "MainMapping"),
                        ("7.2.2.5", "Initializer"),
                    )
                )
                if candidate > section_start
            )
            if name != "Initializer"
            else "7.3 Mapping Helper and Library"
        )
        section = body_slice(rows, section_start, next_clause)
        result.append(
            {
                "id": requirement_id("foundation-class", clause),
                "clause": clause,
                "name": name,
                "kind": "foundation",
                "source": {
                    "path": "SysML-v2-Release/doc/2b-SysML_v1_to_v2_Transformation.pdf",
                    "locator": f"PDF page {section[0]['page']}",
                    "table": None,
                },
                "type": "foundation-class",
                "dimension": "runtime-semantics",
                "details": {
                    "summary": summary,
                    "specification_text": normalized_text(section_lines(section)),
                },
                "evidence_expectations": [
                    "Independent runtime tests cover the normative identity and dispatch contract.",
                    "No mapping implementation can bypass this foundation class semantics.",
                ],
                "status": "unsupported",
                "status_reviewed": True,
                "status_reason": "Normative runtime class is inventoried but not yet verified.",
            }
        )
    return result


def helper_requirements(rows: list[dict]) -> list[dict]:
    section = body_slice(rows, "7.3.1 Helper", "7.3.2 SysML v1 Library")
    lines = section_lines(section)
    starts = [
        index
        for index, line in enumerate(lines)
        if HELPER_OPERATION_RE.match(line)
    ]
    requirements = []
    for position, start in enumerate(starts):
        end = starts[position + 1] if position + 1 < len(starts) else len(lines)
        match = HELPER_OPERATION_RE.match(lines[start])
        assert match
        name = match.group(1)
        body = normalized_text(lines[start:end])
        blocked = "implementation-specific" in body
        requirements.append(
            {
                "id": requirement_id("helper-operation", name),
                "clause": "7.3.1",
                "name": name,
                "kind": "helper",
                "source": {
                    "path": "SysML-v2-Release/doc/2b-SysML_v1_to_v2_Transformation.pdf",
                    "locator": (
                        f"PDF page {section[start]['page']}, extracted line "
                        f"{section[start]['page_line']}"
                    ),
                    "table": None,
                },
                "type": "helper-operation",
                "dimension": "runtime-semantics",
                "details": {
                    "signature": lines[start].strip(),
                    "implementation_specific": blocked,
                    "specification_text": body,
                },
                "evidence_expectations": [
                    "Helper result and failure behavior are covered independently.",
                    "All consumers use the shared helper semantics.",
                ],
                "status": "unsupported",
                "status_reviewed": True,
                "status_reason": (
                    "The PDF leaves this helper implementation-specific, so a reviewed "
                    "deterministic policy is required."
                    if blocked
                    else "Helper semantics are inventoried but no implementation evidence is claimed."
                ),
            }
        )
    return requirements


def library_requirements(rows: list[dict]) -> list[dict]:
    section = body_slice(rows, "7.3.2 SysML v1 Library", "7.4 Initializers")
    lines = section_lines(section)
    members = []
    for index, line in enumerate(lines):
        match = LIBRARY_MEMBER_RE.match(line) or ENUM_RE.match(line)
        if match:
            if LIBRARY_MEMBER_RE.match(line):
                member_type, name = match.groups()
            else:
                member_type, name = "enumeration", match.group(1)
            members.append((index, member_type, name.replace("'", "")))
    requirements = []
    for position, (start, member_type, name) in enumerate(members):
        end = (
            members[position + 1][0]
            if position + 1 < len(members)
            else len(lines)
        )
        qualified_name = (
            f"SysMLv1Library::Enumerations::{name}"
            if member_type == "enumeration"
            else f"SysMLv1Library::{name}"
        )
        requirements.append(
            {
                "id": requirement_id("v1-library-member", qualified_name),
                "clause": "7.3.2",
                "name": qualified_name,
                "kind": "library-member",
                "source": {
                    "path": "SysML-v2-Release/doc/2b-SysML_v1_to_v2_Transformation.pdf",
                    "locator": f"PDF page {section[start]['page']}",
                    "table": None,
                },
                "type": "v1-library-member",
                "dimension": "library",
                "details": {
                    "member_type": member_type,
                    "specification_text": normalized_text(lines[start:end]),
                },
                "evidence_expectations": [
                    "A hash-locked .sysml library element has the exact qualified name.",
                    "The library parses, validates, and round-trips canonically.",
                    "No Syssur ambient metadata substitutes for this library member.",
                ],
                "status": "unsupported",
                "status_reviewed": True,
                "status_reason": "Exact Clause 7.3.2 library member has not yet been validated.",
            }
        )
    return requirements


def specification_gaps(rows: list[dict]) -> list[dict]:
    result = []
    body_start = locate_body(rows)
    for index, row in enumerate(rows[body_start:], body_start):
        if not BLOCKER_RE.search(row["text"]):
            continue
        marker = BLOCKER_RE.search(row["text"]).group(0)
        clause = ""
        for candidate in reversed(rows[max(body_start, index - 40) : index + 1]):
            match = CLAUSE_HEADING_RE.match(candidate["text"])
            if match:
                clause = match.group(1)
                break
        result.append(
            {
                "id": requirement_id(
                    "specification-gap", f"{row['page']}:{row['page_line']}:{marker}"
                ),
                "clause": clause or "7",
                "marker": marker,
                "page": row["page"],
                "line": row["page_line"],
                "context": row["text"].strip(),
            }
        )
    return result


def build_inventory(release_dir: Path = DEFAULT_RELEASE_DIR) -> dict:
    release_dir = release_dir.resolve()
    pdf_path = release_dir / "doc" / DEFAULT_PDF.name
    if not pdf_path.is_file():
        raise FileNotFoundError(f"missing pinned Part 2b PDF: {pdf_path}")
    rows = extract_pdf_lines(pdf_path)
    headings = heading_rows(rows)
    by_name: dict[str, list[str]] = defaultdict(list)
    for heading in headings:
        by_name[heading["name"]].append(heading["clause"])
    requirements = foundation_requirements(rows) + helper_requirements(rows)
    requirements += library_requirements(rows)
    for position, heading in enumerate(headings):
        end = (
            headings[position + 1]["index"]
            if position + 1 < len(headings)
            else len(rows)
        )
        requirements.append(
            build_unit_requirement(
                heading,
                rows[heading["index"] : end],
                {name: clauses for name, clauses in by_name.items() if len(clauses) > 1},
            )
        )
    resolve_mapping_kinds(requirements)
    release_revision = git(release_dir, "rev-parse", "HEAD")
    if not release_revision:
        raise ValueError(f"release directory is not a Git checkout: {release_dir}")
    toolkit = derive_toolkit()
    part2a_requirements = REPO_ROOT / "tools" / "omg-conformance" / "part2a_requirements.json"
    v1_library = (
        REPO_ROOT / "crates" / "syssur-migrate" / "sysml_v1_library.sysml"
    )
    revision = {
        "release": release_revision,
        "release_pdf": {
            "path": relative(pdf_path),
            "sha256": sha256(pdf_path),
        },
        "toolkit": toolkit["revision"],
        "part2a_requirements_sha256": (
            sha256(part2a_requirements) if part2a_requirements.is_file() else None
        ),
        "canonical_model_sha256": sha256(
            REPO_ROOT / "crates" / "syssur-model" / "src" / "canonical.rs"
        ),
        "canonical_metamodel_sha256": sha256(
            REPO_ROOT / "crates" / "syssur-lang" / "src" / "canonical.rs"
        ),
        "sysml_v1_library_sha256": (
            sha256(v1_library) if v1_library.is_file() else None
        ),
        "generator_version": GENERATOR_VERSION,
    }
    unit_counts = Counter(
        f"{requirement['clause'].split('.')[0]}.{requirement['clause'].split('.')[1]}"
        for requirement in requirements
        if requirement["type"]
        in {"initializer-unit", "factory-unit", "mapping-unit"}
    )
    unit_names = {
        requirement["name"]
        for requirement in requirements
        if requirement["type"]
        in {"initializer-unit", "factory-unit", "mapping-unit"}
    }
    foundation_names = {
        "Mapping",
        "UniqueMapping",
        "MainMapping",
        "Factory",
        "Initializer",
    }
    missing_dependencies = sorted(
        {
            dependency
            for requirement in requirements
            for dependency in requirement.get("details", {}).get("dependencies", [])
            if dependency not in unit_names and dependency not in foundation_names
        }
    )
    inventory = {
        "schema_version": SCHEMA_VERSION,
        "scope": "Full OMG SysML v1 to SysML v2 transformation conformance, Part 2b.",
        "scope_note": (
            "Inventory is not a conformance claim. Named units are partial because "
            "the contract evaluator executes their operation surface and records "
            "unsupported OCL fragments; the pinned PDF's unspecified units remain "
            "blocked-specification."
        ),
        "revision": revision,
        "expected_named_units": 903,
        "named_unit_counts": dict(unit_counts),
        "duplicate_name_cross_index": {
            name: clauses
            for name, clauses in sorted(by_name.items())
            if len(clauses) > 1
        },
        "requirements": requirements,
        "specification_gaps": specification_gaps(rows),
        "manual_extraction_gaps": list(MANUAL_EXTRACTION_GAPS),
    }
    inventory["crosschecks"] = {
        "valid": not validate_inventory(inventory),
        "named_units": sum(unit_counts.values()),
        "unique_named_units": len(by_name),
        "helper_operations": sum(
            requirement["type"] == "helper-operation"
            for requirement in requirements
        ),
        "library_members": sum(
            requirement["type"] == "v1-library-member"
            for requirement in requirements
        ),
        "blocked_units": sum(
            requirement["status"] == "blocked-specification"
            for requirement in requirements
        ),
        "partial_units": sum(
            requirement["status"] == "partial"
            for requirement in requirements
        ),
        "specification_gap_markers": len(inventory["specification_gaps"]),
        "missing_dependency_names": missing_dependencies,
        "missing_dependency_count": len(missing_dependencies),
    }
    return inventory


def validate_inventory(inventory: dict) -> list[str]:
    errors = []
    requirements = inventory.get("requirements", [])
    ids = [requirement.get("id") for requirement in requirements]
    duplicate_ids = [item for item, count in Counter(ids).items() if count > 1]
    if duplicate_ids:
        errors.append(f"duplicate requirement IDs: {duplicate_ids}")
    units = [
        requirement
        for requirement in requirements
        if requirement.get("type")
        in {"initializer-unit", "factory-unit", "mapping-unit"}
    ]
    if len(units) != inventory.get("expected_named_units"):
        errors.append(
            f"expected {inventory.get('expected_named_units')} named units, got {len(units)}"
        )
    counts = Counter(
        ".".join(requirement["clause"].split(".")[:2])
        for requirement in units
    )
    if dict(counts) != EXPECTED_UNIT_COUNTS:
        errors.append(
            f"named unit counts differ: expected {EXPECTED_UNIT_COUNTS}, got {dict(counts)}"
        )
    if len({requirement["name"] for requirement in units}) != 901:
        errors.append("expected 901 unique mapping names")
    expected_duplicate_names = {
        "ChangeTriggerReferenceUsage_Mapping",
        "TimeTriggerReferenceUsage_Mapping",
    }
    if set(inventory.get("duplicate_name_cross_index", {})) != expected_duplicate_names:
        errors.append("duplicate-name cross-index differs from the pinned PDF")
    for requirement in requirements:
        if requirement.get("status") not in ALLOWED_STATUSES:
            errors.append(
                f"{requirement.get('id')}: invalid status {requirement.get('status')}"
            )
        if not requirement.get("status_reviewed"):
            errors.append(f"{requirement.get('id')}: unreviewed status")
        if not requirement.get("source", {}).get("path"):
            errors.append(f"{requirement.get('id')}: missing source path")
        if not requirement.get("source", {}).get("locator"):
            errors.append(f"{requirement.get('id')}: missing source locator")
        if not requirement.get("evidence_expectations"):
            errors.append(f"{requirement.get('id')}: missing evidence expectations")
        if requirement.get("type") in {
            "initializer-unit",
            "factory-unit",
            "mapping-unit",
        }:
            details = requirement.get("details", {})
            if not details.get("specification_text"):
                errors.append(f"{requirement.get('id')}: empty specification text")
            if not details.get("target_type"):
                errors.append(f"{requirement.get('id')}: missing target metaclass")
            if requirement.get("status") == "partial" and not requirement.get(
                "implementation_evidence"
            ):
                errors.append(
                    f"{requirement.get('id')}: partial unit has no implementation evidence"
                )
    if inventory["revision"].get("release") != "15e8a465123a86a928d0021febdcaddcd8294679":
        errors.append("release revision is not the pinned Part 2b baseline")
    if not inventory["revision"].get("sysml_v1_library_sha256"):
        errors.append("SysMLv1Library artifact hash is missing")
    return errors


def render_report(inventory: dict) -> str:
    counts = Counter(
        requirement["type"] for requirement in inventory["requirements"]
    )
    statuses = Counter(
        requirement["status"] for requirement in inventory["requirements"]
    )
    lines = [
        "# OMG Part 2b normative requirements inventory",
        "",
        "> This inventory is not a conformance claim.",
        "",
        f"- Release revision: `{inventory['revision']['release']}`",
        f"- Part 2b PDF SHA-256: `{inventory['revision']['release_pdf']['sha256']}`",
        f"- Toolkit revision: `{inventory['revision']['toolkit']}`",
        f"- Named units: **{inventory['crosschecks']['named_units']}** "
        f"({inventory['crosschecks']['unique_named_units']} unique names)",
        f"- Helper operations: **{inventory['crosschecks']['helper_operations']}**",
        f"- `SysMLv1Library` members: **{inventory['crosschecks']['library_members']}**",
        f"- Specification gap markers: **{inventory['crosschecks']['specification_gap_markers']}**",
        f"- Blocked named units: **{inventory['crosschecks']['blocked_units']}**",
        f"- Referenced names absent from the 903-unit contract: "
        f"**{inventory['crosschecks']['missing_dependency_count']}**",
        "",
        "## Clause counts",
        "",
        "| Clause | Units |",
        "| --- | ---: |",
    ]
    for clause, count in sorted(inventory["named_unit_counts"].items()):
        lines.append(f"| {clause} | {count} |")
    lines.extend(["", "## Requirement types", ""])
    for item_type, count in sorted(counts.items()):
        lines.append(f"- `{item_type}`: {count}")
    lines.extend(["", "## Statuses", ""])
    for status, count in sorted(statuses.items()):
        lines.append(f"- `{status}`: {count}")
    lines.extend(["", "## Duplicate-name cross-index", ""])
    for name, clauses in inventory["duplicate_name_cross_index"].items():
        lines.append(f"- `{name}`: {', '.join(clauses)}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--release-dir", type=Path, default=DEFAULT_RELEASE_DIR)
    parser.add_argument("--output", type=Path, default=DEFAULT_INVENTORY)
    parser.add_argument("--report", type=Path, default=DEFAULT_REPORT)
    parser.add_argument(
        "--check",
        action="store_true",
        help="fail if the checked-in inventory differs from regenerated output",
    )
    args = parser.parse_args()
    inventory = build_inventory(args.release_dir)
    errors = validate_inventory(inventory)
    if errors:
        for error in errors:
            print(f"ERROR: {error}")
        return 1
    rendered = canonical_json(inventory)
    report = render_report(inventory)
    if args.check:
        if not args.output.is_file():
            print(f"missing generated inventory: {args.output}")
            return 1
        if args.output.read_text(encoding="utf-8") != rendered:
            print(f"generated inventory is stale: {args.output}")
            return 1
        return 0
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(rendered, encoding="utf-8")
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(report, encoding="utf-8")
    print(
        f"wrote {args.output} with {len(inventory['requirements'])} requirements "
        f"and {inventory['crosschecks']['named_units']} named units"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

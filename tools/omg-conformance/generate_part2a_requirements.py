#!/usr/bin/env python3
"""Generate the revision-pinned Part 2a normative requirements inventory.

Phase 0 only: this inventories requirements and independently records source
drift checks.  It deliberately makes no implementation-conformance claim.
"""

from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter, defaultdict
from pathlib import Path

try:
    from abstract_phase1_evidence import apply_evidence as apply_phase1_abstract_evidence
    from audit_identity import derive_toolkit, git, sha256
    from generate_production_coverage import SOURCES, parse_source
    from graphical_notation_evidence import apply_evidence as apply_graphical_evidence
except ModuleNotFoundError:
    from .abstract_phase1_evidence import apply_evidence as apply_phase1_abstract_evidence
    from .audit_identity import derive_toolkit, git, sha256
    from .generate_production_coverage import SOURCES, parse_source
    from .graphical_notation_evidence import apply_evidence as apply_graphical_evidence

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"
DEFAULT_INVENTORY = Path(__file__).with_name("part2a_requirements.json")
DEFAULT_REPORT = Path("target/omg-conformance/part2a_requirements.md")
GENERATOR_VERSION = "1.3.0"
SCHEMA_VERSION = 1
ALLOWED_STATUSES = (
    "verified",
    "blocked-upstream",
    "partial",
    "unsupported",
    "not-applicable",
)

PDF_HEADING_RE = re.compile(
    r"^\s*(8\.3\.\d+(?:\.\d+)?)\s+([A-Z][A-Za-z0-9_]*)\s*$"
)
CLAUSE_HEADING_RE = re.compile(r"^\s*(\d+(?:\.\d+)+)\s+.+$")
ATTRIBUTE_RE = re.compile(
    r"^\s*(/)?([A-Za-z][A-Za-z0-9_]*)\s*:\s*([A-Za-z][A-Za-z0-9_:]*(?:\(\))?)"
    r"\s*(?:\[(\d+\.\.(?:\d+|\*)|\d+)\])?\s*(.*)$"
)
LITERAL_RE = re.compile(r"'([^']*)'")
STEREOTYPE_RE = re.compile(r"«([^»]+)»")
IMAGE_RE = re.compile(
    r'<img\s+src="images/([^"]+)"\s+width="([^"]+)"\s*>'
)
GENERAL_CLASS_RE = re.compile(r"^[A-Za-z][A-Za-z0-9_:<>]*$")
CHECK_NAME_RE = re.compile(r"\b((?:check|derive|validate)[A-Z][A-Za-z0-9_]*)\b")
STANDARD_VIEW_RE = re.compile(
    r"^\s*view\s+def(?:\s+<[^>]+>)?\s+([A-Za-z][A-Za-z0-9_]*)\b"
)


def canonical_json(data: dict) -> str:
    return json.dumps(data, indent=2, sort_keys=False, ensure_ascii=False) + "\n"


def relative(path: Path, root: Path = REPO_ROOT) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


def requirement_id(dimension: str, requirement_type: str, identity: str) -> str:
    raw = "\0".join((dimension, requirement_type, identity)).encode()
    return f"P2A-{hashlib.sha256(raw).hexdigest()[:20].upper()}"


def source(path: Path, locator: str, table: str | None = None) -> dict:
    return {
        "path": relative(path),
        "locator": locator,
        "table": table,
    }


def make_requirement(
    *,
    clause: str,
    dimension: str,
    requirement_type: str,
    identity: str,
    source_ref: dict,
    evidence: list[str],
    details: dict | None = None,
) -> dict:
    result = {
        "id": requirement_id(dimension, requirement_type, identity),
        "clause": clause,
        "source": source_ref,
        "dimension": dimension,
        "type": requirement_type,
        "evidence_expectations": evidence,
        "status": "unsupported",
        "status_reviewed": True,
        "status_reason": (
            "Phase 0 inventories the normative obligation; no conformance verdict "
            "is assigned in this phase."
        ),
    }
    if details:
        result["details"] = details
    return result


def apply_phase1_evidence(requirements: list[dict]) -> None:
    """Record only the narrow Phase 1 evidence actually exercised by Syssur."""
    for requirement in requirements:
        details = requirement.get("details", {})
        editable_property = (
            requirement["type"] in {"metaclass-property", "metaclass-relationship"}
            and details.get("derived") is False
        )
        if requirement["type"] == "concrete-metaclass" or editable_property:
            requirement["status"] = "partial"
            requirement["status_reviewed"] = True
            requirement["status_reason"] = (
                "The Phase 1 generic canonical CRUD layer can create/read, validate, "
                "update, and delete this metaclass or non-derived property. This is "
                "not evidence for all normative derivations, text edits, validation "
                "constraints, or interchange semantics."
            )
            requirement["implementation_evidence"] = [
                {
                    "id": "phase1-canonical-metaclass-property-crud",
                    "tests": [
                        "crates/syssur-lang/src/canonical.rs::canonical::tests::schema_covers_every_catalogued_concrete_metaclass_and_editable_property",
                        "crates/syssur-lang/src/canonical.rs::canonical::tests::generic_crud_round_trips_every_editable_property",
                    ],
                    "scope": (
                        "Toolkit concrete-metaclass/property catalog, schema-aware "
                        "CRUD readback, cardinality/type/reference validation, and "
                        "transactional delete/read invariants."
                    ),
                }
            ]


def apply_phase5_evidence(requirements: list[dict]) -> None:
    """Record only independently passing official KPAR package evidence."""
    for requirement in requirements:
        if requirement["type"] != "kpar-project-archive":
            continue
        requirement["status"] = "verified"
        requirement["status_reviewed"] = True
        requirement["status_reason"] = (
            "All ten pinned official KPAR archives import with exact model-file "
            "roots, project/index/checksum metadata, normative metamodel URI, "
            "homogeneous extensions, and a metadata-preserving semantic model "
            "re-export. Unsafe/corrupt archive cases are rejected."
        )
        requirement["implementation_evidence"] = [
            {
                "id": "phase5-official-kpar-package-conformance",
                "tests": [
                    "crates/syssur-lang/tests/interchange_phase5.rs::all_official_kpars_enforce_metadata_roots_and_round_trip",
                    "crates/syssur-lang/tests/interchange_phase5.rs::kpar_rejects_path_confusion_unsupported_compression_and_oversize",
                ],
                "scope": (
                    "Official archive corpus, complete metadata and checksum sets, "
                    "root-index enforcement, homogeneous roots, ZIP/path/size "
                    "bounds, and KPAR/model/KPAR semantic round trip."
                ),
            }
        ]


def apply_phase4_evidence(
    requirements: list[dict], registered_checks: set[str]
) -> None:
    """Apply only exact-rule semantic cases with positive and violating evidence."""
    cases_path = Path(__file__).with_name("semantic_phase4_cases.json")
    registry = json.loads(cases_path.read_text(encoding="utf-8"))
    cases = registry.get("cases", [])
    by_rule = {case["rule"]: case for case in cases}
    if len(by_rule) != len(cases):
        raise ValueError("Phase 4 evidence registry has duplicate rule names")
    unknown_rules = sorted(set(by_rule) - registered_checks)
    if unknown_rules:
        raise ValueError(
            "Phase 4 evidence registry has unregistered rule names: "
            f"{unknown_rules}"
        )
    requirements_by_id = {item["id"]: item for item in requirements}
    addressed: set[str] = set()
    for rule, case in sorted(by_rule.items()):
        requirement_ids = case.get("requirement_ids", [])
        if not requirement_ids:
            raise ValueError(f"Phase 4 rule {rule} has no requirement ID")
        for requirement_id_value in requirement_ids:
            requirement = requirements_by_id.get(requirement_id_value)
            if requirement is None:
                raise ValueError(
                    f"Phase 4 rule {rule} addresses unknown requirement "
                    f"{requirement_id_value}"
                )
            details = requirement.get("details", {})
            actual_rule = details.get("constraint") or details.get(
                "semantic_constraint"
            )
            if actual_rule != rule:
                raise ValueError(
                    f"Phase 4 requirement {requirement_id_value} is for "
                    f"{actual_rule}, not {rule}"
                )
            addressed.add(requirement_id_value)
            requirement["status"] = "verified"
            requirement["status_reviewed"] = True
            requirement["status_reason"] = (
                "An independent legal fixture and a separate violating fixture "
                "exercise this exact registered normative rule through Syssur's "
                "syntax/semantic diagnostic dispatch. This verifies only the "
                "bounded rule dispatch contract, not all semantics in the "
                "owning clause."
            )
            requirement["implementation_evidence"] = [
                {
                    "id": "phase4-exact-normative-rule",
                    "tests": [registry["harness"]],
                    "scope": (
                        "Exact rule identity, independent positive model with no "
                        "error, independent violating model, and source-attributed "
                        "diagnostic from the registered syntax or semantic pass."
                    ),
                    "registry": "tools/omg-conformance/semantic_phase4_cases.json",
                    "rule": rule,
                }
            ]
    if not addressed:
        raise ValueError("Phase 4 evidence registry addressed no requirements")


def apply_phase3_evidence(requirements: list[dict]) -> None:
    """Record the exact graphical standard-view policies."""
    verified_views = {
        "GeneralView",
        "InterconnectionView",
        "ActionFlowView",
        "StateTransitionView",
        "SequenceView",
        "GeometryView",
        "GridView",
        "BrowserView",
    }
    for requirement in requirements:
        if (
            requirement["type"] != "standard-view"
            or requirement.get("details", {}).get("view") not in verified_views
        ):
            continue
        requirement["status"] = "verified"
        requirement["status_reviewed"] = True
        requirement["status_reason"] = (
            "The exact normative StandardViewDefinitions name is checked against "
            "scene construction, native notation IR, allowed and forbidden node/"
            "edge policies, scope/expose filtering, and SVG structure."
        )
        requirement["implementation_evidence"] = [
            {
                "id": "phase3-standard-view-graphical-policy",
                "tests": [
                    "crates/syssur-export/tests/graphical_notation_conformance.rs::standard_views_enforce_allowed_and_forbidden_nodes_and_edges",
                    "crates/syssur-export/tests/graphical_notation_conformance.rs::expose_scope_and_relationship_filter_are_not_bypassed",
                    "crates/syssur-export/tests/graphical_notation_conformance.rs::native_scene_and_svg_preserve_exact_graphical_structure",
                ],
                "scope": (
                    "Independent pinned StandardViewDefinitions source identity, "
                    "exact view kind, expose scope, metaclass and relationship "
                    "allow/deny policy, native scene structure, and SVG nodes/"
                    "edges/compartments."
                ),
            }
        ]


def apply_phase6_evidence(requirements: list[dict]) -> None:
    """Record passing library facts without hiding exact XMI blockers."""
    blockers = json.loads(
        Path(__file__)
        .with_name("library_phase6_blockers.json")
        .read_text(encoding="utf-8")
    )
    for requirement in requirements:
        if requirement["type"] != "library-representation":
            continue
        requirement["status"] = "partial"
        requirement["status_reviewed"] = True
        requirement["status_reason"] = (
            "All 94 bundled text sources exactly match the pinned release and "
            "the official-only corpus resolves with zero diagnostics. Root "
            "UUIDs, KPAR union semantics, cache revision inputs, Clause 9 "
            "coverage pass. The exact prepared-library ambient canonical "
            "blocker and every base/implied XMI UUID and canonical-semantic "
            "blocker remain pinned for the release/toolkit pair."
        )
        requirement["implementation_evidence"] = [
            {
                "id": "phase6-official-library-conformance",
                "tests": [
                    "crates/syssur-lang/tests/library_phase6.rs::official_library_sources_metadata_and_diagnostics_are_exact",
                    "crates/syssur-lang/tests/library_phase6.rs::official_uuid_roots_and_ambient_blocker_are_exact",
                    "crates/syssur-lang/tests/library_phase6.rs::all_text_xmi_and_kpar_pathways_have_an_exact_blocker_report",
                    "crates/syssur-lang/src/tests/stdlib_interchange.rs::prepared_stdlib_cache_key_invalidates_every_revision_input",
                ],
                "scope": (
                    "94 exact release text identities, zero official diagnostics, "
                    "all Clause 9 domain roots, normative root UUIDs, 10 exact "
                    "KPAR package sources and aggregate canonical equivalence, "
                    "revision-keyed prepared caches, and the exact known "
                    "prepared-library ambient canonical blocker."
                ),
                "external_blockers": {
                    "release_revision": blockers["release_revision"],
                    "toolkit_revision": blockers["toolkit_revision"],
                    "official_prepared_canonical_blocker": blockers[
                        "official_prepared_canonical_blocker"
                    ],
                    "base_xmi_artifacts": len(blockers["base_xmi"]),
                    "implied_xmi_artifacts": len(blockers["implied_xmi"]),
                    "registry": "tools/omg-conformance/library_phase6_blockers.json",
                },
            }
        ]


def apply_phase2_evidence(requirements: list[dict]) -> None:
    """Apply only production cases that pass the executable Phase 2 harness."""
    cases_path = Path(__file__).with_name("textual_production_cases.json")
    blockers_path = Path(__file__).with_name("textual_production_blockers.json")
    cases = json.loads(cases_path.read_text(encoding="utf-8"))
    blockers = json.loads(blockers_path.read_text(encoding="utf-8"))
    blocker_by_key = {
        (
            item["grammar"],
            item["production"],
            item["alternative"],
        ): item["diagnostic"]
        for item in blockers["blockers"]
    }
    generated_by_key = {
        (
            item["grammar"],
            item["production"],
            item["alternative"],
        ): item
        for item in cases["cases"]
    }
    lexical_by_key = {
        (
            item["grammar"],
            item["production"],
            item["alternative"],
        ): item
        for item in cases["unsupported"]
        if item["production"]
        in {
            "RESERVED_KEYWORD",
            "RESERVED_SYMBOL",
            "WHITE_SPACE",
            "LINE_TEXT",
            "SINGLE_LINE_NOTE",
            "MULTILINE_NOTE",
        }
    }
    for requirement in requirements:
        if requirement["dimension"] != "textual-syntax":
            continue
        details = requirement.get("details", {})
        key = (
            details.get("grammar"),
            details.get("production"),
            details.get("alternative"),
        )
        if key in blocker_by_key:
            requirement["status"] = "unsupported"
            requirement["status_reviewed"] = True
            requirement["status_reason"] = (
                "The exact generated production-specific fixture reaches this "
                "alternative but fails parser/formatter evidence: "
                f"{blocker_by_key[key]}"
            )
            continue
        lexical = key in lexical_by_key
        if key not in generated_by_key and not lexical:
            requirement["status_reason"] = (
                "Phase 2 found no valid RootNamespace derivation for this "
                "production and no independent production fixture is registered."
            )
            continue
        requirement["status"] = "verified"
        requirement["status_reviewed"] = True
        requirement["status_reason"] = (
            "A production-specific fixture for this exact BNF alternative "
            "passes syntax AST, canonical AST, formatter round-trip, and "
            "canonical CRUD evidence."
            if not lexical
            else "The exact lexical alternative passes a dedicated independent "
            "recognition/reserved-name or whitespace/comment test."
        )
        tests = [
            "crates/syssur-lang/tests/textual_production_conformance.rs::textual_production_conformance::generated_textual_alternatives_parse_and_round_trip",
            "crates/syssur-lang/tests/textual_production_conformance.rs::textual_production_conformance::generated_sysml_alternatives_preserve_canonical_model_and_diagnostics",
        ]
        if lexical:
            tests = [
                "crates/syssur-lang/tests/textual_production_conformance.rs::textual_production_conformance::generated_lexical_alternatives_are_recognized_and_reserved_names_are_diagnosed"
            ]
        requirement["implementation_evidence"] = [
            {
                "id": "phase2-textual-production-harness",
                "tests": tests,
                "scope": (
                    "Pinned BNF identity, exact top-level alternative, syntax "
                    "AST, canonical model, formatter idempotence/AST stability, "
                    "CRUD and diagnostics."
                ),
            }
        ]


def extract_pdf_text(path: Path) -> tuple[str, dict]:
    pdftotext = shutil.which("pdftotext")
    if not pdftotext:
        raise FileNotFoundError("pdftotext is required for local PDF extraction")
    result = subprocess.run(
        [pdftotext, "-layout", str(path), "-"],
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if result.returncode:
        raise ValueError(
            f"pdftotext failed for {path}: "
            f"{result.stderr.decode(errors='replace').strip()}"
        )
    text = result.stdout.decode("utf-8", errors="strict")
    return text, {
        "path": relative(path),
        "sha256": sha256(path),
        "bytes": path.stat().st_size,
        "extractor": "pdftotext -layout",
    }


def locate_toolkit(revision: str) -> Path:
    explicit = os.environ.get("SYSSUR_TOOLKIT_DIR")
    candidates = [Path(explicit)] if explicit else []
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    candidates.extend(
        path
        for pattern in (
            "git/checkouts/sysml-toolkit-*/*",
            "git/checkouts/sysml-toolkit-*/*/",
        )
        for path in cargo_home.glob(pattern)
        if path.is_dir()
    )
    for candidate in sorted(set(candidates)):
        if git(candidate, "rev-parse", "HEAD") == revision:
            return candidate
    raise FileNotFoundError(
        f"pinned toolkit checkout {revision} is unavailable; run cargo fetch --locked"
    )


def parse_xmi_property_registry(path: Path) -> tuple[dict[str, dict], list[dict]]:
    text = path.read_text(encoding="utf-8")
    pattern = re.compile(
        r'    \(\n'
        r'        "([A-Za-z0-9_]+)",\n'
        r'        (true|false),\n'
        r'        &\[\n'
        r'(.*?)'
        r'        \],\n'
        r'    \)',
        re.S,
    )
    classes: dict[str, dict] = {}
    class_inputs: list[dict] = []
    for match in pattern.finditer(text):
        name, abstract, body = match.groups()
        props: dict[str, dict] = {}
        prop_pattern = re.compile(
            r'\(\s*"([A-Za-z0-9_]+)",\s*(\d+),\s*&\[(.*?)\]',
            re.S,
        )
        for prop_match in prop_pattern.finditer(body):
            prop, flags, redefiners = prop_match.groups()
            props[prop] = {
                "flags": int(flags),
                "derived": bool(int(flags) & 1),
                "optional": bool(int(flags) & 4),
                "has_default": bool(int(flags) & 2),
                "redefines": re.findall(r'"([^"]+)"', redefiners),
            }
        classes[name] = {"abstract": abstract == "true", "properties": props}
        class_inputs.append({"name": name, "abstract": abstract == "true"})
    if not classes:
        raise ValueError(f"no metaclasses found in generated registry {path}")
    return classes, class_inputs


def parse_const_strings(path: Path, constant: str) -> list[str]:
    text = path.read_text(encoding="utf-8")
    match = re.search(
        rf"pub const {re.escape(constant)}:\s*&\[&str\]\s*=\s*&\[(.*?)\];",
        text,
        re.S,
    )
    if not match:
        raise ValueError(f"missing {constant} in {path}")
    return sorted(set(re.findall(r'"([A-Za-z0-9_]+)"', match.group(1))))


def parse_ast_registry(path: Path) -> dict[str, list[str]]:
    text = path.read_text(encoding="utf-8")
    result: dict[str, list[str]] = {}
    for enum_name in (
        "MemberKind",
        "RelationshipDeclKind",
        "RequirementConstraintKind",
        "StateSubactionKind",
        "DefKind",
        "UsageKind",
        "PortionKind",
        "TriggerKind",
        "ValueKind",
        "ExprKind",
    ):
        match = re.search(
            rf"pub enum {enum_name}\s*\{{(.*?)^\}}", text, re.M | re.S
        )
        if not match:
            continue
        variants = set()
        for line in match.group(1).splitlines():
            candidate = re.match(r"\s*([A-Z][A-Za-z0-9_]*)\s*(?:\(|\{|,|$)", line)
            if candidate:
                variants.add(candidate.group(1))
        result[enum_name] = sorted(variants)
    return result


def pdf_lines_with_pages(text: str) -> list[tuple[int, str]]:
    rows: list[tuple[int, str]] = []
    for page_number, page in enumerate(text.split("\f"), 1):
        for line in page.splitlines():
            rows.append((page_number, line))
    return rows


def parse_pdf_sections(text: str) -> tuple[list[dict], list[dict], list[dict]]:
    rows = pdf_lines_with_pages(text)
    lines = [line for _, line in rows]
    starts = [i for i, line in enumerate(lines) if line.strip() == "8.3 Abstract Syntax"]
    ends = [i for i, line in enumerate(lines) if line.strip() == "8.4 Semantics"]
    if not starts or not ends:
        raise ValueError("Part 2a PDF is missing Clause 8.3 or 8.4")
    abstract = rows[starts[-1] : ends[-1]]

    sections: list[dict] = []
    current: dict | None = None
    for offset, (page_number, raw) in enumerate(abstract, starts[-1] + 1):
        match = PDF_HEADING_RE.match(raw)
        if match:
            current = {
                "clause": match.group(1),
                "name": match.group(2),
                "line": offset,
                "page": page_number,
                "lines": [],
            }
            sections.append(current)
        elif current is not None:
            current["lines"].append((offset, page_number, raw))

    constraints: list[dict] = []
    properties: list[dict] = []
    for section in sections:
        state = None
        for line_number, page_number, raw in section["lines"]:
            stripped = raw.strip()
            if stripped in {"General Classes", "Attributes", "Operations", "Constraints"}:
                state = stripped
                continue
            if state == "Attributes":
                match = ATTRIBUTE_RE.match(raw)
                if match:
                    properties.append(
                        {
                            "clause": section["clause"],
                            "owner": section["name"],
                            "name": match.group(2),
                            "derived": bool(match.group(1)),
                            "type": match.group(3),
                            "multiplicity": match.group(4),
                            "qualifiers": match.group(5).strip(),
                            "line": line_number,
                            "page": page_number,
                        }
                    )
            elif state == "Constraints" and CHECK_NAME_RE.fullmatch(stripped):
                constraints.append(
                    {
                        "clause": section["clause"],
                        "owner": section["name"],
                        "name": stripped,
                        "line": line_number,
                        "page": page_number,
                    }
                )

    return sections, properties, constraints


def parse_generalizations(section: dict) -> list[str]:
    state = None
    classes: list[str] = []
    for _, _, raw in section["lines"]:
        stripped = raw.strip()
        if stripped in {"General Classes", "Attributes", "Operations", "Constraints"}:
            state = stripped
            continue
        if state == "General Classes" and GENERAL_CLASS_RE.fullmatch(stripped):
            classes.append(stripped)
        if state and state != "General Classes":
            break
    return classes


def parse_bnf_requirements(
    sources: list[dict],
    release_dir: Path,
    existing_evidence: dict[str, list[str]],
) -> tuple[list[dict], dict]:
    requirements: list[dict] = []
    counts: Counter[str] = Counter()
    for inventory in sources:
        grammar_path = release_dir / inventory["file"]
        dimension = (
            "graphical-syntax"
            if inventory["id"] == "sysml-graphical"
            else "textual-syntax"
        )
        for production in inventory["productions"]:
            for alternative in production["alternatives"]:
                identity = alternative["id"]
                requirements.append(
                    make_requirement(
                        clause=alternative["clause"] or "8.2",
                        dimension=dimension,
                        requirement_type="bnf-production-alternative",
                        identity=identity,
                        source_ref=source(
                            grammar_path,
                            f"line {alternative['line']}; {identity}",
                        ),
                        evidence=[
                            "minimal positive syntax case",
                            "exact independent abstract-syntax oracle",
                            "representative negative or boundary case",
                            "update/delete or round-trip evidence where applicable",
                        ],
                        details={
                            "grammar": inventory["id"],
                            "production": production["name"],
                            "alternative": alternative["index"],
                            "expression": alternative["expression"],
                            "registered_audit_evidence_ids": existing_evidence.get(
                                identity, []
                            ),
                            "coverage_claim": (
                                "Registered audit evidence is supporting only and "
                                "does not verify this normative requirement in Phase 0."
                            ),
                        },
                    )
                )
                counts[f"{inventory['id']}:alternatives"] += 1

            if inventory["id"] == "sysml-graphical":
                name = production["name"]
                if name.endswith("-compartment") or name == "compartment":
                    requirements.append(
                        make_requirement(
                            clause=production["declarations"][0]["clause"] or "8.2.3",
                            dimension="graphical-syntax",
                            requirement_type="graphical-compartment",
                            identity=f"{inventory['id']}:{name}:compartment",
                            source_ref=source(grammar_path, production["id"]),
                            evidence=[
                                "structural compartment oracle",
                                "visible contents, clipping and ordering assertion",
                            ],
                            details={"production": name},
                        )
                    )
                    counts["graphical:compartments"] += 1

    graphical = next(s for s in sources if s["id"] == "sysml-graphical")
    graphical_path = release_dir / graphical["file"]
    lines = graphical_path.read_text(encoding="utf-8").splitlines()
    current_clause = "8.2.3"
    current_production = None
    seen_images: set[tuple[str, str]] = set()
    seen_stereotypes: set[tuple[str, str]] = set()
    seen_labels: set[tuple[str, str]] = set()
    for line_number, raw in enumerate(lines, 1):
        clause_match = re.match(r"^\s*//\s*Clause\s+(\S+)", raw)
        if clause_match:
            current_clause = clause_match.group(1)
            current_production = None
            continue
        production_match = re.match(
            r"^\s*([a-zA-Z0-9_-]+)\s*=\|?\s*(.*)$", raw
        )
        if production_match:
            current_production = production_match.group(1)
        production = current_production or "<unknown>"
        for glyph, width in IMAGE_RE.findall(raw):
            identity = f"glyph:{glyph}:{production}"
            key = (glyph, production)
            if key in seen_images:
                continue
            seen_images.add(key)
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="graphical-syntax",
                    requirement_type="graphical-glyph-style",
                    identity=identity,
                    source_ref=source(graphical_path, f"line {line_number}", "KGBNF image"),
                    evidence=[
                        "independent glyph oracle",
                        "native and exported rendering structure",
                        "visible style, endpoint and clipping assertion",
                    ],
                    details={
                        "glyph": glyph,
                        "width": width,
                        "production": production,
                    },
                )
            )
            counts["graphical:glyph-styles"] += 1
        for stereotype in STEREOTYPE_RE.findall(raw):
            key = (stereotype, production)
            if key in seen_stereotypes:
                continue
            seen_stereotypes.add(key)
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="graphical-syntax",
                    requirement_type="graphical-stereotype",
                    identity=f"stereotype:{stereotype}:{production}",
                    source_ref=source(graphical_path, f"line {line_number}"),
                    evidence=["visible stereotype spelling", "escaping and font assertion"],
                    details={"stereotype": stereotype, "production": production},
                )
            )
            counts["graphical:stereotypes"] += 1
        for label in LITERAL_RE.findall(raw):
            key = (label, production)
            if key in seen_labels:
                continue
            seen_labels.add(key)
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="graphical-syntax",
                    requirement_type="graphical-label",
                    identity=f"label:{label}:{production}",
                    source_ref=source(graphical_path, f"line {line_number}"),
                    evidence=[
                        "visible exact-label assertion",
                        "Unicode, escaping and placement assertion where applicable",
                    ],
                    details={"label": label, "production": production},
                )
            )
            counts["graphical:labels"] += 1
        if re.search(r"(?<![A-Za-z0-9])(?:\*|\+|\?)(?![A-Za-z0-9])", raw):
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="graphical-syntax",
                    requirement_type="graphical-cardinality",
                    identity=f"cardinality:{production}:{line_number}",
                    source_ref=source(graphical_path, f"line {line_number}"),
                    evidence=[
                        "zero/lower/upper cardinality cases",
                        "ordered and ellipsis behavior assertion",
                    ],
                    details={"production": production},
                )
            )
            counts["graphical:cardinalities"] += 1
    return requirements, dict(sorted(counts.items()))


def parse_abstract_requirements(
    pdf_path: Path,
    sections: list[dict],
    properties: list[dict],
    constraints: list[dict],
    registry: dict[str, dict],
) -> tuple[list[dict], dict]:
    requirements: list[dict] = []
    counts: Counter[str] = Counter()
    concrete_names: set[str] = set()
    for section in sections:
        name = section["name"]
        registry_entry = registry.get(name)
        if not registry_entry:
            continue
        if registry_entry["abstract"]:
            continue
        concrete_names.add(name)
        requirements.append(
            make_requirement(
                clause=section["clause"],
                dimension="abstract-syntax",
                requirement_type="concrete-metaclass",
                identity=f"{section['clause']}:{name}",
                source_ref=source(pdf_path, f"PDF page {section['page']}"),
                evidence=[
                    "typed create/read/update/delete",
                    "positive and invalid structural fixtures",
                    "normative identity and source-span preservation",
                ],
                details={"metaclass": name},
            )
        )
        counts["concrete_metaclasses"] += 1
        for superclass in parse_generalizations(section):
            requirements.append(
                make_requirement(
                    clause=section["clause"],
                    dimension="abstract-syntax",
                    requirement_type="inheritance-rule",
                    identity=f"{name}:{superclass}",
                    source_ref=source(
                        pdf_path, f"PDF page {section['page']}; General Classes"
                    ),
                    evidence=[
                        "positive conforming subclass case",
                        "invalid inheritance and type case",
                    ],
                    details={"metaclass": name, "superclass": superclass},
                )
            )
            counts["inheritance_rules"] += 1

    for prop in properties:
        if prop["owner"] not in registry:
            continue
        kind = "metaclass-property"
        evidence = [
            "read/write round-trip by normative property identity",
            "negative multiplicity/type fixture",
            "derived or owned inclusion policy assertion",
        ]
        if prop["type"] not in {
            "Boolean",
            "String",
            "Integer",
            "Real",
            "UnlimitedNatural",
        }:
            kind = "metaclass-relationship"
            evidence.append("endpoint ownership and reference integrity assertion")
        requirements.append(
            make_requirement(
                clause=prop["clause"],
                dimension="abstract-syntax",
                requirement_type=kind,
                identity=f"{prop['owner']}:{prop['name']}",
                source_ref=source(
                    pdf_path, f"PDF page {prop['page']}; Attributes"
                ),
                evidence=evidence,
                details={
                    "owner": prop["owner"],
                    "property": prop["name"],
                    "property_type": prop["type"],
                    "multiplicity": prop["multiplicity"],
                    "derived": prop["derived"],
                    "qualifiers": prop["qualifiers"],
                },
            )
        )
        counts[f"properties:{kind}"] += 1

    for constraint in constraints:
        if constraint["owner"] not in registry:
            continue
        prefix = re.match(r"(check|derive|validate)", constraint["name"]).group(1)
        constraint_type = {
            "check": "semantic-constraint",
            "derive": "derivation-constraint",
            "validate": "validation-constraint",
        }[prefix]
        requirements.append(
            make_requirement(
                clause=constraint["clause"],
                dimension=(
                    "semantics"
                    if constraint_type == "semantic-constraint"
                    else "abstract-syntax"
                ),
                requirement_type=constraint_type,
                identity=constraint["name"],
                source_ref=source(
                    pdf_path, f"PDF page {constraint['page']}; Constraints"
                ),
                evidence=[
                    "positive satisfying case",
                    "violating case",
                    "repair/report case with stable rule identity",
                    "independent normative OCL outcome",
                ],
                details={"constraint": constraint["name"], "owner": constraint["owner"]},
            )
        )
        counts[f"constraints:{constraint_type}"] += 1
    return requirements, dict(sorted(counts.items()))


def find_pdf_section(lines: list[str], title: str, start: int = 0) -> int:
    found = [i for i in range(start, len(lines)) if lines[i].strip() == title]
    if not found:
        raise ValueError(f"missing PDF section {title}")
    return found[-1]


def parse_semantic_requirements(pdf_path: Path, text: str) -> tuple[list[dict], dict]:
    rows = pdf_lines_with_pages(text)
    lines = [line for _, line in rows]
    start = find_pdf_section(lines, "8.4 Semantics")
    end = find_pdf_section(lines, "9.1 Model Libraries Overview", start + 1)
    requirements: list[dict] = []
    seen_checks: set[str] = set()
    seen_modal: set[str] = set()
    current_clause = "8.4"
    current_table: str | None = None
    check_counts: Counter[str] = Counter()
    for page_number, raw in rows[start:end]:
        heading = CLAUSE_HEADING_RE.match(raw)
        if heading and heading.group(1).startswith("8.4"):
            current_clause = heading.group(1)
            current_table = None
        table_match = re.match(r"^\s*Table\s+(31|32|33)\.", raw)
        if table_match:
            current_table = f"Table {table_match.group(1)}"
        for name in CHECK_NAME_RE.findall(raw):
            if name in seen_checks:
                continue
            seen_checks.add(name)
            requirement_type = (
                "semantic-validation-constraint"
                if name.startswith("validate")
                else "semantic-observable-outcome"
                if name.startswith("check")
                else "semantic-derivation"
            )
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="semantics",
                    requirement_type=requirement_type,
                    identity=f"{current_clause}:{name}",
                    source_ref=source(
                        pdf_path,
                        f"PDF page {page_number}",
                        current_table,
                    ),
                    evidence=[
                        "positive semantic outcome",
                        "negative or violating semantic outcome",
                        "independent relationship/value oracle",
                    ],
                    details={"semantic_constraint": name},
                )
            )
            check_counts[requirement_type] += 1
        if re.search(r"\b(?:shall|must)\b", raw, re.I):
            normalized = " ".join(raw.split())
            fingerprint = hashlib.sha256(normalized.encode()).hexdigest()[:16]
            key = f"{current_clause}:{fingerprint}"
            if key in seen_modal:
                continue
            seen_modal.add(key)
            requirements.append(
                make_requirement(
                    clause=current_clause,
                    dimension="semantics",
                    requirement_type="semantic-modal-statement",
                    identity=key,
                    source_ref=source(pdf_path, f"PDF page {page_number}"),
                    evidence=[
                        "observable positive semantic outcome",
                        "violating or boundary outcome",
                    ],
                    details={"statement_fingerprint": fingerprint},
                )
            )
            check_counts["semantic-modal-statement"] += 1
    return requirements, dict(sorted(check_counts.items()))


def parse_standard_views(path: Path) -> tuple[list[dict], dict]:
    requirements: list[dict] = []
    views: list[dict] = []
    for line_number, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        match = STANDARD_VIEW_RE.match(raw)
        if not match:
            continue
        name = match.group(1)
        views.append({"name": name, "line": line_number})
        requirements.append(
            make_requirement(
                clause="9.2.20",
                dimension="graphical-syntax",
                requirement_type="standard-view",
                identity=f"standard-view:{name}",
                source_ref=source(
                    path, f"line {line_number}; StandardViewDefinitions"
                ),
                evidence=[
                    "allowed and forbidden node/edge filters",
                    "normative default compartment or presentation",
                    "negative view-membership case",
                ],
                details={"view": name},
            )
        )
    return requirements, {"views": views, "count": len(views)}


def parse_official_xmi(path: Path) -> tuple[Counter[str], Counter[tuple[str, str]], int]:
    metaclasses: Counter[str] = Counter()
    properties: Counter[tuple[str, str]] = Counter()
    relationships = 0
    try:
        tree = ET.parse(path)
    except ET.ParseError as exc:
        raise ValueError(f"invalid official XMI {path}: {exc}") from exc
    ignored = {"type", "id", "href", "idref"}
    for node in tree.iter():
        local_attrs = {name.rsplit("}", 1)[-1]: value for name, value in node.attrib.items()}
        xsi_type = next(
            (
                value.rsplit(":", 1)[-1]
                for name, value in node.attrib.items()
                if name.startswith("{") and name.endswith("}type")
            ),
            None,
        )
        if not xsi_type:
            continue
        metaclasses[xsi_type] += 1
        for name in local_attrs:
            if name not in ignored:
                properties[(xsi_type, name)] += 1
        for child in node:
            properties[(xsi_type, child.tag.rsplit("}", 1)[-1])] += 1
        if local_attrs.get("isImplied") == "true":
            relationships += 1
    return metaclasses, properties, relationships


def parse_corpus_requirements(
    release_dir: Path, registry: dict[str, dict]
) -> tuple[list[dict], dict, list[dict]]:
    root = release_dir / "sysml.library"
    xmi_root = release_dir / "sysml.library.xmi"
    implied_root = release_dir / "sysml.library.xmi.implied"
    kpar_root = release_dir / "sysml.library.kpar"
    requirements: list[dict] = []
    files: list[dict] = []
    xmi_metaclasses: Counter[str] = Counter()
    xmi_properties: Counter[tuple[str, str]] = Counter()
    implied_relationships = 0
    text_files = sorted(
        p for p in root.rglob("*") if p.suffix in {".sysml", ".kerml"}
    )
    for text_path in text_files:
        stem = text_path.relative_to(root).with_suffix(
            ".sysmlx" if text_path.suffix == ".sysml" else ".kermlx"
        )
        xmi_path = xmi_root / stem
        implied_path = implied_root / stem
        if not xmi_path.is_file() or not implied_path.is_file():
            raise ValueError(f"missing official XMI pair for {text_path.relative_to(root)}")
        base_meta, base_props, _ = parse_official_xmi(xmi_path)
        implied_meta, implied_props, implied_count = parse_official_xmi(implied_path)
        xmi_metaclasses.update(base_meta)
        xmi_metaclasses.update(implied_meta)
        xmi_properties.update(base_props)
        xmi_properties.update(implied_props)
        implied_relationships += implied_count
        relative_name = text_path.relative_to(root).as_posix()
        if relative_name.startswith("Systems Library/"):
            clause = "9.2"
        elif relative_name.startswith("Domain Libraries/Metadata/"):
            clause = "9.3"
        elif relative_name.startswith("Domain Libraries/Analysis/"):
            clause = "9.4"
        elif relative_name.startswith("Domain Libraries/Cause and Effect/"):
            clause = "9.5"
        elif relative_name.startswith("Domain Libraries/Requirement Derivation/"):
            clause = "9.6"
        elif relative_name.startswith("Domain Libraries/Geometry/"):
            clause = "9.7"
        elif relative_name.startswith("Domain Libraries/Quantities and Units/"):
            clause = "9.8"
        else:
            clause = "[KerML, 9]"
        representations = {
            "text": {"path": relative(text_path), "sha256": sha256(text_path)},
            "xmi": {"path": relative(xmi_path), "sha256": sha256(xmi_path)},
            "xmi_implied": {
                "path": relative(implied_path),
                "sha256": sha256(implied_path),
            },
        }
        files.append(
            {
                "identity": relative_name,
                **representations,
                "xmi_metaclass_occurrences": sum(base_meta.values()),
                "xmi_implied_relationships": implied_count,
            }
        )
        requirements.append(
            make_requirement(
                clause=clause,
                dimension="model-interchange" if "Library.xmi" in relative_name else "libraries",
                requirement_type="library-representation",
                identity=f"library:{relative_name}",
                source_ref=source(text_path, f"official library file {relative_name}"),
                evidence=[
                    "source text parse and stable normative UUID comparison",
                    "base and implied XMI graph comparison",
                    "KPAR package inclusion when applicable",
                    "metaclass/property/relationship identity preservation",
                ],
                details={
                    "library_file": relative_name,
                    "representations": representations,
                },
            )
        )

    kpars = sorted(kpar_root.glob("*.kpar"))
    project_dirs: dict[tuple[str, str | None], Path] = {}
    for project_path in root.rglob(".project.json"):
        project = json.loads(project_path.read_text(encoding="utf-8"))
        project_dirs[(project.get("name"), project.get("version"))] = project_path.parent
    kpar_text_mismatches: list[str] = []
    kpar_checksum_errors: list[str] = []
    kpar_metadatas: list[dict] = []
    for archive in kpars:
        with zipfile.ZipFile(archive) as handle:
            names = sorted(name for name in handle.namelist() if not name.endswith("/"))
            member_hashes = {
                name: hashlib.sha256(handle.read(name)).hexdigest()
                for name in names
                if name not in {".project.json", ".meta.json"}
            }
            project = json.loads(handle.read(".project.json").decode("utf-8"))
            metadata = json.loads(handle.read(".meta.json").decode("utf-8"))
            bad_paths = [
                name
                for name in names
                if name.startswith("/") or ".." in Path(name).parts
            ]
            project_dir = project_dirs.get((project.get("name"), project.get("version")))
            if not project_dir:
                kpar_text_mismatches.append(f"{archive.name}: no matching text project")
            else:
                for name in names:
                    if name.endswith((".sysml", ".kerml")):
                        text_member = project_dir / name
                        if not text_member.is_file() or handle.read(name) != text_member.read_bytes():
                            kpar_text_mismatches.append(f"{archive.name}:{name}")
            expected_metamodel = (
                "https://www.omg.org/spec/KerML/20250201"
                if archive.name.startswith("Kernel_")
                else "https://www.omg.org/spec/SysML/20250201"
            )
            if metadata.get("metamodel") != expected_metamodel:
                kpar_checksum_errors.append(
                    f"{archive.name}: unexpected metamodel {metadata.get('metamodel')}; "
                    f"expected {expected_metamodel}"
                )
            for name, expected in metadata.get("checksum", {}).items():
                actual = hashlib.sha256(handle.read(name)).hexdigest()
                if (
                    expected.get("algorithm") != "SHA256"
                    or expected.get("value") != actual
                ):
                    kpar_checksum_errors.append(f"{archive.name}:{name}")
        if bad_paths:
            raise ValueError(f"unsafe KPAR member paths in {archive}: {bad_paths}")
        requirements.append(
            make_requirement(
                clause="2; [KerML, 10]",
                dimension="model-interchange",
                requirement_type="kpar-project-archive",
                identity=f"kpar:{archive.name}",
                source_ref=source(archive, "ZIP member and metadata inventory"),
                evidence=[
                    ".kpar extension and project/index metadata",
                    "relative model paths and normative metamodel URI",
                    "member checksum, malformed/corrupt archive rejection",
                    "text/XMI semantic identity comparison",
                ],
                details={
                    "sha256": sha256(archive),
                    "members": names,
                    "model_member_sha256": member_hashes,
                    "text_project_match": (
                        relative(project_dir) if project_dir else None
                    ),
                    "metamodel": metadata.get("metamodel"),
                },
            )
        )
        kpar_metadatas.append(
            {
                "archive": relative(archive),
                "project": project.get("name"),
                "version": project.get("version"),
                "member_count": len(names),
                "metamodel": metadata.get("metamodel"),
                "text_project": relative(project_dir) if project_dir else None,
            }
        )

    unknown_metaclasses = sorted(set(xmi_metaclasses) - set(registry))
    unknown_properties = sorted(
        (metaclass, prop)
        for metaclass, prop in xmi_properties
        if metaclass in registry and prop not in registry[metaclass]["properties"]
    )
    crosscheck = {
        "text_file_count": len(text_files),
        "xmi_file_count": len(list(xmi_root.rglob("*.sysml*")))
        + len(list(xmi_root.rglob("*.kerml*"))),
        "xmi_implied_file_count": len(list(implied_root.rglob("*.sysml*")))
        + len(list(implied_root.rglob("*.kerml*"))),
        "kpar_count": len(kpars),
        "xmi_metaclass_count": len(xmi_metaclasses),
        "xmi_property_identity_count": len(xmi_properties),
        "implied_relationship_occurrences": implied_relationships,
        "unknown_xmi_metaclasses": unknown_metaclasses,
        "unknown_xmi_properties": unknown_properties,
        "kpar_text_mismatches": kpar_text_mismatches,
        "kpar_checksum_errors": kpar_checksum_errors,
        "kpar_metadata": kpar_metadatas,
        "files": files,
    }
    return requirements, crosscheck, [
        {
            "path": relative(path),
            "sha256": sha256(path),
            "bytes": path.stat().st_size,
        }
        for path in kpars
    ]


def build_inventory(
    release_dir: Path, generator_path: Path = Path(__file__)
) -> dict:
    release_revision = git(release_dir.resolve(), "rev-parse", "HEAD")
    if not release_revision:
        raise ValueError(f"release directory is not a Git checkout: {release_dir}")
    toolkit = derive_toolkit()
    toolkit_revision = toolkit["revision"]
    if not toolkit_revision:
        raise ValueError("toolkit revision is missing from Cargo.lock")
    toolkit_dir = locate_toolkit(toolkit_revision)
    property_path = (
        toolkit_dir / "crates/sysmlv2-testkit/src/xmi_props.rs"
    )
    ast_path = toolkit_dir / "crates/sysmlv2-syntax/src/ast.rs"
    syntax_check_path = toolkit_dir / "crates/sysmlv2-syntax/src/check.rs"
    model_check_path = toolkit_dir / "crates/sysmlv2-model/src/check.rs"
    registry, _ = parse_xmi_property_registry(property_path)
    syntax_checks = parse_const_strings(
        syntax_check_path, "IMPLEMENTED_NORMATIVE_VALIDATION_RULES"
    )
    semantic_checks = parse_const_strings(
        model_check_path, "IMPLEMENTED_NORMATIVE_SEMANTIC_RULES"
    )
    registered_checks = sorted(set(syntax_checks + semantic_checks))

    pdf_path = release_dir / "doc/2a-OMG_Systems_Modeling_Language.pdf"
    pdf_text, pdf_input = extract_pdf_text(pdf_path)
    bnf_sources = [parse_source(spec, release_dir) for spec in SOURCES]
    sections, properties, constraints = parse_pdf_sections(pdf_text)
    production_evidence_path = (
        Path(__file__).with_name("production_coverage_evidence.json")
    )
    production_evidence = json.loads(
        production_evidence_path.read_text(encoding="utf-8")
    )
    existing_evidence: dict[str, list[str]] = defaultdict(list)
    for evidence in production_evidence.get("evidence", []):
        for alternative_id in evidence.get("alternatives", []):
            existing_evidence[alternative_id].append(evidence["id"])
    bnf_requirements, bnf_counts = parse_bnf_requirements(
        bnf_sources, release_dir, dict(existing_evidence)
    )
    abstract_requirements, abstract_counts = parse_abstract_requirements(
        pdf_path, sections, properties, constraints, registry
    )
    semantic_requirements, semantic_counts = parse_semantic_requirements(
        pdf_path, pdf_text
    )
    standard_view_requirements, standard_views = parse_standard_views(
        release_dir / "sysml.library/Systems Library/StandardViewDefinitions.sysml"
    )
    corpus_requirements, corpus, kpar_inputs = parse_corpus_requirements(
        release_dir, registry
    )
    requirements = (
        bnf_requirements
        + abstract_requirements
        + semantic_requirements
        + standard_view_requirements
        + corpus_requirements
    )
    apply_phase1_evidence(requirements)
    abstract_phase1_path = Path(__file__).with_name("abstract_phase1_evidence.json")
    abstract_phase1_registry = json.loads(
        abstract_phase1_path.read_text(encoding="utf-8")
    )
    apply_phase1_abstract_evidence(requirements, abstract_phase1_registry)
    apply_phase2_evidence(requirements)
    apply_phase3_evidence(requirements)
    graphical_evidence_path = Path(__file__).with_name(
        "graphical_notation_evidence.json"
    )
    graphical_evidence_registry = json.loads(
        graphical_evidence_path.read_text(encoding="utf-8")
    )
    apply_phase4_evidence(requirements, set(registered_checks))
    apply_phase5_evidence(requirements)
    apply_phase6_evidence(requirements)
    graphical_oracle_path = Path(__file__).with_name("graphical_oracles.json")
    graphical_oracles = json.loads(graphical_oracle_path.read_text(encoding="utf-8"))
    apply_graphical_evidence(
        requirements,
        graphical_evidence_registry,
        DEFAULT_INVENTORY,
        graphical_oracle_path,
    )
    textual_cases = json.loads(
        Path(__file__)
        .with_name("textual_production_cases.json")
        .read_text(encoding="utf-8")
    )
    textual_blockers = json.loads(
        Path(__file__)
        .with_name("textual_production_blockers.json")
        .read_text(encoding="utf-8")
    )
    known_reference_gaps = json.loads(
        Path(__file__).with_name("upstream_known_gaps.json").read_text(encoding="utf-8")
    )

    concrete_pdf = sorted(
        section["name"]
        for section in sections
        if section["name"] in registry and not registry[section["name"]]["abstract"]
    )
    unknown_pdf_classes = sorted(
        {
            section["name"]
            for section in sections
            if section["name"] != "Overview"
            and section["name"] not in registry
            and not section["name"].endswith("Kind")
        }
    )
    property_mismatches: list[tuple[str, str]] = []
    for prop in properties:
        owner = registry.get(prop["owner"])
        if owner and prop["name"] not in owner["properties"]:
            property_mismatches.append((prop["owner"], prop["name"]))
    abstract_constraint_names = {item["name"] for item in constraints}
    matching_checks = sorted(set(registered_checks) & abstract_constraint_names)
    ast_registry = parse_ast_registry(ast_path)
    phase4_registry = json.loads(
        Path(__file__)
        .with_name("semantic_phase4_cases.json")
        .read_text(encoding="utf-8")
    )
    phase4_rules = {item["rule"] for item in phase4_registry["cases"]}
    phase4_unimplemented = sorted(set(registered_checks) - phase4_rules)
    phase4_unaddressed_matches = sorted(set(matching_checks) - phase4_rules)

    source_inputs = [
        {
            "path": release_dir.name + "/" + item["file"],
            "sha256": item["source_sha256"],
            "bytes": item["source_bytes"],
        }
        for item in bnf_sources
    ]
    source_inputs.extend(
        {
            "path": relative(path),
            "sha256": sha256(path),
            "bytes": path.stat().st_size,
        }
        for path in (
            release_dir
            / "sysml.library/Systems Library/StandardViewDefinitions.sysml",
            production_evidence_path,
            graphical_oracle_path,
            Path(__file__).with_name("library_phase6_blockers.json"),
            Path(__file__).with_name("semantic_phase4_cases.json"),
            abstract_phase1_path,
            graphical_evidence_path,
            generator_path,
        )
    )
    source_inputs.extend(
        {
            "path": f"toolkit/{path.relative_to(toolkit_dir).as_posix()}",
            "sha256": sha256(path),
            "bytes": path.stat().st_size,
        }
        for path in (property_path, ast_path, syntax_check_path, model_check_path)
    )
    source_inputs.extend(kpar_inputs)
    source_inputs.append(pdf_input)
    metamodel_uri = "https://www.omg.org/spec/SysML/20250201"
    errors: list[str] = []
    if unknown_pdf_classes:
        errors.append(f"PDF class names missing from toolkit registry: {unknown_pdf_classes}")
    if property_mismatches:
        errors.append(
            "PDF-declared properties missing from toolkit class closure: "
            f"{sorted(set(property_mismatches))}"
        )
    if corpus["unknown_xmi_metaclasses"]:
        errors.append(f"official XMI metaclasses missing from registry: {corpus['unknown_xmi_metaclasses']}")
    if corpus["unknown_xmi_properties"]:
        errors.append(
            "official XMI property identities missing from registry: "
            f"{corpus['unknown_xmi_properties'][:20]}"
        )
    if corpus["text_file_count"] != 94:
        errors.append(f"official text library count is {corpus['text_file_count']}, expected 94")
    if corpus["xmi_file_count"] != 94 or corpus["xmi_implied_file_count"] != 94:
        errors.append(
            "official XMI corpora are not 94/94 files: "
            f"{corpus['xmi_file_count']}/{corpus['xmi_implied_file_count']}"
        )
    if corpus["kpar_count"] != 10:
        errors.append(f"official KPAR count is {corpus['kpar_count']}, expected 10")
    if corpus["kpar_text_mismatches"]:
        errors.append(
            "KPAR members do not match official text projects: "
            f"{corpus['kpar_text_mismatches'][:20]}"
        )
    if corpus["kpar_checksum_errors"]:
        errors.append(
            "KPAR metadata/checksum drift: "
            f"{corpus['kpar_checksum_errors'][:20]}"
        )
    if standard_views["count"] != 8:
        errors.append(f"standard view count is {standard_views['count']}, expected 8")
    if (
        known_reference_gaps["scope"]["release_revision"] != release_revision
        or known_reference_gaps["scope"]["toolkit_revision"] != toolkit_revision
        or len(known_reference_gaps["parse_diagnostics"]) != 20
    ):
        errors.append(
            "known ambiguous-reference blocker registry no longer matches "
            "the pinned release/toolkit or exact 20-site scope"
        )

    requirements.sort(key=lambda item: item["id"])
    duplicate_ids = [
        item for item, count in Counter(r["id"] for r in requirements).items() if count > 1
    ]
    if duplicate_ids:
        errors.append(f"duplicate requirement IDs: {duplicate_ids}")
    for item in requirements:
        if item["status"] not in ALLOWED_STATUSES:
            errors.append(f"invalid status on {item['id']}: {item['status']}")
        if item["status"] != "unsupported" and not item["status_reviewed"]:
            errors.append(f"unreviewed status on {item['id']}")

    crosschecks = {
        "valid": not errors,
        "errors": errors,
        "bnf": {
            "source_counts": {
                item["id"]: {
                    "productions": item["production_count"],
                    "alternatives": item["alternative_count"],
                }
                for item in bnf_sources
            },
            "requirement_feature_counts": bnf_counts,
        },
        "pdf": {
            "abstract_section_count": len(sections),
            "concrete_metaclass_count": len(concrete_pdf),
            "concrete_metaclasses": concrete_pdf,
            "property_declaration_count": len(properties),
            "constraint_count": len(constraints),
            "constraints_by_kind": dict(
                sorted(
                    Counter(
                        "derivation"
                        if item["name"].startswith("derive")
                        else "validation"
                        if item["name"].startswith("validate")
                        else "semantic"
                        for item in constraints
                    ).items()
                )
            ),
            "unknown_class_names": unknown_pdf_classes,
            "property_mismatches": sorted(set(property_mismatches)),
        },
        "toolkit": {
            "revision": toolkit_revision,
            "generated_metaclass_count": len(registry),
            "generated_concrete_metaclass_count": sum(
                not value["abstract"] for value in registry.values()
            ),
            "generated_property_closure_count": sum(
                len(value["properties"]) for value in registry.values()
            ),
            "ast_registry": ast_registry,
            "implemented_syntax_checks": syntax_checks,
            "implemented_semantic_checks": semantic_checks,
            "implemented_checks_matching_part2a_pdf": matching_checks,
            "registered_check_count": len(registered_checks),
        },
        "official_corpus": corpus,
        "standard_views": standard_views,
        "phase3_graphical": {
            "independent_production_count": graphical_oracles["production_count"],
            "independent_alternative_count": graphical_oracles["alternative_count"],
            "independent_compartment_count": graphical_oracles["compartment_count"],
            "independent_glyph_count": graphical_oracles["glyph_count"],
            "verified_standard_view_count": sum(
                item["status"] == "verified"
                and item["type"] == "standard-view"
                and item.get("details", {}).get("view")
                in {
                    "GeneralView",
                    "InterconnectionView",
                    "ActionFlowView",
                    "StateTransitionView",
                    "SequenceView",
                    "GeometryView",
                    "GridView",
                    "BrowserView",
                }
                for item in requirements
            ),
            "verified_compartment_count": sum(
                item["status"] == "verified"
                and item["type"] == "graphical-compartment"
                for item in requirements
            ),
            "requirement_keyed_case_count": graphical_evidence_registry[
                "case_count"
            ],
            "requirement_keyed_verified_count": graphical_evidence_registry[
                "addressed_requirement_count"
            ],
            "requirement_keyed_by_type": graphical_evidence_registry[
                "addressed_by_type"
            ],
        },
        "phase1_abstract": {
            "entry_count": abstract_phase1_registry["entry_count"],
            "counts_by_type": abstract_phase1_registry["counts"],
            "verified_requirement_count": sum(
                item["status"] == "verified"
                and item["id"]
                in {
                    entry["requirement_id"]
                    for entry in abstract_phase1_registry["entries"]
                }
                for item in requirements
            ),
            "excluded_relationships": len(
                abstract_phase1_registry["exclusions"]
            ),
        },
        "phase4_semantic": {
            "case_count": len(phase4_registry["cases"]),
            "syntax_rule_count": len(
                set(syntax_checks) & phase4_rules
            ),
            "semantic_rule_count": len(
                set(semantic_checks) & phase4_rules
            ),
            "verified_rule_count": len(phase4_rules & set(registered_checks)),
            "verified_requirement_count": sum(
                any(
                    evidence.get("id") == "phase4-exact-normative-rule"
                    for evidence in item.get("implementation_evidence", [])
                )
                and item["status"] == "verified"
                for item in requirements
            ),
            "partial_rule_count": 0,
            "registered_rule_count": len(registered_checks),
            "registered_unimplemented_rule_count": len(phase4_unimplemented),
            "registered_unimplemented_rules": phase4_unimplemented,
            "part2a_matching_unaddressed_rules": phase4_unaddressed_matches,
        },
        "phase2_textual": {
            "generated_case_count": textual_cases["case_count"],
            "lexical_only_count": textual_cases["unsupported_count"],
            "parser_formatter_blocker_count": len(textual_blockers["blockers"]),
            "verified_requirement_count": sum(
                item["status"] == "verified"
                for item in requirements
                if item["dimension"] == "textual-syntax"
            ),
            "known_ambiguous_reference_count": len(
                known_reference_gaps["parse_diagnostics"]
            ),
            "known_ambiguous_reference_files": sorted(
                known_reference_gaps["parse_error_files"]
            ),
        },
        "requirement_counts_by_dimension": dict(
            sorted(Counter(item["dimension"] for item in requirements).items())
        ),
        "requirement_counts_by_type": dict(
            sorted(Counter(item["type"] for item in requirements).items())
        ),
    }
    manual_gaps = [
        {
            "id": "manual-pdf-table-extraction",
            "scope": "Clause 8.3 diagrams and table prose",
            "status": "blocked-upstream",
            "reason": (
                "The local PDF has no machine-readable table layer. The generator "
                "pins the PDF hash and extracts headings, property signatures and "
                "named constraints; it does not claim semantic extraction of every "
                "diagram label or prose sentence."
            ),
        },
        {
            "id": "normative-metamodel-xmi-not-vendored",
            "scope": "Authoritative Part 2a metamodel XMI comparison",
            "status": "blocked-upstream",
            "reason": (
                "The normative SysML.xmi is not present in the local release or "
                "toolkit checkout. The Phase 0 check uses the toolkit's revision-"
                "pinned generated XMI property registry and hashes its source, and "
                "cross-checks observed official library XMI identities without "
                "claiming that the full normative metamodel was independently read."
            ),
        },
        {
            "id": "phase2-known-ambiguous-reference-resolution",
            "scope": (
                "Exactly 20 pinned corpus reference sites in "
                "tools/omg-conformance/upstream_known_gaps.json"
            ),
            "status": "blocked-upstream",
            "reason": (
                "The pinned toolkit still emits the 20 exact ambiguous-reference "
                "diagnostics. Syssur records each revision, file, offset, message "
                "and fingerprint as a site-specific blocker and does not apply "
                "a file-level suppression."
            ),
        },
    ]
    return {
        "schema_version": SCHEMA_VERSION,
        "inventory": "OMG SysML Part 2a normative requirements",
        "generator_version": GENERATOR_VERSION,
        "scope_note": (
            "Machine-generated requirements contract with narrowly reviewed Phase "
            "1 canonical CRUD, Phase 2 executable textual evidence, five Phase 3 "
            "standard-view policies, and bounded Phase 4 exact-rule diagnostic "
            "evidence. It is not a conformance certificate; explicit partial, "
            "blocker, and unsupported cases do not assert full abstract-syntax, "
            "textual, graphical, semantic, or interchange conformance."
        ),
        "revision": {
            "release": release_revision,
            "toolkit": toolkit_revision,
            "metamodel_uri": metamodel_uri,
            "specification": "OMG Systems Modeling Language v2.1 Beta 2 (Release 2026-07)",
        },
        "status_policy": {
            "allowed_statuses": list(ALLOWED_STATUSES),
            "requires_review": True,
            "passing_statuses": ["verified", "not-applicable"],
            "phase0_default": "unsupported",
            "rule": (
                "Only verified/not-applicable requirements may pass a conformance "
                "gate; all other statuses remain explicit gaps. Phase 0 itself "
                "does not evaluate implementation coverage."
            ),
        },
        "inputs": sorted(source_inputs, key=lambda item: item["path"]),
        "crosschecks": crosschecks,
        "manual_extraction_gaps": manual_gaps,
        "requirements": requirements,
    }


def validate_inventory(data: dict) -> list[str]:
    errors: list[str] = []
    if data.get("schema_version") != SCHEMA_VERSION:
        errors.append("unsupported inventory schema")
    if data.get("generator_version") != GENERATOR_VERSION:
        errors.append("unsupported inventory generator version")
    allowed = set(data.get("status_policy", {}).get("allowed_statuses", []))
    if allowed != set(ALLOWED_STATUSES):
        errors.append("inventory status policy does not match the reviewed statuses")
    seen: set[str] = set()
    required_fields = {
        "id",
        "clause",
        "source",
        "dimension",
        "type",
        "evidence_expectations",
        "status",
    }
    for item in data.get("requirements", []):
        if not required_fields.issubset(item):
            errors.append(f"requirement missing fields: {item.get('id')}")
            continue
        if item["id"] in seen:
            errors.append(f"duplicate requirement id: {item['id']}")
        seen.add(item["id"])
        if item["status"] not in allowed:
            errors.append(f"invalid status for {item['id']}: {item['status']}")
        if item["status"] != "unsupported" and not item.get("status_reviewed"):
            errors.append(f"unreviewed status for {item['id']}")
        if not item["clause"] or not item["source"].get("path"):
            errors.append(f"missing clause/source for {item['id']}")
        if not item["evidence_expectations"]:
            errors.append(f"missing evidence expectations for {item['id']}")
    if not data.get("crosschecks", {}).get("valid"):
        errors.extend(data.get("crosschecks", {}).get("errors", []))
    return errors


def render_markdown(data: dict) -> str:
    checks = data["crosschecks"]
    counts = checks["requirement_counts_by_dimension"]
    lines = [
        "# Part 2a Requirements Contract (Phase 0)",
        "",
        "> Machine-generated inventory only. This is not an OMG conformance claim.",
        "",
        f"- Generator version: `{data['generator_version']}`",
        f"- Release revision: `{data['revision']['release']}`",
        f"- Toolkit revision: `{data['revision']['toolkit']}`",
        f"- Metamodel URI: `{data['revision']['metamodel_uri']}`",
        f"- Requirements: **{len(data['requirements'])}**",
        f"- Drift cross-checks: **{'PASS' if checks['valid'] else 'FAIL'}**",
        "",
        "## Requirements by Dimension",
        "",
        "| Dimension | Requirements |",
        "| --- | ---: |",
    ]
    lines.extend(f"| `{name}` | {count} |" for name, count in counts.items())
    lines.extend(
        [
            "",
            "## Pinned Source Inventories",
            "",
            "- Text BNF alternatives: "
            + ", ".join(
                f"`{name}`={counts['alternatives']}"
                for name, counts in checks["bnf"]["source_counts"].items()
                if name != "sysml-graphical"
            ),
            "- Graphical BNF alternatives: "
            f"`{checks['bnf']['source_counts']['sysml-graphical']['alternatives']}`",
            f"- PDF concrete metaclasses: **{checks['pdf']['concrete_metaclass_count']}**",
            f"- PDF named constraints: **{checks['pdf']['constraint_count']}**",
            f"- Official text/XMI/implied/KPAR files: "
            f"**{checks['official_corpus']['text_file_count']}/"
            f"{checks['official_corpus']['xmi_file_count']}/"
            f"{checks['official_corpus']['xmi_implied_file_count']}/"
            f"{checks['official_corpus']['kpar_count']}**",
            f"- Standard views: **{checks['standard_views']['count']}**",
            "",
            "## Honest Extraction Gaps",
            "",
        ]
    )
    for gap in data["manual_extraction_gaps"]:
        lines.append(f"- **{gap['id']}** ({gap['status']}): {gap['reason']}")
    if checks["errors"]:
        lines.extend(["", "## Drift Errors", ""])
        lines.extend(f"- {error}" for error in checks["errors"])
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", str(DEFAULT_RELEASE_DIR)),
    )
    parser.add_argument("--inventory", default=str(DEFAULT_INVENTORY))
    parser.add_argument("--report", default=str(DEFAULT_REPORT))
    parser.add_argument(
        "--check",
        action="store_true",
        help="fail unless the checked-in inventory exactly matches regeneration",
    )
    args = parser.parse_args()
    try:
        data = build_inventory(Path(args.release_dir))
        validation_errors = validate_inventory(data)
        if validation_errors:
            raise ValueError("inventory validation failed: " + "; ".join(validation_errors))
        rendered = canonical_json(data)
        inventory_path = Path(args.inventory)
        if args.check:
            if not inventory_path.is_file():
                raise FileNotFoundError(f"checked-in inventory is missing: {inventory_path}")
            existing = inventory_path.read_text(encoding="utf-8")
            if existing != rendered:
                diff = list(
                    difflib.unified_diff(
                        existing.splitlines(),
                        rendered.splitlines(),
                        fromfile=str(inventory_path),
                        tofile="regenerated",
                        n=2,
                    )
                )
                for line in diff[:40]:
                    print(line, file=sys.stderr)
                raise ValueError(
                    "Part 2a requirements inventory drifted; regenerate and review it"
                )
        else:
            inventory_path.parent.mkdir(parents=True, exist_ok=True)
            inventory_path.write_text(rendered, encoding="utf-8")
        report_path = Path(args.report)
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(render_markdown(data), encoding="utf-8")
    except (
        FileNotFoundError,
        OSError,
        ValueError,
        ET.ParseError,
        zipfile.BadZipFile,
        subprocess.SubprocessError,
    ) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    print(
        f"{'Checked' if args.check else 'Generated'} "
        f"{len(data['requirements'])} Part 2a requirements; "
        f"drift checks {'pass' if data['crosschecks']['valid'] else 'fail'}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Source, corpus, XMI, BNF, and PDF parsers for the Part 2a inventory."""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter
from pathlib import Path

try:
    from audit_identity import git, sha256
except ModuleNotFoundError:
    from .audit_identity import git, sha256

REPO_ROOT = Path(__file__).resolve().parents[2]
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

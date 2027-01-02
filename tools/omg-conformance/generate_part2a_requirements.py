#!/usr/bin/env python3
"""Generate the revision-pinned Part 2a normative requirements inventory.

Phase 0 only: this inventories requirements and independently records source
drift checks.  It deliberately makes no implementation-conformance claim.
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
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

try:
    from part2a_sources import (
        extract_pdf_text,
        find_pdf_section,
        locate_toolkit,
        parse_abstract_requirements,
        parse_bnf_requirements,
        parse_const_strings,
        parse_corpus_requirements,
        parse_official_xmi,
        parse_pdf_sections,
        parse_ast_registry,
        parse_semantic_requirements,
        parse_standard_views,
        parse_xmi_property_registry,
        relative,
        requirement_id,
        source,
    )
except ModuleNotFoundError:
    from .part2a_sources import (
        extract_pdf_text,
        find_pdf_section,
        locate_toolkit,
        parse_abstract_requirements,
        parse_bnf_requirements,
        parse_const_strings,
        parse_corpus_requirements,
        parse_official_xmi,
        parse_pdf_sections,
        parse_ast_registry,
        parse_semantic_requirements,
        parse_standard_views,
        parse_xmi_property_registry,
        relative,
        requirement_id,
        source,
    )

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


def canonical_json(data: dict) -> str:
    return json.dumps(data, indent=2, sort_keys=False, ensure_ascii=False) + "\n"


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
            Path(__file__).with_name("part2a_sources.py"),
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

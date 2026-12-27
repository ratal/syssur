#!/usr/bin/env python3
"""Generate and validate requirement-keyed abstract-syntax Phase 1 evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Iterable

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"
DEFAULT_REGISTRY = HERE / "abstract_phase1_evidence.json"
SCHEMA_VERSION = 1
STRUCTURAL_TYPES = {
    "concrete-metaclass",
    "inheritance-rule",
    "metaclass-property",
    "metaclass-relationship",
}
EXCLUSIONS = [
    {
        "requirement_type": "metaclass-relationship",
        "owner": "SendActionUsage",
        "property": "payloadArgument",
        "reason": (
            "The PDF declares multiplicity 0..1, while the pinned canonical "
            "metamodel declares 1..1; no exact conformance claim is made."
        ),
    }
]
REGISTRY_TEST = (
    "crates/syssur-lang/src/canonical.rs::canonical::tests::"
    "abstract_phase1_registry_matches_canonical_metamodel"
)
CRUD_TEST = (
    "crates/syssur-lang/src/canonical.rs::canonical::tests::"
    "abstract_phase1_crud_enforces_every_property_invariant"
)
METACLASS_TEST = (
    "crates/syssur-lang/src/canonical.rs::canonical::tests::"
    "abstract_phase1_creates_updates_deletes_every_concrete_metaclass"
)
INVARIANT_TEST = (
    "crates/syssur-model/src/canonical.rs::canonical::tests::"
    "invariants_reject_dangling_references_and_derived_edits"
)


def canonical_json(data: dict) -> str:
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def evidence_tests(requirement: dict) -> list[str]:
    if requirement["type"] == "concrete-metaclass":
        return [REGISTRY_TEST, METACLASS_TEST]
    if requirement["type"] == "inheritance-rule":
        return [REGISTRY_TEST]
    return [REGISTRY_TEST, CRUD_TEST, INVARIANT_TEST]


def evidence_scope(requirement: dict) -> str:
    requirement_type = requirement["type"]
    if requirement_type == "concrete-metaclass":
        return (
            "Exact concrete-metaclass registration plus transactional canonical "
            "create/read/update/delete and unknown-metaclass rejection."
        )
    if requirement_type == "inheritance-rule":
        return (
            "Exact direct normative generalization checked with toolkit "
            "metaclass conformance and an independent non-conforming case."
        )
    return (
        "Exact owner/property identity, target, derivation flag, multiplicity "
        "and ordering checked against the canonical metamodel; property "
        "create/read/update/delete, type/cardinality/reference-shape and "
        "dangling-reference rollback, derived read-only behavior, and "
        "full-JSON projection."
    )


def build_registry(requirements: Iterable[dict]) -> dict:
    structural = sorted(
        (
            requirement
            for requirement in requirements
            if requirement.get("dimension") == "abstract-syntax"
            and requirement.get("type") in STRUCTURAL_TYPES
            and not any(
                requirement.get("type") == exclusion["requirement_type"]
                and requirement.get("details", {}).get("owner") == exclusion["owner"]
                and requirement.get("details", {}).get("property")
                == exclusion["property"]
                for exclusion in EXCLUSIONS
            )
        ),
        key=lambda requirement: requirement["id"],
    )
    entries = []
    for requirement in structural:
        entries.append(
            {
                "requirement_id": requirement["id"],
                "requirement_type": requirement["type"],
                "clause": requirement["clause"],
                "details": requirement.get("details", {}),
                "evidence": {
                    "id": "abstract-phase1-canonical-structure",
                    "status": "verified",
                    "tests": evidence_tests(requirement),
                    "scope": evidence_scope(requirement),
                },
            }
        )
    counts = {
        requirement_type: sum(
            entry["requirement_type"] == requirement_type for entry in entries
        )
        for requirement_type in sorted(STRUCTURAL_TYPES)
    }
    encoded = canonical_json({"entries": entries, "counts": counts})
    return {
        "schema_version": SCHEMA_VERSION,
        "harness": (
            "tools/omg-conformance/tests/test_abstract_phase1_evidence.py"
            " and canonical Rust unit tests"
        ),
        "entry_count": len(entries),
        "counts": counts,
        "exclusions": EXCLUSIONS,
        "sha256": hashlib.sha256(encoded.encode()).hexdigest(),
        "entries": entries,
    }


def validate_registry(registry: dict) -> list[str]:
    errors: list[str] = []
    if registry.get("schema_version") != SCHEMA_VERSION:
        errors.append("invalid schema_version")
    if registry.get("exclusions") != EXCLUSIONS:
        errors.append("exclusions mismatch")
    entries = registry.get("entries")
    if not isinstance(entries, list) or not entries:
        errors.append("entries must be a non-empty list")
        return errors
    ids = [entry.get("requirement_id") for entry in entries]
    if len(ids) != len(set(ids)):
        errors.append("duplicate requirement_id")
    for entry in entries:
        if entry.get("requirement_type") not in STRUCTURAL_TYPES:
            errors.append(f"unsupported requirement type for {entry.get('requirement_id')}")
        evidence = entry.get("evidence", {})
        if evidence.get("status") != "verified":
            errors.append(f"unverified evidence for {entry.get('requirement_id')}")
        if not evidence.get("tests") or not evidence.get("scope"):
            errors.append(f"incomplete evidence for {entry.get('requirement_id')}")
    counts = {
        requirement_type: sum(
            entry.get("requirement_type") == requirement_type for entry in entries
        )
        for requirement_type in sorted(STRUCTURAL_TYPES)
    }
    if registry.get("entry_count") != len(entries):
        errors.append("entry_count mismatch")
    if registry.get("counts") != counts:
        errors.append("counts mismatch")
    encoded = canonical_json({"entries": entries, "counts": counts})
    if registry.get("sha256") != hashlib.sha256(encoded.encode()).hexdigest():
        errors.append("sha256 mismatch")
    return errors


def apply_evidence(requirements: list[dict], registry: dict) -> int:
    """Apply only independently verified structural rows to an inventory."""
    errors = validate_registry(registry)
    if errors:
        raise ValueError("; ".join(errors))
    requirements_by_id = {item["id"]: item for item in requirements}
    changed = 0
    for entry in registry["entries"]:
        requirement = requirements_by_id.get(entry["requirement_id"])
        if requirement is None:
            raise ValueError(
                f"abstract Phase 1 evidence addresses unknown requirement "
                f"{entry['requirement_id']}"
            )
        if requirement["type"] != entry["requirement_type"]:
            raise ValueError(
                f"abstract Phase 1 requirement type mismatch for "
                f"{entry['requirement_id']}"
            )
        if requirement.get("details", {}) != entry["details"]:
            raise ValueError(
                f"abstract Phase 1 requirement details mismatch for "
                f"{entry['requirement_id']}"
            )
        requirement["status"] = "verified"
        requirement["status_reviewed"] = True
        requirement["status_reason"] = (
            "Independent canonical metamodel and CRUD fixtures exercise this "
            "exact metaclass, generalization, or property declaration. "
            "Constraint semantics and derivation outcomes remain separate."
        )
        requirement["implementation_evidence"] = [
            {
                "id": entry["evidence"]["id"],
                "tests": entry["evidence"]["tests"],
                "scope": entry["evidence"]["scope"],
                "registry": "tools/omg-conformance/abstract_phase1_evidence.json",
            }
        ]
        changed += 1
    return changed


def main() -> int:
    try:
        from generate_part2a_requirements import build_inventory
    except ModuleNotFoundError:
        from .generate_part2a_requirements import build_inventory

    parser = argparse.ArgumentParser()
    parser.add_argument("--release-dir", type=Path, default=DEFAULT_RELEASE_DIR)
    parser.add_argument("--registry", type=Path, default=DEFAULT_REGISTRY)
    parser.add_argument(
        "--check", action="store_true", help="validate the checked-in registry"
    )
    args = parser.parse_args()
    inventory = build_inventory(args.release_dir)
    expected = canonical_json(build_registry(inventory["requirements"]))
    errors = validate_registry(json.loads(expected))
    if errors:
        raise SystemExit("; ".join(errors))
    if args.check:
        actual = args.registry.read_text(encoding="utf-8")
        if actual != expected:
            raise SystemExit(f"stale abstract Phase 1 evidence registry: {args.registry}")
    else:
        args.registry.write_text(expected, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

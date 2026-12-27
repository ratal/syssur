#!/usr/bin/env python3
"""Validate the OMG Systems Modeling API Part 3 route and E2E registry."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_REQUIREMENTS = (
    REPO_ROOT / "tools/omg-conformance/part3_requirements.json"
)
DEFAULT_OUTPUT = (
    REPO_ROOT / "tools/omg-conformance/part3_claim_certificate.json"
)
EXPECTED_FAMILIES = {
    "ProjectService": 5,
    "ElementNavigation": 4,
    "ProjectDataVersioning": 16,
    "QueryService": 7,
    "ExternalRelationship": 2,
    "ProjectUsage": 2,
}


def read_json(path: Path) -> dict[str, Any]:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise ValueError(f"cannot read {path}: {exc}") from exc
    except json.JSONDecodeError as exc:
        raise ValueError(f"invalid JSON in {path}: {exc}") from exc


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def route_block(source: str, path: str) -> str:
    needle = json.dumps(path)
    start = source.find(needle)
    if start < 0:
        return ""
    end = source.find(".route(", start + len(needle))
    return source[start : end if end >= 0 else len(source)]


def route_bound(method: str, path: str, handler: str, source: str) -> bool:
    block = route_block(source, path)
    call = rf"\b{method.lower()}\s*\(\s*{re.escape(handler)}\s*\)"
    return bool(block and re.search(call, block))


def operation_errors(
    requirements: dict[str, Any],
    route_source: str,
    e2e_source: str,
) -> list[dict[str, Any]]:
    errors: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    for operation in requirements.get("operations", []):
        operation_id = operation.get("id")
        if not isinstance(operation_id, str) or not operation_id:
            errors.append({"id": "<missing>", "kind": "missing-operation-id"})
            continue
        if operation_id in seen_ids:
            errors.append({"id": operation_id, "kind": "duplicate-operation-id"})
        seen_ids.add(operation_id)
        if operation.get("status") != "verified":
            errors.append(
                {
                    "id": operation_id,
                    "kind": "untested-operation",
                    "status": operation.get("status"),
                }
            )
        marker = operation.get("e2e_marker")
        if marker != operation_id or f"PART3-E2E: {marker}" not in e2e_source:
            errors.append(
                {
                    "id": operation_id,
                    "kind": "missing-e2e-marker",
                    "marker": marker,
                }
            )
        routes = operation.get("routes", [])
        if not routes:
            errors.append({"id": operation_id, "kind": "missing-route-binding"})
        for route in routes:
            method = str(route.get("method", "")).upper()
            path = str(route.get("path", ""))
            handler = str(route.get("handler", ""))
            if method not in {"GET", "POST", "PUT", "DELETE"}:
                errors.append(
                    {"id": operation_id, "kind": "invalid-method", "method": method}
                )
            elif not path.startswith(requirements["base_prefix"] + "/"):
                errors.append(
                    {"id": operation_id, "kind": "invalid-path", "path": path}
                )
            elif not handler.startswith("omg_api::"):
                errors.append(
                    {
                        "id": operation_id,
                        "kind": "invalid-handler",
                        "handler": handler,
                    }
                )
            elif not route_bound(method, path, handler, route_source):
                errors.append(
                    {
                        "id": operation_id,
                        "kind": "route-not-bound",
                        "method": method,
                        "path": path,
                        "handler": handler,
                    }
                )
    return errors


def build_certificate(registry_path: Path = DEFAULT_REQUIREMENTS) -> dict[str, Any]:
    requirements = read_json(registry_path)
    route_path = REPO_ROOT / requirements["route_source"]
    e2e_path = REPO_ROOT / requirements["e2e_source"]
    route_source = route_path.read_text(encoding="utf-8")
    e2e_source = e2e_path.read_text(encoding="utf-8")
    operations = requirements.get("operations", [])
    counts = Counter(operation.get("family") for operation in operations)
    errors = operation_errors(requirements, route_source, e2e_source)
    expected_counts = requirements.get("family_counts", {})
    for family, expected in expected_counts.items():
        if counts.get(family) != expected:
            errors.append(
                {
                    "id": family,
                    "kind": "family-count",
                    "expected": expected,
                    "actual": counts.get(family, 0),
                }
            )
    if expected_counts != EXPECTED_FAMILIES:
        errors.append(
            {
                "id": "family-count-contract",
                "kind": "registry-count-drift",
                "expected": EXPECTED_FAMILIES,
                "actual": expected_counts,
            }
        )
    blockers = [
        {
            "id": "PART3-ROUTE-E2E-EVIDENCE",
            "status": "blocking",
            "detail": (
                "Every Part 3 operation must bind to an exact REST route and "
                "have a focused marker in the Part 3 E2E test."
            ),
            "errors": errors,
        }
    ] if errors else []
    return {
        "schema_version": 1,
        "scope": (
            "Syssur Part 3 REST/HTTP PSM operation, route, and focused E2E "
            "implementation evidence; not an independent OMG conformance claim."
        ),
        "claim": {
            "result": "PASS" if not blockers else "FAIL",
            "fully_route_test_evidenced": not blockers,
            "fully_conformant": False,
        },
        "aggregate": {
            "operations": len(operations),
            "route_mappings": sum(
                len(operation.get("routes", [])) for operation in operations
            ),
            "verified_operations": sum(
                operation.get("status") == "verified" for operation in operations
            ),
            "families": dict(sorted(counts.items())),
        },
        "source_hashes": {
            "registry": sha256(registry_path),
            "routes": sha256(route_path),
            "e2e": sha256(e2e_path),
        },
        "blockers": blockers,
        "operations": operations,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", type=Path, default=DEFAULT_REQUIREMENTS)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument(
        "--check",
        action="store_true",
        help="fail if the checked-in certificate differs from regenerated evidence",
    )
    args = parser.parse_args()
    try:
        certificate = build_certificate(args.registry)
        expected = json.dumps(certificate, indent=2, sort_keys=True) + "\n"
        if args.check:
            actual = args.output.read_text(encoding="utf-8")
            if actual != expected:
                raise ValueError(
                    f"{args.output} is stale; regenerate without --check"
                )
        else:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(expected, encoding="utf-8")
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    if certificate["blockers"]:
        for blocker in certificate["blockers"]:
            print(json.dumps(blocker, indent=2))
        return 1
    print(
        "PASS: "
        f"{certificate['aggregate']['operations']} Part 3 operations, "
        f"{certificate['aggregate']['route_mappings']} route mappings, "
        "all focused E2E markers present"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Generate and validate requirement-keyed graphical renderer evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOLS_DIR.parents[1]
DEFAULT_REGISTRY = TOOLS_DIR / "graphical_notation_evidence.json"
DEFAULT_REQUIREMENTS = TOOLS_DIR / "part2a_requirements.json"
DEFAULT_ORACLES = TOOLS_DIR / "graphical_oracles.json"

NODE_CASES = (
    ("attribute", "AttributeUsage", "GenericElement", "«attribute»", "rect", 10.0, "attribute.svg", "1"),
    ("attribute-def", "AttributeDefinition", "GenericElement", "«attribute def»", "rect", 0.0, "attribute-def.svg", "1"),
    ("enumeration", "EnumerationUsage", "GenericElement", "«enum»", "rect", 10.0, "enumeration.svg", "1"),
    ("enumeration-def", "EnumerationDefinition", "GenericElement", "«enum def»", "rect", 0.0, "enumeration-def.svg", "1"),
    ("occurrence", "OccurrenceUsage", "GenericElement", "«occurrence»", "rect", 10.0, "occurrence.svg", "1"),
    ("occurrence-def", "OccurrenceDefinition", "GenericElement", "«occurrence def»", "rect", 0.0, "occurrence-def.svg", "1"),
    ("timeslice", "OccurrenceUsage", "GenericElement", "«timeslice»", "rect", 10.0, "timeslice.svg", "1"),
    ("snapshot", "OccurrenceUsage", "GenericElement", "«snapshot»", "rect", 10.0, "snapshot.svg", "1"),
    ("event-occurrence", "EventOccurrenceUsage", "GenericElement", "«event occurrence»", "rect", 10.0, "event-occurrence.svg", "1"),
    ("item", "ItemUsage", "GenericElement", "«item»", "rect", 10.0, "item.svg", "1"),
    ("item-def", "ItemDefinition", "GenericElement", "«item def»", "rect", 0.0, "item-def.svg", "1"),
    ("part", "PartUsage", "PartBlock", "«part»", "rect", 10.0, "part.svg", "1"),
    ("part-def", "PartDefinition", "PartBlock", "«part def»", "rect", 0.0, "part-def.svg", "1"),
    ("port-usage", "PortUsage", "GenericElement", "«port»", "rect", 10.0, "port-usage.svg", "1"),
    ("port-def", "PortDefinition", "GenericElement", "«port def»", "rect", 0.0, "port-def.svg", "1"),
    ("connection", "ConnectionUsage", "GenericElement", "«connection»", "rect", 10.0, "connection.svg", "1"),
    ("connection-def", "ConnectionDefinition", "GenericElement", "«connection def»", "rect", 0.0, "connection-def.svg", "1"),
    ("interface", "InterfaceUsage", "GenericElement", "«interface»", "rect", 10.0, "interface.svg", "1"),
    ("interface-def", "InterfaceDefinition", "GenericElement", "«interface def»", "rect", 0.0, "interface-def.svg", "1"),
    ("allocation", "AllocationUsage", "GenericElement", "«allocation»", "rect", 10.0, "allocation.svg", "1"),
    ("allocation-def", "AllocationDefinition", "GenericElement", "«allocation def»", "rect", 0.0, "allocation-def.svg", "1"),
    ("flow-def", "FlowDefinition", "GenericElement", "«flow def»", "rect", 0.0, "flow-def.svg", "1"),
    ("action", "ActionUsage", "ActionBox", "«action»", "rect", 10.0, "action.svg", "1"),
    ("action-def", "ActionDefinition", "ActionBox", "«action def»", "rect", 10.0, "action-def.svg", "1"),
    ("perform-action-usage", "PerformActionUsage", "ActionBox", "«perform action»", "rect", 10.0, "perform-action-usage.svg", "1"),
    ("accept-action-node", "AcceptActionUsage", "ActionBox", "«accept action»", "polygon", 0.0, "accept-action-node.svg", "1"),
    ("send-action-node", "SendActionUsage", "ActionBox", "«send action»", "polygon", 0.0, "send-action-node.svg", "1"),
    ("assign-action-node", "AssignmentActionUsage", "ActionBox", "«assign»", "rect", 10.0, "assign-action-node.svg", "1"),
    ("if-else-action-node", "IfActionUsage", "ActionBox", "«if»", "rect", 10.0, "if-else-action-node.svg", "1"),
    ("while-loop-action-node", "WhileLoopActionUsage", "ActionBox", "«loop»", "rect", 10.0, "while-loop-action-node.svg", "1"),
    ("for-loop-action-node", "ForLoopActionUsage", "ActionBox", "«loop»", "rect", 10.0, "for-loop-action-node.svg", "1"),
    ("terminate-node", "TerminateActionUsage", "TerminateCross", "«terminate»", "lines", 0.0, "terminate-node.svg", "1"),
    ("decision-node", "DecisionNode", "DecideDiamond", "«Decide»", "polygon", 0.0, "decision-node.svg", "1"),
    ("merge-node", "MergeNode", "MergeDiamond", "«Merge»", "polygon", 0.0, "merge-node.svg", "1"),
    ("fork-node", "ForkNode", "ForkJoinBar", "«Fork»", "rect", 2.0, "fork-node.svg", "1"),
    ("join-node", "JoinNode", "ForkJoinBar", "«Join»", "rect", 2.0, "join-node.svg", "1"),
    ("state", "StateUsage", "StateBox", "«state»", "rect", 14.0, "state.svg", "1"),
    ("state-def", "StateDefinition", "StateBox", "«state def»", "rect", 14.0, "state-def.svg", "1"),
    ("exhibit-state-usage", "ExhibitStateUsage", "StateBox", "«exhibit-state»", "rect", 14.0, "exhibit-state-usage.svg", "1"),
    ("calc", "CalculationUsage", "GenericElement", "«calc»", "rect", 10.0, "calc.svg", "1"),
    ("calc-def", "CalculationDefinition", "GenericElement", "«calc def»", "rect", 0.0, "calc-def.svg", "1"),
    ("constraint", "ConstraintUsage", "ConstraintCard", "«constraint»", "rect", 10.0, "constraint.svg", "1"),
    ("constraint-def", "ConstraintDefinition", "ConstraintCard", "«constraint def»", "rect", 0.0, "constraint-def.svg", "1"),
    ("requirement", "RequirementUsage", "RequirementCard", "«requirement»", "rect", 10.0, "requirement.svg", "1"),
    ("requirement-def", "RequirementDefinition", "RequirementCard", "«requirement def»", "rect", 0.0, "requirement-def.svg", "1"),
    ("satisfy-requirement-usage", "SatisfyRequirementUsage", "RequirementCard", "«satisfy requirement»", "rect", 10.0, "satisfy-requirement-usage.svg", "1"),
    ("concern", "ConcernUsage", "ConstraintCard", "«concern»", "rect", 10.0, "concern.svg", "1"),
    ("concern-def", "ConcernDefinition", "ConstraintCard", "«concern def»", "rect", 0.0, "concern-def.svg", "1"),
    ("analysis", "AnalysisCaseUsage", "GenericElement", "«analysis»", "rect", 10.0, "analysis.svg", "1"),
    ("analysis-def", "AnalysisCaseDefinition", "GenericElement", "«analysis def»", "rect", 0.0, "analysis-def.svg", "1"),
    ("verification", "VerificationCaseUsage", "GenericElement", "«verification»", "rect", 10.0, "verification.svg", "1"),
    ("verification-def", "VerificationCaseDefinition", "GenericElement", "«verification def»", "rect", 0.0, "verification-def.svg", "1"),
    ("use-case", "UseCaseUsage", "CaseOval", "«use case»", "ellipse", 0.0, "use-case.svg", "1"),
    ("use-case-def", "UseCaseDefinition", "CaseOval", "«use case def»", "ellipse", 0.0, "use-case-def.svg", "1"),
    ("include-use-case-usage", "IncludeUseCaseUsage", "CaseOval", "«include use case»", "ellipse", 0.0, "include-use-case-usage.svg", "1"),
    ("view", "ViewUsage", "GenericElement", "«view»", "rect", 10.0, "view.svg", "1"),
    ("view-def", "ViewDefinition", "GenericElement", "«view def»", "rect", 0.0, "view-def.svg", "1"),
    ("viewpoint", "ViewpointUsage", "GenericElement", "«viewpoint»", "rect", 10.0, "viewpoint.svg", "1"),
    ("viewpoint-def", "ViewpointDefinition", "GenericElement", "«viewpoint def»", "rect", 0.0, "viewpoint-def.svg", "1"),
    ("metadata-def", "MetadataDefinition", "GenericElement", "«metadata def»", "rect", 0.0, "metadata-def.svg", "1"),
    ("metadata-feature-annotation-node", "MetadataUsage", "CommentNote", "«metadata»", "polygon", 0.0, "metadata-feature-annotation-node.svg", "1"),
    ("package-node", "Package", "PackageFolder", "«package»", "path", 0.0, "package-with-name-in-tab.svg", "2"),
    ("comment-node", "Comment", "CommentNote", "«comment»", "polygon", 0.0, "comment-with-keyword.svg", "1/2"),
    ("textual-representation-node", "TextualRepresentation", "CommentNote", "«rep»", "polygon", 0.0, "textual-representation-node.svg", "1"),
)

EDGE_CASES = (
    ("annotation", "Annotation", "annotation-link", "annotation-link.svg", "dashed", "None"),
    ("binding", "Binding", "binding-connection", "binding-connection.svg", "solid", "None"),
    ("composition", "Composition", "composite-feature-membership", "composite-feature-membership.svg", "solid", "FilledDiamondStart"),
    ("connection", "Connection", "connection-graphical", "connection-graphical-1.svg", "solid", "None"),
    ("dependency", "Dependency", "binary-dependency", "binary-dependency.svg", "dashed", "OpenV"),
    ("feature-typing", "FeatureTyping", "definition", "definition.svg", "solid", "HollowTriangleColon"),
    ("flow", "Flow", "flow", "flow.svg", "solid", "FilledTriangle"),
    ("frame", "Frame", "frame-edge", "frame-edge.svg", "solid", "OpenV"),
    ("import", "Import", "import", "import.svg", "dashed", "OpenV"),
    ("include", "Include", "include-use-case-relationship", "include-use-case-relationship.svg", "solid", "OpenV"),
    ("interface", "Interface", "interface-connection", "interface-connection.svg", "solid", "None"),
    ("membership", "Membership", "owned-membership", "owned-membership.svg", "solid", "CirclePlusStart"),
    ("message", "Message", "message", "message.svg", "solid", "FilledTriangle"),
    ("reference-membership", "ReferenceMembership", "noncomposite-feature-membership", "noncomposite-feature-membership.svg", "solid", "HollowDiamondStart"),
    ("reference-subsetting", "ReferenceSubsetting", "reference-subsetting", "reference-subsetting.svg", "solid", "HollowTriangleDoubleColon"),
    ("redefinition", "Redefinition", "redefinition", "redefinition.svg", "solid", "HollowTriangleBar"),
    ("satisfy", "Satisfy", "satisfy-edge", "satisfy-edge.svg", "solid", "OpenV"),
    ("specialization", "Specialization", "subclassification", "subclassification.svg", "solid", "HollowTriangle"),
    ("subsetting", "Subsetting", "subsetting", "subsetting.svg", "solid", "HollowTriangle"),
    ("succession", "Succession", "aflow-succession", "aflow-succession.svg", "dashed", "OpenV"),
    ("succession-flow", "SuccessionFlow", "succession-flow", "succession-flow.svg", "dashed", "FilledTriangle"),
    ("transition", "Transition", "transition", "transition-1.svg", "solid", "OpenV"),
    ("verify", "Verify", "verify-relationship", "verify-relationship.svg", "solid", "OpenV"),
    ("allocate", "Allocate", "allocate-relationship", "allocate-relationship.svg", "solid", "OpenV"),
    ("expose", "Expose", "expose-r", "expose-r.svg", "dashed", "OpenV"),
)

COMPARTMENT_CASES = (
    ("attributes", "attributes-compartment"),
    ("items", "items-compartment"),
    ("parts", "parts-compartment"),
    ("constraints", "constraints-compartment"),
    ("requirements", "requirements-compartment"),
    ("actions", "actions-compartment"),
    ("states", "states-compartment"),
    ("doc", "documentation-compartment"),
    ("subject", "subject-compartment"),
    ("require constraints", "require-constraints-compartment"),
    ("assume constraints", "assume-constraints-compartment"),
    ("actors", "actors-compartment"),
    ("stakeholders", "stakeholders-compartment"),
    ("framed concerns", "frames-compartment"),
    ("state actions", "state-actions-compartment"),
    ("viewpoints", "viewpoints-compartment"),
    ("exposes", "exposes-compartment"),
    ("filters", "filters-compartment"),
    ("rendering", "rendering-compartment"),
    ("views", "views-compartment"),
)

NODE_STROKE_WIDTH = {
    "GenericElement": "1.3",
    "PartBlock": "1.3",
    "ActionBox": "1.4",
    "StateBox": "1.4",
    "RequirementCard": "1.4",
    "ConstraintCard": "1.4",
    "CaseOval": "1.4",
    "TerminateCross": "2.2",
    "DecideDiamond": "1.5",
    "MergeDiamond": "1.5",
    "PackageFolder": "1.3",
    "CommentNote": "1.2",
}


def canonical_json(data: object) -> str:
    return json.dumps(data, indent=2, sort_keys=False, ensure_ascii=False) + "\n"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def production_requirements(requirements: list[dict], production: str) -> list[str]:
    rows = []
    for requirement in requirements:
        details = requirement.get("details", {})
        if (
            details.get("production") == production
            and requirement["type"] == "bnf-production-alternative"
        ):
            rows.append(requirement["id"])
    return rows


def glyph_requirements(requirements: list[dict], production: str) -> list[str]:
    return [
        requirement["id"]
        for requirement in requirements
        if requirement["type"] == "graphical-glyph-style"
        and requirement.get("details", {}).get("production") == production
    ]


def matching_stereotype_requirements(
    requirements: list[dict], production: str, rendered_texts: list[str]
) -> list[str]:
    owners = sorted(
        set(item[0] for item in NODE_CASES).union(item[2] for item in EDGE_CASES),
        key=len,
        reverse=True,
    )
    result = []
    for requirement in requirements:
        details = requirement.get("details", {})
        source_production = details.get("production", "")
        owner = next(
            (
                candidate
                for candidate in owners
                if source_production == candidate
                or source_production.startswith(f"{candidate}-")
            ),
            None,
        )
        if owner != production:
            continue
        if requirement["type"] == "graphical-stereotype":
            value = details.get("stereotype", "")
            expected_words = [
                word
                for word in re.findall(r"[a-z][a-z-]*", value.lower())
                if word not in {
                    "definitionprefix",
                    "occurrenceusageprefix",
                    "usageprefix",
                    "basicdefinitionprefix",
                    "basicusageprefix",
                    "definitionextensionkeyword",
                    "usageextensionkeyword",
                    "keyword",
                }
            ]
            if expected_words and any(
                actual_words
                and all(word in expected_words for word in actual_words)
                for actual_words in (
                    re.findall(
                        r"[a-z][a-z-]*",
                        text.replace("«", "").replace("»", "").lower(),
                    )
                    for text in rendered_texts
                )
            ):
                result.append(requirement["id"])
    return result


def build_registry(requirements_path: Path, oracles_path: Path) -> dict:
    inventory = json.loads(requirements_path.read_text(encoding="utf-8"))
    oracles = json.loads(oracles_path.read_text(encoding="utf-8"))
    requirements = inventory["requirements"]
    productions = {item["name"]: item for item in oracles["productions"]}
    cases = []

    for production, metaclass, shape, stereotype, outline, rx, glyph, alt in NODE_CASES:
        oracle = productions.get(production)
        if oracle is None:
            raise ValueError(f"unknown node oracle production: {production}")
        selected = set(str(alt).split("/"))
        ids = [
            requirement["id"]
            for requirement in requirements
            if requirement["type"] == "bnf-production-alternative"
            and requirement.get("details", {}).get("production") == production
            and str(requirement.get("details", {}).get("alternative")) in selected
        ]
        ids += glyph_requirements(requirements, production)
        texts = [stereotype]
        if shape not in {
            "CommentNote",
            "PackageFolder",
            "TerminateCross",
            "DecideDiamond",
            "MergeDiamond",
            "ForkJoinBar",
        }:
            title = f"Example : ExampleType"
            if shape not in {"RequirementCard", "ConstraintCard"}:
                title += " [2]"
            texts.append(f"{stereotype} {title}")
        ids += matching_stereotype_requirements(requirements, production, texts)
        cases.append(
            {
                "id": f"node-{production}",
                "kind": "node",
                "harness": "crates/syssur-export/tests/graphical_evidence.rs::requirement_keyed_node_evidence_matches_pinned_oracle",
                "requirement_ids": sorted(set(ids)),
                "oracle": {
                    "production": production,
                    "alternatives": sorted(selected),
                    "glyph": glyph,
                    "glyph_sha256": oracles["glyphs"][glyph]["sha256"],
                },
                "expected": {
                    "metaclass": metaclass,
                    "shape": shape,
                    "stereotype": stereotype,
                    "outline": outline,
                    "corner_radius": rx,
                    "stroke_width": NODE_STROKE_WIDTH.get(shape),
                    "bounds": {"width": 240.0, "height": 140.0},
                },
            }
        )

    for case_id, relationship, production, glyph, line, arrow in EDGE_CASES:
        ids = production_requirements(requirements, production)
        ids += glyph_requirements(requirements, production)
        default_label = {
            "Binding": "=",
            "Allocate": "«allocate»",
            "Dependency": "«dependency»",
            "Expose": "«expose»",
            "Frame": "«frame»",
            "Import": "«import»",
            "Include": "«include»",
            "Satisfy": "«satisfy»",
            "Succession": "«then»",
            "Verify": "«verify»",
            "Flow": "«flow»",
            "SuccessionFlow": "«succession flow»",
        }.get(relationship)
        rendered = [default_label] if default_label else []
        ids += matching_stereotype_requirements(requirements, production, rendered)
        cases.append(
            {
                "id": f"edge-{case_id}",
                "kind": "edge",
                "harness": "crates/syssur-export/tests/graphical_evidence.rs::requirement_keyed_edge_evidence_matches_pinned_oracle",
                "requirement_ids": sorted(set(ids)),
                "oracle": {
                    "production": production,
                    "glyph": glyph,
                    "glyph_sha256": oracles["glyphs"][glyph]["sha256"],
                },
                "expected": {
                    "relationship": relationship,
                    "line": line,
                    "arrow": arrow,
                    "label": default_label,
                    "source_cardinalities": ["0", "1", "0..1", "1..*"],
                    "target_cardinalities": ["0..1", "1", "1..*", "*"],
                },
            }
        )

    for heading, production in COMPARTMENT_CASES:
        oracle = productions.get(production)
        if oracle is None:
            raise ValueError(f"unknown compartment oracle production: {production}")
        glyph = oracle["alternatives"][0]["glyphs"][0]
        ids = production_requirements(requirements, production)
        ids += glyph_requirements(requirements, production)
        ids += [
            requirement["id"]
            for requirement in requirements
            if requirement["type"] == "graphical-compartment"
            and requirement.get("details", {}).get("production") == production
        ]
        cases.append(
            {
                "id": f"compartment-{production}",
                "kind": "compartment",
                "harness": "crates/syssur-export/tests/graphical_evidence.rs::requirement_keyed_compartment_evidence_matches_pinned_oracle",
                "requirement_ids": sorted(set(ids)),
                "oracle": {
                    "production": production,
                    "glyph": glyph,
                    "glyph_sha256": oracles["glyphs"][glyph]["sha256"],
                },
                "expected": {
                    "heading": heading,
                    "entries": [
                        "first Ω entry",
                        "second 日本語 entry",
                    ],
                    "overflow_marker": "…",
                },
            }
        )

    cardinality_productions = {
        "c-adornment",
        "flow-label",
        "message-label",
        "param-label",
        "port-label",
        "proxy-label",
    }
    cardinality_ids = [
        requirement["id"]
        for requirement in requirements
        if requirement["type"] == "graphical-cardinality"
        and requirement.get("details", {}).get("production")
        in cardinality_productions
    ]
    cases.append(
        {
            "id": "cardinality-end-labels",
            "kind": "cardinality",
            "harness": "crates/syssur-export/tests/graphical_evidence.rs::requirement_keyed_cardinality_evidence_matches_exact_text",
            "requirement_ids": sorted(cardinality_ids),
            "oracle": {
                "productions": sorted(cardinality_productions),
            },
            "expected": {
                "source": ["0", "1", "0..1", "1..*"],
                "target": ["*", "1", "1..*", "0..1"],
            },
        }
    )

    requirement_by_id = {item["id"]: item for item in requirements}
    for case in cases:
        case["expected"]["labels"] = [
            {
                "requirement_id": requirement_id,
                "text": requirement_by_id[requirement_id]["details"]["label"],
            }
            for requirement_id in case["requirement_ids"]
            if requirement_by_id[requirement_id]["type"] == "graphical-label"
        ]

    addressed = sorted(
        {
            requirement_id
            for case in cases
            for requirement_id in case["requirement_ids"]
        }
    )
    by_type: dict[str, int] = {}
    for requirement_id in addressed:
        requirement = requirement_by_id[requirement_id]
        by_type[requirement["type"]] = by_type.get(requirement["type"], 0) + 1
    return {
        "schema_version": 1,
        "scope_note": (
            "Requirement-keyed executable comparisons for bounded graphical "
            "constructs. Each verified row is independently checked in native "
            "notation IR and SVG against pinned OMG KGBNF/SVG identity."
        ),
        "oracle_sha256": sha256(oracles_path),
        "oracle_source_sha256": oracles["sources"]["kgbnf_sha256"],
        "case_count": len(cases),
        "addressed_requirement_count": len(addressed),
        "addressed_by_type": dict(sorted(by_type.items())),
        "cases": cases,
    }


def validate_registry(registry: dict, requirements_path: Path, oracles_path: Path) -> list[str]:
    errors = []
    inventory = json.loads(requirements_path.read_text(encoding="utf-8"))
    oracles = json.loads(oracles_path.read_text(encoding="utf-8"))
    requirements = {item["id"]: item for item in inventory["requirements"]}
    seen = set()
    for case in registry.get("cases", []):
        if not case.get("requirement_ids"):
            errors.append(f"{case.get('id')}: no addressed requirements")
        expected_labels = case.get("expected", {}).get("labels")
        if not isinstance(expected_labels, list):
            errors.append(f"{case.get('id')}: missing expected labels")
        registered_label_ids = {
            entry.get("requirement_id") for entry in (expected_labels or [])
        }
        actual_label_ids = {
            requirement_id
            for requirement_id in case.get("requirement_ids", [])
            if requirements.get(requirement_id, {}).get("type")
            == "graphical-label"
        }
        if registered_label_ids != actual_label_ids:
            errors.append(f"{case.get('id')}: expected labels do not match registry")
        for requirement_id in case.get("requirement_ids", []):
            if requirement_id not in requirements:
                errors.append(f"{case.get('id')}: unknown requirement {requirement_id}")
            if requirement_id in seen:
                errors.append(f"{case.get('id')}: duplicate requirement {requirement_id}")
            seen.add(requirement_id)
            if requirements.get(requirement_id, {}).get("dimension") != "graphical-syntax":
                errors.append(f"{case.get('id')}: non-graphical requirement {requirement_id}")
            if requirements.get(requirement_id, {}).get("type") == "graphical-label":
                expected = next(
                    (
                        entry.get("text")
                        for entry in (expected_labels or [])
                        if entry.get("requirement_id") == requirement_id
                    ),
                    None,
                )
                if expected != requirements[requirement_id]["details"]["label"]:
                    errors.append(
                        f"{case.get('id')}: label text mismatch for {requirement_id}"
                    )
    if registry.get("oracle_sha256") != sha256(oracles_path):
        errors.append("graphical oracle SHA-256 drift")
    if registry.get("oracle_source_sha256") != oracles["sources"]["kgbnf_sha256"]:
        errors.append("KGBNF source SHA-256 drift")
    if registry.get("addressed_requirement_count") != len(seen):
        errors.append("addressed requirement count is inconsistent")
    return errors


def apply_evidence(
    requirements: list[dict], registry: dict, requirements_path: Path, oracles_path: Path
) -> int:
    errors = validate_registry(registry, requirements_path, oracles_path)
    if errors:
        raise ValueError("; ".join(errors))
    by_id = {requirement["id"]: requirement for requirement in requirements}
    changed = 0
    for case in registry["cases"]:
        for requirement_id in case["requirement_ids"]:
            requirement = by_id.get(requirement_id)
            if requirement is None:
                raise ValueError(
                    f"graphical evidence addresses unknown requirement {requirement_id}"
                )
            requirement["status"] = "verified"
            requirement["status_reviewed"] = True
            requirement["status_reason"] = (
                "Independent native-notation and SVG assertions match the exact "
                "pinned KGBNF production or reference glyph, including structure, "
                "text, style, cardinality, and compartment evidence within the "
                "bounded case registry."
            )
            requirement["implementation_evidence"] = [
                {
                    "id": "phase3-requirement-keyed-graphical-evidence",
                    "tests": [case["harness"]],
                    "scope": (
                        "Pinned OMG KGBNF/SVG identity plus executable native "
                        "notation and SVG comparisons for this exact requirement."
                    ),
                    "registry": (
                        "tools/omg-conformance/graphical_notation_evidence.json"
                    ),
                    "case": case["id"],
                    "oracle": case["oracle"],
                }
            ]
            changed += 1
    return changed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--requirements", type=Path, default=DEFAULT_REQUIREMENTS)
    parser.add_argument("--oracles", type=Path, default=DEFAULT_ORACLES)
    parser.add_argument("--output", type=Path, default=DEFAULT_REGISTRY)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    generated = build_registry(args.requirements, args.oracles)
    rendered = canonical_json(generated)
    errors = validate_registry(generated, args.requirements, args.oracles)
    if args.check:
        existing = args.output.read_text(encoding="utf-8") if args.output.exists() else ""
        if existing != rendered:
            errors.append(f"{args.output} is stale")
    else:
        args.output.write_text(rendered, encoding="utf-8")
    if errors:
        for error in errors:
            print(f"ERROR: {error}")
        return 1
    print(
        f"Graphical evidence: {generated['case_count']} cases, "
        f"{generated['addressed_requirement_count']} requirements -> {args.output}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

import copy
import json
import sys
import unittest
from collections import Counter
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from abstract_phase1_evidence import (  # noqa: E402
    EXCLUSIONS,
    apply_evidence,
    build_registry,
    canonical_json,
    validate_registry,
)
from generate_part2a_requirements import build_inventory  # noqa: E402


class AbstractPhase1EvidenceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        release = REPO_ROOT / "SysML-v2-Release"
        if not release.is_dir():
            raise unittest.SkipTest("pinned SysML-v2-Release checkout is unavailable")
        cls.inventory = build_inventory(release)
        cls.registry_path = TOOLS_DIR / "abstract_phase1_evidence.json"
        cls.registry = json.loads(cls.registry_path.read_text(encoding="utf-8"))

    def test_checked_in_registry_is_exact_and_current(self):
        self.assertEqual(validate_registry(self.registry), [])
        expected = canonical_json(build_registry(self.inventory["requirements"]))
        self.assertEqual(self.registry_path.read_text(encoding="utf-8"), expected)
        self.assertEqual(self.registry["entry_count"], 422)
        self.assertEqual(
            self.registry["counts"],
            {
                "concrete-metaclass": 89,
                "inheritance-rule": 116,
                "metaclass-property": 18,
                "metaclass-relationship": 199,
            },
        )
        self.assertEqual(self.registry["exclusions"], EXCLUSIONS)

    def test_only_exact_structural_rows_receive_evidence(self):
        requirements = copy.deepcopy(self.inventory["requirements"])
        selected_ids = {
            entry["requirement_id"] for entry in self.registry["entries"]
        }
        for item in requirements:
            if item["id"] in selected_ids:
                item["status"] = (
                    "partial"
                    if item["type"] == "concrete-metaclass"
                    or item.get("details", {}).get("derived") is False
                    else "unsupported"
                )
        selected_before = Counter(
            item["status"] for item in requirements if item["id"] in selected_ids
        )
        self.assertEqual(selected_before, Counter({"unsupported": 312, "partial": 110}))

        before = Counter(item["status"] for item in requirements)
        self.assertEqual(apply_evidence(requirements, self.registry), 422)
        after = Counter(item["status"] for item in requirements)
        self.assertEqual(after["unsupported"], before["unsupported"] - 312)
        self.assertEqual(after["partial"], before["partial"] - 110)
        self.assertEqual(after["verified"], before["verified"] + 422)
        self.assertEqual(after["blocked-upstream"], before["blocked-upstream"])
        addressed = [
            item for item in requirements if item["id"] in selected_ids
        ]
        self.assertTrue(all(item["status"] == "verified" for item in addressed))
        self.assertTrue(
            all(
                item["implementation_evidence"][0]["id"]
                == "abstract-phase1-canonical-structure"
                for item in addressed
            )
        )

        excluded = [
            item
            for item in requirements
            if item["type"] == "metaclass-relationship"
            and item.get("details", {}).get("owner") == "SendActionUsage"
            and item.get("details", {}).get("property") == "payloadArgument"
        ]
        self.assertEqual(len(excluded), 1)
        self.assertEqual(excluded[0]["status"], "unsupported")
        self.assertNotIn(excluded[0]["id"], selected_ids)

    def test_constraint_and_derivation_rows_are_not_promoted(self):
        promoted_types = {
            entry["requirement_type"] for entry in self.registry["entries"]
        }
        self.assertEqual(
            promoted_types,
            {
                "concrete-metaclass",
                "inheritance-rule",
                "metaclass-property",
                "metaclass-relationship",
            },
        )
        self.assertFalse(
            any("constraint" in evidence_type for evidence_type in promoted_types)
        )
        self.assertFalse(
            any("derivation" in evidence_type for evidence_type in promoted_types)
        )


if __name__ == "__main__":
    unittest.main()

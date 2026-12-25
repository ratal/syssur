import copy
import sys
import unittest
from collections import Counter
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_part2b_requirements import (  # noqa: E402
    ALLOWED_STATUSES,
    EXPECTED_UNIT_COUNTS,
    build_inventory,
    requirement_id,
    validate_inventory,
)


class Part2bRequirementsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        release = REPO_ROOT / "SysML-v2-Release"
        if not release.is_dir():
            raise unittest.SkipTest("pinned SysML-v2-Release checkout is unavailable")
        try:
            cls.inventory = build_inventory(release)
        except FileNotFoundError as exc:
            raise unittest.SkipTest(str(exc)) from exc

    def test_revision_pinned_inventory_has_all_903_units(self):
        inventory = self.inventory
        self.assertEqual(validate_inventory(inventory), [])
        self.assertTrue(inventory["crosschecks"]["valid"])
        self.assertEqual(
            inventory["revision"]["release"],
            "15e8a465123a86a928d0021febdcaddcd8294679",
        )
        self.assertEqual(
            inventory["revision"]["toolkit"],
            "15baacf60668eb8cb88a494005c5ff7058b35103",
        )
        self.assertEqual(inventory["expected_named_units"], 903)
        self.assertEqual(inventory["named_unit_counts"], EXPECTED_UNIT_COUNTS)
        self.assertEqual(inventory["crosschecks"]["unique_named_units"], 901)
        units = [
            requirement
            for requirement in inventory["requirements"]
            if requirement["type"].endswith("-unit")
        ]
        self.assertEqual(len(units), 903)
        self.assertEqual(len({requirement["id"] for requirement in units}), 903)

    def test_all_units_have_reviewable_source_and_target_contract(self):
        units = [
            requirement
            for requirement in self.inventory["requirements"]
            if requirement["type"].endswith("-unit")
        ]
        self.assertTrue(all(requirement["details"]["specification_text"] for requirement in units))
        self.assertTrue(all(requirement["details"]["target_type"] for requirement in units))
        self.assertTrue(all(requirement["source"]["locator"] for requirement in units))
        self.assertTrue(all(requirement["evidence_expectations"] for requirement in units))
        self.assertTrue(
            all(requirement["status"] in ALLOWED_STATUSES for requirement in units)
        )
        self.assertEqual(
            Counter(requirement["status"] for requirement in units),
            Counter({"partial": 897, "blocked-specification": 6}),
        )
        self.assertTrue(
            all(
                requirement["implementation_evidence"]
                for requirement in units
                if requirement["status"] == "partial"
            )
        )
        self.assertEqual(self.inventory["crosschecks"]["partial_units"], 897)

    def test_helpers_library_and_duplicate_names_are_explicit(self):
        inventory = self.inventory
        types = Counter(r["type"] for r in inventory["requirements"])
        self.assertGreaterEqual(types["helper-operation"], 20)
        self.assertGreaterEqual(types["v1-library-member"], 17)
        self.assertEqual(
            inventory["duplicate_name_cross_index"],
            {
                "ChangeTriggerReferenceUsage_Mapping": [
                    "7.7.5.2.22",
                    "7.7.11.2.1",
                ],
                "TimeTriggerReferenceUsage_Mapping": [
                    "7.7.5.2.50",
                    "7.7.11.2.17",
                ],
            },
        )
        self.assertTrue(inventory["specification_gaps"])
        self.assertTrue(
            any(
                r["status"] == "blocked-specification"
                for r in inventory["requirements"]
            )
        )

    def test_stable_ids_are_clause_sensitive(self):
        base = requirement_id("mapping-unit", "7.7.5.2.18")
        self.assertEqual(base, requirement_id("mapping-unit", "7.7.5.2.18"))
        self.assertNotEqual(base, requirement_id("mapping-unit", "7.7.9.2.16"))

    def test_validation_rejects_unknown_unreviewed_or_stale_units(self):
        unknown = copy.deepcopy(self.inventory)
        unknown["requirements"][0]["status"] = "covered"
        self.assertTrue(any("invalid status" in error for error in validate_inventory(unknown)))

        unreviewed = copy.deepcopy(self.inventory)
        unreviewed["requirements"][0]["status"] = "verified"
        unreviewed["requirements"][0]["status_reviewed"] = False
        self.assertTrue(
            any("unreviewed status" in error for error in validate_inventory(unreviewed))
        )

        missing = copy.deepcopy(self.inventory)
        unit = next(r for r in missing["requirements"] if r["type"].endswith("-unit"))
        missing["requirements"].remove(unit)
        self.assertTrue(any("expected 903" in error for error in validate_inventory(missing)))


if __name__ == "__main__":
    unittest.main()

import json
import sys
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from graphical_notation_evidence import (  # noqa: E402
    build_registry,
    canonical_json,
    validate_registry,
)


class GraphicalNotationEvidenceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.requirements = TOOLS_DIR / "part2a_requirements.json"
        cls.oracles = TOOLS_DIR / "graphical_oracles.json"
        cls.registry_path = TOOLS_DIR / "graphical_notation_evidence.json"
        cls.registry = build_registry(cls.requirements, cls.oracles)

    def test_checked_in_registry_is_reproducible_and_exactly_keyed(self):
        self.assertEqual(
            self.registry_path.read_text(encoding="utf-8"),
            canonical_json(self.registry),
        )
        self.assertEqual(
            validate_registry(self.registry, self.requirements, self.oracles),
            [],
        )
        self.assertEqual(self.registry["case_count"], 110)
        self.assertEqual(self.registry["addressed_requirement_count"], 292)
        self.assertEqual(
            self.registry["addressed_by_type"],
            {
                "bnf-production-alternative": 112,
                "graphical-cardinality": 6,
                "graphical-compartment": 20,
                "graphical-glyph-style": 108,
                "graphical-stereotype": 46,
            },
        )

    def test_every_case_pins_an_independent_oracle_and_rust_harness(self):
        oracles = json.loads(self.oracles.read_text(encoding="utf-8"))
        seen = set()
        for case in self.registry["cases"]:
            self.assertTrue(case["harness"].startswith("crates/syssur-export/tests/"))
            self.assertTrue(case["requirement_ids"])
            for requirement_id in case["requirement_ids"]:
                self.assertNotIn(requirement_id, seen)
                seen.add(requirement_id)
            if "glyph" in case["oracle"]:
                self.assertEqual(
                    case["oracle"]["glyph_sha256"],
                    oracles["glyphs"][case["oracle"]["glyph"]]["sha256"],
                )
            if "production" in case["oracle"]:
                self.assertIn(
                    case["oracle"]["production"],
                    {item["name"] for item in oracles["productions"]},
                )
            requirement_ids = set(case["requirement_ids"])
            label_rows = json.loads(
                (TOOLS_DIR / "part2a_requirements.json").read_text(encoding="utf-8")
            )
            label_by_id = {
                item["id"]: item
                for item in label_rows["requirements"]
                if item["type"] == "graphical-label"
            }
            self.assertEqual(
                {
                    row["requirement_id"] for row in case["expected"]["labels"]
                },
                requirement_ids & label_by_id.keys(),
            )
            for row in case["expected"]["labels"]:
                self.assertEqual(
                    row["text"],
                    label_by_id[row["requirement_id"]]["details"]["label"],
                )

    def test_composite_graphical_label_tokens_are_not_promoted(self):
        self.assertEqual(
            self.registry["addressed_by_type"].get("graphical-label", 0), 0
        )
        for case in self.registry["cases"]:
            self.assertEqual(case["expected"]["labels"], [])

    def test_unsupported_rows_remain_explicitly_outside_registry(self):
        inventory = json.loads(self.requirements.read_text(encoding="utf-8"))
        addressed = {
            requirement_id
            for case in self.registry["cases"]
            for requirement_id in case["requirement_ids"]
        }
        graphical = [
            item
            for item in inventory["requirements"]
            if item["dimension"] == "graphical-syntax"
        ]
        unsupported = [
            item
            for item in graphical
            if item["status"] == "unsupported" and item["id"] not in addressed
        ]
        self.assertGreater(len(unsupported), 1000)
        self.assertTrue(
            any(
                item["type"] == "graphical-compartment"
                and item["details"]["production"] == "compartment"
                for item in unsupported
            )
        )
        standard_views = [
            item for item in graphical if item["type"] == "standard-view"
        ]
        self.assertEqual(len(standard_views), 8)
        self.assertTrue(
            all(item["status"] == "verified" for item in standard_views)
        )


if __name__ == "__main__":
    unittest.main()

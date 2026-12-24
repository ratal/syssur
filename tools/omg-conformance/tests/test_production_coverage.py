import sys
import unittest
import json
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_production_coverage import (  # noqa: E402
    SOURCES,
    build_manifest,
    load_evidence,
    parse_source,
    split_top_level_alternatives,
)
from generate_textual_cases import generate  # noqa: E402


class ProductionCoverageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.release = REPO_ROOT / "SysML-v2-Release"
        if not cls.release.is_dir():
            raise unittest.SkipTest("pinned SysML-v2-Release checkout is unavailable")
        cls.sources = [parse_source(source, cls.release) for source in SOURCES]
        cls.evidence = load_evidence(
            TOOLS_DIR / "production_coverage_evidence.json"
        )
        cls.manifest = build_manifest(cls.sources, cls.evidence)

    def test_split_only_splits_top_level_grammar_bars(self):
        self.assertEqual(
            split_top_level_alternatives("'|' | ('a' | 'b') | C"),
            ["'|'", "('a' | 'b')", "C"],
        )

    def test_every_source_declaration_and_alternative_is_in_inventory(self):
        for spec, inventory in zip(SOURCES, self.sources):
            path = self.release / "bnf" / spec["file"]
            declarations = sum(
                bool(spec["start"].match(line.strip()))
                for line in path.read_text(encoding="utf-8").splitlines()
            )
            self.assertEqual(inventory["declaration_count"], declarations)
            self.assertTrue(all(p["alternatives"] for p in inventory["productions"]))
            self.assertEqual(
                inventory["alternative_count"],
                sum(len(p["alternatives"]) for p in inventory["productions"]),
            )

    def test_manifest_contains_exactly_one_status_per_alternative(self):
        expected = {
            alternative["id"]
            for source in self.sources
            for production in source["productions"]
            for alternative in production["alternatives"]
        }
        actual = [
            alternative["id"]
            for production in self.manifest["productions"]
            for alternative in production["alternative_statuses"]
        ]
        self.assertEqual(set(actual), expected)
        self.assertEqual(len(actual), len(expected))
        self.assertEqual(
            self.manifest["summary"]["alternative_count"],
            len(expected),
        )

    def test_uncovered_entries_are_explicitly_unsupported(self):
        for production in self.manifest["productions"]:
            for alternative in production["alternative_statuses"]:
                if alternative["status"] == "covered":
                    self.assertTrue(alternative["evidence_ids"])
                    self.assertIsNone(alternative["unsupported_reason"])
                else:
                    self.assertFalse(alternative["evidence_ids"])
                    self.assertTrue(alternative["unsupported_reason"])

    def test_phase2_textual_cases_are_complete_and_blockers_are_exact(self):
        generated = generate(self.release)
        checked = json.loads(
            (TOOLS_DIR / "textual_production_cases.json").read_text(encoding="utf-8")
        )
        blockers = json.loads(
            (TOOLS_DIR / "textual_production_blockers.json").read_text(encoding="utf-8")
        )["blockers"]
        self.assertEqual(checked, generated)
        case_ids = {case["id"] for case in checked["cases"]}
        blocker_ids = {blocker["id"] for blocker in blockers}
        self.assertTrue(blocker_ids)
        self.assertTrue(blocker_ids < case_ids)
        self.assertEqual(len(blocker_ids), len(blockers))
        self.assertTrue(all(blocker["diagnostic"] for blocker in blockers))


if __name__ == "__main__":
    unittest.main()

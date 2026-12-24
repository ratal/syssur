import copy
import sys
import unittest
from collections import Counter
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_part2a_requirements import (  # noqa: E402
    ALLOWED_STATUSES,
    build_inventory,
    requirement_id,
    validate_inventory,
)


class Part2aRequirementsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        release = REPO_ROOT / "SysML-v2-Release"
        if not release.is_dir():
            raise unittest.SkipTest("pinned SysML-v2-Release checkout is unavailable")
        try:
            cls.inventory = build_inventory(release)
        except FileNotFoundError as exc:
            raise unittest.SkipTest(str(exc)) from exc

    def test_revision_pinned_inventory_has_all_contract_fields(self):
        inventory = self.inventory
        self.assertTrue(inventory["crosschecks"]["valid"])
        self.assertEqual(inventory["revision"]["release"], "15e8a465123a86a928d0021febdcaddcd8294679")
        self.assertEqual(inventory["revision"]["toolkit"], "15baacf60668eb8cb88a494005c5ff7058b35103")
        self.assertEqual(inventory["revision"]["metamodel_uri"], "https://www.omg.org/spec/SysML/20250201")
        self.assertEqual(validate_inventory(inventory), [])

        ids = [requirement["id"] for requirement in inventory["requirements"]]
        self.assertEqual(len(ids), len(set(ids)))
        for requirement in inventory["requirements"]:
            self.assertIn(requirement["status"], ALLOWED_STATUSES)
            self.assertTrue(requirement["clause"])
            self.assertTrue(requirement["source"]["path"])
            self.assertIn("table", requirement["source"])
            self.assertTrue(requirement["evidence_expectations"])

    def test_all_machine_readable_source_censuses_are_complete(self):
        checks = self.inventory["crosschecks"]
        self.assertEqual(
            {
                name: value["alternatives"]
                for name, value in checks["bnf"]["source_counts"].items()
            },
            {
                "sysml-textual": 693,
                "kerml-textual": 659,
                "sysml-graphical": 902,
            },
        )
        self.assertEqual(checks["pdf"]["concrete_metaclass_count"], 89)
        self.assertEqual(checks["pdf"]["property_declaration_count"], 218)
        self.assertEqual(checks["pdf"]["constraint_count"], 365)
        self.assertEqual(checks["official_corpus"]["text_file_count"], 94)
        self.assertEqual(checks["official_corpus"]["xmi_file_count"], 94)
        self.assertEqual(checks["official_corpus"]["xmi_implied_file_count"], 94)
        self.assertEqual(checks["official_corpus"]["kpar_count"], 10)
        self.assertEqual(checks["official_corpus"]["kpar_text_mismatches"], [])
        self.assertEqual(checks["official_corpus"]["kpar_checksum_errors"], [])
        self.assertEqual(checks["standard_views"]["count"], 8)

        by_type = Counter(r["type"] for r in self.inventory["requirements"])
        self.assertEqual(by_type["bnf-production-alternative"], 2254)
        self.assertEqual(
            by_type["derivation-constraint"]
            + by_type["validation-constraint"]
            + by_type["semantic-constraint"],
            365,
        )

    def test_stable_id_is_deterministic_and_sensitive_to_source_identity(self):
        self.assertEqual(
            requirement_id("textual-syntax", "bnf", "sysml-textual:Package:1"),
            requirement_id("textual-syntax", "bnf", "sysml-textual:Package:1"),
        )
        self.assertNotEqual(
            requirement_id("textual-syntax", "bnf", "sysml-textual:Package:1"),
            requirement_id("textual-syntax", "bnf", "sysml-textual:Package:2"),
        )

    def test_validation_rejects_unknown_or_unreviewed_statuses(self):
        unknown = copy.deepcopy(self.inventory)
        unknown["requirements"][0]["status"] = "covered"
        self.assertTrue(any("invalid status" in error for error in validate_inventory(unknown)))

        unreviewed = copy.deepcopy(self.inventory)
        unreviewed["requirements"][0]["status"] = "verified"
        unreviewed["requirements"][0]["status_reviewed"] = False
        self.assertTrue(
            any("unreviewed status" in error for error in validate_inventory(unreviewed))
        )

    def test_phase_one_and_phase_two_only_record_executed_evidence(self):
        self.assertIn("not a conformance", self.inventory["scope_note"])
        partial = [r for r in self.inventory["requirements"] if r["status"] == "partial"]
        self.assertTrue(partial)
        self.assertTrue(
            all(
                r["type"] == "concrete-metaclass"
                or r["type"] == "library-representation"
                or (
                    r["type"] in {"metaclass-property", "metaclass-relationship"}
                    and r["details"]["derived"] is False
                )
                for r in partial
            )
        )
        self.assertTrue(all(r["status_reviewed"] and r.get("implementation_evidence") for r in partial))
        verified_textual = [
            r
            for r in self.inventory["requirements"]
            if r["dimension"] == "textual-syntax" and r["status"] == "verified"
        ]
        self.assertEqual(len(verified_textual), 1247)
        self.assertTrue(
            all(
                r["status_reviewed"] and r.get("implementation_evidence")
                for r in verified_textual
            )
        )
        phase2 = self.inventory["crosschecks"]["phase2_textual"]
        self.assertEqual(phase2["parser_formatter_blocker_count"], 93)
        self.assertEqual(phase2["known_ambiguous_reference_count"], 20)
        self.assertTrue(self.inventory["manual_extraction_gaps"])
        phase3 = self.inventory["crosschecks"]["phase3_graphical"]
        self.assertEqual(phase3["independent_production_count"], 525)
        self.assertEqual(phase3["independent_alternative_count"], 902)
        self.assertEqual(phase3["independent_compartment_count"], 130)
        self.assertEqual(phase3["independent_glyph_count"], 272)
        self.assertEqual(phase3["verified_standard_view_count"], 5)
        self.assertEqual(phase3["verified_compartment_count"], 130)
        verified_views = [
            r
            for r in self.inventory["requirements"]
            if r["type"] == "standard-view" and r["status"] == "verified"
        ]
        self.assertEqual(
            {r["details"]["view"] for r in verified_views},
            {
                "GeneralView",
                "InterconnectionView",
                "ActionFlowView",
                "StateTransitionView",
                "SequenceView",
            },
        )
        phase6 = [r for r in self.inventory["requirements"] if r["type"] == "library-representation"]
        self.assertEqual(len(phase6), 94)
        self.assertTrue(all(r["status"] == "partial" for r in phase6))
        self.assertTrue(
            all(
                r["implementation_evidence"][0]["external_blockers"][
                    "base_xmi_artifacts"
                ]
                == 94
                and r["implementation_evidence"][0]["external_blockers"][
                    "implied_xmi_artifacts"
                ]
                == 94
                for r in phase6
            )
        )


if __name__ == "__main__":
    unittest.main()

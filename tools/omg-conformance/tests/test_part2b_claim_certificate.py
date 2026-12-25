import copy
import json
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_part2b_claim_certificate import (  # noqa: E402
    build_blockers,
    build_certificate,
    suite_failures,
)


class Part2bClaimCertificateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.requirements = json.loads(
            (TOOLS_DIR / "part2b_requirements.json").read_text(encoding="utf-8")
        )

    def test_certificate_truthfully_fails_on_normative_and_prerequisite_gaps(self):
        certificate = build_certificate(
            TOOLS_DIR / "part2b_requirements.json",
            None,
            None,
        )
        self.assertEqual(certificate["claim"]["result"], "FAIL")
        self.assertFalse(certificate["claim"]["fully_conformant"])
        self.assertEqual(certificate["aggregate"]["requirements"], 956)
        self.assertEqual(certificate["evidence"]["partial_units"], 897)
        self.assertIn("contract_evaluator", certificate["source_hashes"])
        blocker_ids = {blocker["id"] for blocker in certificate["blockers"]}
        self.assertIn("REQUIREMENT-STATUS", blocker_ids)
        self.assertIn("NORMATIVE-SPECIFICATION", blocker_ids)
        self.assertIn("SYSMLV1-LIBRARY", blocker_ids)
        self.assertIn("MISSING-PART2A-PREREQUISITE", blocker_ids)
        self.assertIn("INDEPENDENT-SUITES", blocker_ids)

    def test_any_nonzero_suite_status_is_blocking(self):
        self.assertEqual(
            suite_failures(
                {
                    "suites": [
                        {"id": "contract", "exit_code": 0},
                        {"id": "runtime", "exit_code": 3},
                    ]
                }
            ),
            [{"id": "runtime", "exit_code": 3}],
        )

    def test_blockers_cannot_be_hidden_by_zero_suite_exits(self):
        requirement_set = copy.deepcopy(self.requirements)
        blockers, evidence = build_blockers(
            requirement_set,
            {"claim": {"fully_conformant": True, "result": "PASS"}},
            {"suites": [{"id": "all", "exit_code": 0}]},
        )
        self.assertFalse(any(item["id"] == "INDEPENDENT-SUITES" for item in blockers))
        self.assertTrue(any(item["id"] == "REQUIREMENT-STATUS" for item in blockers))
        self.assertEqual(evidence["named_units"], 903)
        self.assertEqual(evidence["partial_units"], 897)

    def test_stale_unvalidated_inventory_is_rejected(self):
        stale = copy.deepcopy(self.requirements)
        stale["crosschecks"]["valid"] = False
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "requirements.json"
            path.write_text(json.dumps(stale), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "drift errors"):
                build_certificate(path, None, None)


if __name__ == "__main__":
    unittest.main()

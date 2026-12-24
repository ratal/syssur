import json
import sys
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_graphical_oracles import build_oracles  # noqa: E402


class GraphicalOracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.oracles = build_oracles(REPO_ROOT / "SysML-v2-Release")
        checked = json.loads(
            (TOOLS_DIR / "graphical_oracles.json").read_text(encoding="utf-8")
        )
        cls.checked = checked

    def test_complete_independent_kgbnf_census(self):
        self.assertEqual(self.oracles["production_count"], 525)
        self.assertEqual(self.oracles["alternative_count"], 902)
        self.assertEqual(self.oracles["compartment_count"], 130)
        self.assertEqual(self.oracles["glyph_count"], 272)
        self.assertEqual(self.oracles["missing_glyphs"], [])

    def test_every_reference_glyph_has_structural_oracle(self):
        for name, glyph in self.oracles["glyphs"].items():
            self.assertEqual(glyph["root_tag"], "svg", name)
            self.assertGreater(glyph["element_count"], 1, name)
            self.assertTrue(glyph["structure_sha256"], name)
            self.assertTrue(glyph["sha256"], name)

    def test_checked_oracle_is_drift_free(self):
        self.assertEqual(self.oracles, self.checked)

    def test_five_graphical_standard_views_are_exact(self):
        self.assertEqual(
            [item["name"] for item in self.oracles["standard_views"]],
            [
                "GeneralView",
                "InterconnectionView",
                "ActionFlowView",
                "StateTransitionView",
                "SequenceView",
            ],
        )
        self.assertTrue(all(item["line"] > 0 for item in self.oracles["standard_views"]))


if __name__ == "__main__":
    unittest.main()

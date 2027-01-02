from __future__ import annotations

import sys
import unittest
from pathlib import Path

TOOL_DIR = Path(__file__).resolve().parents[1]
if str(TOOL_DIR) not in sys.path:
    sys.path.insert(0, str(TOOL_DIR))

from plantuml_gallery_html import render_html_gallery, view_kind_group


class PlantumlGalleryHtmlTest(unittest.TestCase):
    def test_view_kind_groups_are_stable(self):
        self.assertEqual(view_kind_group("workspace_actions"), "action")
        self.assertEqual(view_kind_group("state_transition"), "state")
        self.assertEqual(view_kind_group("sequence"), "sequence")
        self.assertEqual(view_kind_group("custom"), "general")

    def test_html_renderer_escapes_model_labels_and_embeds_sources(self):
        entry = {
            "id": '<script>alert("x")</script>',
            "slug": "safe-slug",
            "category": "proof",
            "diff": {
                "status": "match",
                "coverage_pct": 100.0,
                "matched_puml_nodes": 1,
                "puml_node_count": 1,
                "puml_edge_count": 0,
                "puml_edges_by_category": {},
                "syssur_edge_count": 0,
                "syssur_edges_by_kind": {},
                "puml_only_nodes": [],
                "syssur_only_nodes": [],
            },
            "semantic_element_count": 1,
            "catia_captures": [],
            "catia_note": "",
            "parse_errors": [],
            "upstream_parse_errors": [],
            "svg_errors": [],
            "scenes": [],
            "ref_svg_src": "data:image/svg+xml;base64,PHN2Zy8+",
            "sysml_files": ["model.sysml"],
        }
        rendered = render_html_gallery(
            {
                "catia_workspaces": 0,
                "total_workspaces": 1,
                "total_scenes": 0,
                "avg_coverage_pct": 100.0,
                "match_workspaces": 1,
                "delta_workspaces": 0,
                "error_workspaces": 0,
                "state_workspaces": 0,
                "action_workspaces": 0,
                "sequence_workspaces": 0,
                "workspace_views": 1,
            },
            [entry],
            {"safe-slug": {"source": "package Demo;\n"}},
        )

        self.assertIn("&lt;script&gt;", rendered)
        self.assertNotIn("<script>alert", rendered)
        self.assertIn("package Demo;", rendered)
        self.assertIn("Syssur", rendered)


if __name__ == "__main__":
    unittest.main()

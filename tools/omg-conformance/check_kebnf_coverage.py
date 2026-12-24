#!/usr/bin/env python3
"""Summarize checked-out SysML Section 8.2.2 textual BNF and audit diagnostics."""

import argparse
import json
import os
import re
from pathlib import Path

PROD_RE = re.compile(r"^([A-Z][a-zA-Z0-9_]*)\s*(?::\s*([A-Z][a-zA-Z0-9_]*))?\s*=", re.M)


def count_kebnf(path: Path) -> tuple[int, list[str]]:
    if not path.is_file():
        return 0, []
    text = path.read_text(encoding="utf-8", errors="replace")
    prods = sorted({m.group(1) for m in PROD_RE.finditer(text)})
    return len(prods), prods


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", "SysML-v2-Release"),
    )
    parser.add_argument(
        "--report",
        default="target/omg-conformance/report.json",
    )
    parser.add_argument(
        "--output",
        default="target/omg-conformance/kebnf_gaps.md",
    )
    args = parser.parse_args()

    rel = Path(args.release_dir)
    sysml_count, _ = count_kebnf(rel / "bnf" / "SysML-textual-bnf.kebnf")
    kerml_count, _ = count_kebnf(rel / "bnf" / "KerML-textual-bnf.kebnf")

    lines = [
        "# OMG SysML Section 8.2.2 Textual BNF Inventory and Parse Diagnostics",
        "",
        "> Production counts are derived from the checked-out release; this report is not a production-coverage proof.",
        "",
        f"- `SysML-textual-bnf.kebnf` productions: **{sysml_count}**",
        f"- `KerML-textual-bnf.kebnf` productions: **{kerml_count}**",
        "",
    ]

    report_path = Path(args.report)
    if report_path.is_file():
        data = json.loads(report_path.read_text(encoding="utf-8"))
        identity = data.get("identity", {})
        if identity:
            lines.extend(
                [
                    "## Revision Scope",
                    "",
                    f"- Release: `{identity.get('release', {}).get('revision', 'unknown')}`",
                    f"- Toolkit: `{identity.get('toolkit', {}).get('revision', 'unknown')}`",
                    "",
                ]
            )
        lines.append("## Parse Error Summary by Suite")
        lines.append("")
        lines.append("| Suite | Workspaces | Parse Errors (Syssur) | Parse Errors (Upstream) |")
        lines.append("| --- | ---: | ---: | ---: |")
        for suite, s in data.get("suites", {}).items():
            lines.append(
                f"| `{suite}` | {s['workspaces']} | {s['parse_errors']} | {s['upstream_parse_errors']} |"
            )
        lines.append("")

        all_errs = []
        for ws in data.get("workspaces", []):
            for e in ws.get("parse_errors", []):
                all_errs.append((ws["suite"], ws["id"], "syssur", e))
            for e in ws.get("upstream_parse_errors", []):
                all_errs.append((ws["suite"], ws["id"], "upstream", e))

        if all_errs:
            lines.append(f"## Detailed Parse Diagnostics ({len(all_errs)})")
            lines.append("")
            for suite, wid, origin, err in all_errs:
                lines.append(f"- `[{origin}]` `{wid}`: `{err}`")
        else:
            lines.append("## Detailed Parse Diagnostics\n\n0 parse errors across audited workspaces.")
    else:
        lines.append(f"_Report not found at `{report_path}`; run `omg_conformance_audit` first._")

    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Wrote {out_path} (SysML kebnf={sysml_count}, KerML kebnf={kerml_count})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

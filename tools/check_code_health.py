#!/usr/bin/env python3
"""Read-only code health audit for the Syssur Rust workspace.

Reports:
  - Per-crate source file and line counts
  - Non-test, non-preset Rust source files exceeding `--max-file-lines` (default 800)
  - Non-test functions exceeding `--max-fn-lines` (default 200)
  -   Fails with exit code 1 if any `#[allow(clippy::...)]` or `#![allow(clippy::...)]` exists in `crates/`.
  Optionally fails when configured file or function size limits are exceeded.
"""

import argparse
import json
import glob
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"
DEFAULT_BASELINE = Path(__file__).resolve().with_name("code_health_baseline.json")

ALLOW_CLIPPY_RE = re.compile(r"#!?\[allow\(clippy::")
FN_RE = re.compile(
    r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([a-zA-Z0-9_]+)"
)


# Rust tokens whose text may contain braces that do not delimit a block. `'` starts either a
# character literal or a lifetime, so only complete character literals are matched.
NON_CODE_RE = re.compile(
    r"""
      //[^\n]*
    | /\*.*?\*/
    | \bb?r(?P<hashes>\#*)".*?"(?P=hashes)
    | "(?:\\.|[^"\\])*"
    | '(?:\\(?:u\{[^}]*\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'
    """,
    re.DOTALL | re.VERBOSE,
)


def strip_non_code(source: str) -> str:
    """Blanks comments and literals while keeping every line number unchanged."""
    return NON_CODE_RE.sub(lambda m: "\n" * m.group(0).count("\n"), source)


def is_test_or_data_file(rel: str) -> bool:
    parts = rel.split("/")
    if "tests" in parts or rel.endswith("/tests.rs") or rel.endswith("_tests.rs"):
        return True
    if rel.endswith("io/presets.rs") or rel.endswith("i18n/keys.rs"):
        return True
    return False


def scan_functions(source: str) -> list[tuple[int, str, int]]:
    lines = strip_non_code(source).split("\n")
    out: list[tuple[int, str, int]] = []
    i = 0
    while i < len(lines):
        m = FN_RE.match(lines[i])
        if m:
            name = m.group(2)
            start = i
            depth = 0
            opened = False
            j = i
            while j < len(lines):
                line = lines[j]
                if "{" in line:
                    depth += line.count("{")
                    opened = True
                if "}" in line:
                    depth -= line.count("}")
                if opened and depth <= 0:
                    break
                j += 1
            length = j - start + 1
            out.append((length, name, start + 1))
            i = j + 1
        else:
            i += 1
    return out


def load_baseline(path: Path) -> dict[str, dict[str, int]]:
    if not path.exists():
        return {"files": {}, "functions": {}}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"could not read code-health baseline {path}: {error}") from error
    if not isinstance(data, dict):
        raise ValueError(f"code-health baseline {path} must contain a JSON object")
    baseline: dict[str, dict[str, int]] = {}
    for kind in ("files", "functions"):
        values = data.get(kind, {})
        if not isinstance(values, dict) or not all(
            isinstance(key, str) and isinstance(value, int) and value >= 0
            for key, value in values.items()
        ):
            raise ValueError(
                f"code-health baseline {path} field {kind!r} must map paths to non-negative integers"
            )
        baseline[kind] = values
    return baseline


def main() -> int:
    parser = argparse.ArgumentParser(description="Check Syssur workspace code health.")
    parser.add_argument("--max-file-lines", type=int, default=800)
    parser.add_argument("--max-fn-lines", type=int, default=200)
    parser.add_argument(
        "--fail-on-size-regressions",
        action="store_true",
        help=(
            "Fail when any reported file or function exceeds its configured limit, "
            "unless it is within the approved baseline."
        ),
    )
    parser.add_argument(
        "--baseline",
        type=Path,
        default=DEFAULT_BASELINE,
        help="JSON file containing grandfathered maximum file/function sizes.",
    )
    parser.add_argument("--top", type=int, default=20)
    args = parser.parse_args()

    try:
        baseline = load_baseline(args.baseline)
    except ValueError as error:
        parser.error(str(error))

    allow_hits: list[str] = []
    crate_stats: list[tuple[str, int, int]] = []
    large_files: list[tuple[int, str]] = []
    long_fns: list[tuple[int, str, int, str]] = []

    for crate_dir in sorted(p for p in CRATES.iterdir() if p.is_dir()):
        src_dir = crate_dir / "src"
        if not src_dir.is_dir():
            continue
        files = sorted(src_dir.rglob("*.rs"))
        total_lines = 0
        for f in files:
            rel = str(f.relative_to(ROOT))
            txt = f.read_text(encoding="utf-8")
            nlines = txt.count("\n") + (0 if txt.endswith("\n") or not txt else 1)
            total_lines += nlines

            for lineno, line in enumerate(txt.splitlines(), 1):
                if ALLOW_CLIPPY_RE.search(line):
                    allow_hits.append(f"{rel}:{lineno}: {line.strip()}")

            if not is_test_or_data_file(rel):
                if nlines > args.max_file_lines:
                    large_files.append((nlines, rel))
                for flen, fname, fline in scan_functions(txt):
                    if flen > args.max_fn_lines:
                        long_fns.append((flen, rel, fline, fname))

        crate_stats.append((crate_dir.name, len(files), total_lines))

    total_files = sum(c[1] for c in crate_stats)
    total_loc = sum(c[2] for c in crate_stats)

    print("=== CRATE SIZES (src/*.rs) ===")
    for name, nf, nl in sorted(crate_stats, key=lambda x: x[2], reverse=True):
        print(f"  {name:18s} {nf:4d} files  {nl:7d} lines")
    print(f"  {'TOTAL':18s} {total_files:4d} files  {total_loc:7d} lines")

    large_files.sort(reverse=True)
    print(f"\n=== FILES > {args.max_file_lines} LINES (non-test, non-preset): {len(large_files)} ===")
    grandfathered_files: list[tuple[int, str]] = []
    for nl, rel in large_files[: args.top]:
        approved = baseline["files"].get(rel)
        marker = " [grandfathered]" if approved is not None and nl <= approved else ""
        print(f"  {nl:5d}  {rel}{marker}")
        if approved is not None and nl <= approved:
            grandfathered_files.append((nl, rel))

    long_fns.sort(reverse=True)
    print(f"\n=== FUNCTIONS > {args.max_fn_lines} LINES (non-test, non-preset): {len(long_fns)} ===")
    grandfathered_fns: list[tuple[int, str, int, str]] = []
    for flen, rel, fline, fname in long_fns[: args.top]:
        approved = baseline["functions"].get(f"{rel}:{fname}")
        marker = " [grandfathered]" if approved is not None and flen <= approved else ""
        print(f"  {flen:5d}  {rel}:{fline}  {fname}{marker}")
        if approved is not None and flen <= approved:
            grandfathered_fns.append((flen, rel, fline, fname))

    print(f"\n=== #[allow(clippy::...)] IN crates/: {len(allow_hits)} ===")
    for hit in allow_hits:
        print(f"  {hit}")

    failed = False
    if allow_hits:
        print(
            "\nFAIL: forbidden #[allow(clippy::...)] attribute(s) found.",
            file=sys.stderr,
        )
        failed = True
    new_large_files = [
        (line_count, rel)
        for line_count, rel in large_files
        if baseline["files"].get(rel, -1) < line_count
    ]
    new_long_fns = [
        (line_count, rel, line, name)
        for line_count, rel, line, name in long_fns
        if baseline["functions"].get(f"{rel}:{name}", -1) < line_count
    ]
    if args.fail_on_size_regressions and (new_large_files or new_long_fns):
        print(
            "\nFAIL: new or growing code-size limits were exceeded; update the implementation, "
            "not the baseline.",
            file=sys.stderr,
        )
        failed = True
    elif grandfathered_files or grandfathered_fns:
        print(
            f"\nPASS: {len(grandfathered_files)} grandfathered file(s) and "
            f"{len(grandfathered_fns)} grandfathered function(s) did not grow."
        )
    if failed:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

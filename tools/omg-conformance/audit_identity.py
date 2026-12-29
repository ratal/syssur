#!/usr/bin/env python3
"""Derive a revision-scoped inventory for the local OMG corpus audit."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def git(repo: Path, *args: str) -> str | None:
    if not (repo / ".git").exists():
        return None
    result = subprocess.run(
        ["git", "-C", str(repo), *args],
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout.strip() if result.returncode == 0 else None


def production_count(path: Path, graphical: bool) -> int:
    if not path.is_file():
        return 0
    if graphical:
        names = set()
        for raw_line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            match = re.match(
                r"^([a-zA-Z0-9_-]+)\s*=\|?\s*(.*)$", raw_line.strip()
            )
            if match:
                names.add(match.group(1))
        return len(names)
    pattern = r"^([A-Z][a-zA-Z0-9_]*)\s*(?::\s*[A-Z][a-zA-Z0-9_]*)?\s*="
    return len(
        set(
            re.findall(
                pattern,
                path.read_text(encoding="utf-8", errors="replace"),
                re.M,
            )
        )
    )


def count_audit_workspaces(release_dir: Path, suite: str) -> int:
    root = release_dir / "sysml" / "src" / suite
    if not root.is_dir():
        return 0
    by_parent: dict[Path, list[Path]] = {}
    for path in sorted(root.rglob("*.sysml")):
        by_parent.setdefault(path.parent, []).append(path)
    count = 0
    for parent, files in by_parent.items():
        relative = parent.relative_to(root)
        suite_relative = (
            f"{suite}/{relative.as_posix()}" if relative.parts else suite
        )
        split_per_file = suite_relative == "examples/Simple Tests"
        grouped = 0
        for path in files:
            if split_per_file or "SimpleVehicleModel" in path.name:
                count += 1
            else:
                grouped = 1
        count += grouped
    return count


def derive_corpus(release_dir: Path) -> dict:
    suites = {}
    total_files = 0
    total_workspaces = 0
    for suite in ("validation", "training", "examples"):
        files = len(list((release_dir / "sysml" / "src" / suite).rglob("*.sysml")))
        workspaces = count_audit_workspaces(release_dir, suite)
        suites[suite] = {"source_files": files, "audit_workspaces": workspaces}
        total_files += files
        total_workspaces += workspaces

    bnf = release_dir / "bnf"
    return {
        "suites": suites,
        "sysml_source_files": total_files,
        "audit_workspaces": total_workspaces,
        "bnf": {
            "graphical_productions": production_count(
                bnf / "SysML-graphical-bnf.kgbnf", True
            ),
            "sysml_textual_productions": production_count(
                bnf / "SysML-textual-bnf.kebnf", False
            ),
            "kerml_textual_productions": production_count(
                bnf / "KerML-textual-bnf.kebnf", False
            ),
        },
    }


def derive_xmi_inventory(release_dir: Path) -> dict:
    root = release_dir / "sysml.library.xmi.implied"
    files = sorted(
        path
        for path in root.rglob("*")
        if path.is_file() and path.suffix in {".sysmlx", ".kermlx"}
    ) if root.is_dir() else []
    metaclasses: Counter[str] = Counter()
    named_elements = 0
    implied_relationships = 0
    parse_errors: list[str] = []
    for path in files:
        try:
            tree = ET.parse(path)
        except ET.ParseError as exc:
            parse_errors.append(f"{path.relative_to(release_dir).as_posix()}: {exc}")
            continue
        for node in tree.iter():
            if "declaredName" in node.attrib:
                named_elements += 1
            if node.attrib.get("isImplied") == "true":
                implied_relationships += 1
            for name, value in node.attrib.items():
                if name.startswith("{") and name.endswith("}type"):
                    metaclasses[value.rsplit(":", 1)[-1]] += 1
                    break
    return {
        "root": "sysml.library.xmi.implied",
        "files": len(files),
        "named_elements": named_elements,
        "implied_relationships": implied_relationships,
        "metaclass_occurrences": dict(sorted(metaclasses.items())),
        "parse_errors": parse_errors,
        "scope": "official release library inventory, not a differential XMI oracle",
    }


def derive_toolkit() -> dict:
    lock = REPO_ROOT / "Cargo.lock"
    if not lock.is_file():
        return {"repo": "Open-MBEE/sysml-toolkit", "revision": None, "packages": []}
    text = lock.read_text(encoding="utf-8")
    blocks = re.findall(r"\[\[package\]\]\n(.*?)(?=\n\[\[package\]\]|\Z)", text, re.S)
    revision: str | None = None
    packages: list[dict[str, str]] = []
    pattern = re.compile(
        r"source = \"git\+https://github\.com/Open-MBEE/sysml-toolkit\.git(?:\?[^#\"]*)?#([0-9a-f]{40})\""
    )
    for block in blocks:
        if "name = \"sysmlv2-" not in block:
            continue
        source = pattern.search(block)
        name = re.search(r'^name = "([^"]+)"', block, re.M)
        version = re.search(r'^version = "([^"]+)"', block, re.M)
        if not (source and name and version):
            continue
        if revision is None:
            revision = source.group(1)
        elif revision != source.group(1):
            raise ValueError("Cargo.lock contains multiple Open-MBEE toolkit revisions")
        packages.append({"name": name.group(1), "version": version.group(1)})
    return {
        "repo": "https://github.com/Open-MBEE/sysml-toolkit.git",
        "revision": revision,
        "packages": sorted(packages, key=lambda item: item["name"]),
    }


def first_page_text(path: Path) -> str:
    pdftotext = shutil.which("pdftotext")
    if not pdftotext:
        return ""
    result = subprocess.run(
        [pdftotext, "-f", "1", "-l", "1", "-layout", str(path), "-"],
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout if result.returncode == 0 else ""


def derive_pdf(path: Path) -> dict:
    text = first_page_text(path)
    version = re.search(r"Version\s+([^\n]+)", text)
    release = re.search(r"\(Release\s+([^)]+)\)", text)
    date = re.search(r"Date:\s*([^\n]+)", text)
    return {
        "path": path.name,
        "sha256": sha256(path),
        "version": version.group(1).strip() if version else None,
        "release": release.group(1).strip() if release else None,
        "cover_date": date.group(1).strip() if date else None,
    }


def derive_library_metadata(release_dir: Path) -> dict:
    versions: set[str] = set()
    metamodels: set[str] = set()
    for path in (release_dir / "sysml.library").rglob(".project.json"):
        data = json.loads(path.read_text(encoding="utf-8"))
        if data.get("version"):
            versions.add(data["version"])
    for path in (release_dir / "sysml.library").rglob(".meta.json"):
        data = json.loads(path.read_text(encoding="utf-8"))
        if data.get("metamodel"):
            metamodels.add(data["metamodel"])
    return {
        "project_versions": sorted(versions),
        "metamodel_uris": sorted(metamodels),
    }


def derive_identity(release_dir: Path) -> dict:
    release_dir = release_dir.resolve()
    release_revision = git(release_dir, "rev-parse", "HEAD")
    if not release_revision:
        raise ValueError(f"release directory is not a Git checkout: {release_dir}")
    bnf_files = {}
    for name in (
        "SysML-graphical-bnf.kgbnf",
        "SysML-textual-bnf.kebnf",
        "KerML-textual-bnf.kebnf",
    ):
        path = release_dir / "bnf" / name
        if path.is_file():
            bnf_files[name] = {"sha256": sha256(path), "bytes": path.stat().st_size}

    docs = []
    for name in (
        "2a-OMG_Systems_Modeling_Language.pdf",
        "2b-SysML_v1_to_v2_Transformation.pdf",
    ):
        path = release_dir / "doc" / name
        if path.is_file():
            docs.append(derive_pdf(path))

    return {
        "schema_version": 1,
        "audit_label": "language corpus and rendering audit",
        "release": {
            "repo": git(release_dir, "remote", "get-url", "origin"),
            "revision": release_revision,
            "dirty": bool(git(release_dir, "status", "--short")),
            "commit_date": git(release_dir, "show", "-s", "--format=%cI", "HEAD"),
            "docs": docs,
            "bnf_files": bnf_files,
            "library_metadata": derive_library_metadata(release_dir),
        },
        "toolkit": derive_toolkit(),
        "syssur_revision": git(REPO_ROOT, "rev-parse", "HEAD"),
        "syssur_worktree_dirty": bool(git(REPO_ROOT, "status", "--short")),
        "corpus": derive_corpus(release_dir),
        "xmi_inventory": derive_xmi_inventory(release_dir),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", str(DEFAULT_RELEASE_DIR)),
    )
    parser.add_argument(
        "--output", default="target/omg-conformance/audit_identity.json"
    )
    args = parser.parse_args()

    try:
        identity = derive_identity(Path(args.release_dir))
    except (ValueError, OSError, json.JSONDecodeError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(identity, indent=2) + "\n", encoding="utf-8")
    corpus = identity["corpus"]
    print(
        f"Wrote {output}: release={identity['release']['revision']}, "
        f"toolkit={identity['toolkit']['revision']}, "
        f"{corpus['sysml_source_files']} files / "
        f"{corpus['audit_workspaces']} audit workspaces"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

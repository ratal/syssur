#!/usr/bin/env python3
"""
Convert all SysML v2 example files under sysml/src/examples/ into PlantUML (.puml)
and rendered SVG (.svg) diagrams under sysml/src/examples/diagrams/.

Grouping rules:
- Simple Tests/: each .sysml file is an isolated workspace -> Simple Tests/<FileStem>.{puml,svg}
- Every other leaf folder (including leaf folders under v1 Spec Examples/):
  all .sysml files in the folder are loaded into ONE shared workspace so cross-file
  imports, typing, specialization, redefinition, perform/exhibit, flows, messages,
  interfaces, and connections resolve across files.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import urllib.parse
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Set, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_EXAMPLES_ROOT = Path(
    os.environ.get("SYSSUR_OMG_EXAMPLES_DIR", str(REPO_ROOT / "examples" / "omg-sysml-v2-examples"))
)
if (DEFAULT_EXAMPLES_ROOT / "sysml" / "src" / "examples").is_dir():
    DEFAULT_EXAMPLES_ROOT = DEFAULT_EXAMPLES_ROOT / "sysml" / "src" / "examples"
DEFAULT_OUTPUT_ROOT = REPO_ROOT / "target" / "omg-diagram-audit"
DEFAULT_PLANTUML_JAR = Path("/usr/share/plantuml/plantuml.jar")


def classify_edge(arrow: str, label: str) -> str:
    lbl = label.strip().lower()
    if "<<import>>" in lbl:
        return "import"
    if "<<allocate>>" in lbl:
        return "allocation"
    if "<<satisfy>>" in lbl:
        return "satisfy"
    if "<<verify>>" in lbl:
        return "verify"
    if "<<dependency>>" in lbl:
        return "dependency"
    if "<<bind>>" in lbl:
        return "binding"
    if "<<interface>>" in lbl:
        return "interface"
    if "<<connect>>" in lbl or "<<connection>>" in lbl:
        return "connection"
    if "<<flow>>" in lbl:
        return "flow"
    if "<<message>>" in lbl:
        return "message"
    if "<<then>>" in lbl:
        return "succession"
    if "<<perform>>" in lbl:
        return "perform"
    if "<<exhibit>>" in lbl:
        return "exhibit"
    if "<<include>>" in lbl:
        return "include"
    if arrow == "*--":
        return "composition"
    if arrow == "..|>":
        return "typing"
    if arrow == "--|>":
        return "redefinition" if ":>>" in lbl else "specialization"
    if arrow == "-->":
        return "transition"
    if arrow == "..":
        return "annotation"
    if arrow == "--":
        return "connection"
    if arrow == "..>":
        return "reference" if "::>" in lbl else "dependency"
    return "other"


def detect_git_commit(path: Path) -> Optional[str]:
    try:
        proc = subprocess.run(
            ["git", "-C", str(path), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        if proc.returncode == 0:
            sha = proc.stdout.strip()
            return sha or None
    except OSError:
        pass
    return None

# Standard library root namespaces — never create synthetic boxes for these
STDLIB_ROOTS: Set[str] = {
    "ScalarValues", "ScalarFunctions", "ISQ", "ISQSpaceTime", "ISQMechanics",
    "ISQThermodynamics", "ISQElectromagnetism", "ISQLight", "ISQAcoustics",
    "ISQAtomicNuclear", "ISQChemistryMolecular", "ISQCharacteristicNumbers",
    "ISQInformation", "SI", "USCustomaryUnits", "MeasurementReferences",
    "Quantities", "Ranges", "Time", "Collections", "Base", "Objects",
    "Performances", "StatePerformances", "Transfers", "ControlFunctions",
    "NumericalFunctions", "TrigFunctions", "VectorFunctions", "SequenceFunctions",
    "DataFunctions", "SpatialFrames", "ShapeItems", "GeometryItems",
    "SpatialItems", "ModelingMetadata", "TradeStudies", "CauseAndEffect",
    "CausationConnections", "Requirements", "Views", "SysML", "KerML",
    "Metaobjects", "Links", "Occurrences", "Triggers", "Actions", "States",
    "Parts", "Ports", "Items", "Connections", "Interfaces", "Allocations",
    "Attributes", "Calculations", "Constraints", "Cases", "AnalysisCases",
    "VerificationCases", "UseCases", "Metadata", "RiskMetadata",
    "ParametersOfInterestMetadata", "AnalysisTooling", "SampledFunctions",
    "StateSpaceRepresentation", "VectorValues", "RealFunctions",
    "IntegerFunctions", "BooleanFunctions", "StringFunctions",
    "FeatureReferencingPerformances", "Clocks", "Observation", "Flows",
    "RequirementDerivation", "RiskLevelEnum", "VerificationMethodKind",
    "BaseFunctions", "DataFunctions", "OccurrenceFunctions",
    "TensorFunctions", "MatrixFunctions", "ComplexFunctions",
    "RationalFunctions", "NaturalFunctions", "ControlPerformances",
    "TransitionPerformances", "FeatureReferencingPerformances",
    "BasicMeasurements", "SIPrefixes", "MeasurementRefCalculations",
    "QuantityCalculations", "VectorCalculations", "TensorCalculations",
    "SysML::Systems", "KerML::Kernel", "StandardViewDefinitions",
    "GenericViewDefinitions", "Viewpoints", "DerivationConnections",
    "ActionDefinitions", "AllocationDefinitions",
}

MULTI_CHAR_OPS = [
    "::>", ":>>", "===", "!==",
    "::", ":>", ":=", "..", "->", "**", "==", "!=", "<=", ">=", "??", "&&", "||",
]

PREFIX_MODIFIERS = {
    "public", "private", "protected", "abstract", "variation", "variant",
    "individual", "ref", "in", "out", "inout", "return", "end", "derived",
    "constant", "readonly", "ordered", "nonunique", "composite", "portion",
    "parallel", "not", "all", "standard", "library", "default", "var",
    "crosses", "chains", "unions", "intersects", "differences",
}

# Built-in definition/usage keywords (single word)
KIND_KEYWORDS = {
    "package", "part", "port", "item", "attribute", "action", "state",
    "requirement", "constraint", "calc", "analysis", "verification",
    "case", "concern", "connection", "interface", "allocation", "flow",
    "enum", "occurrence", "metadata", "view", "viewpoint", "rendering",
    "snapshot", "timeslice", "subject", "actor", "stakeholder", "objective",
    "event", "individual", "feature", "type", "class", "struct", "datatype",
    "assoc", "behavior", "function", "predicate", "interaction", "metaclass",
    "frame", "message", "succession", "transition", "filter", "expose",
    "render", "fork", "join", "merge", "decide", "start", "done", "send",
    "assign", "terminate", "accept", "if", "while", "for", "loop", "else",
    "dependency", "bind", "allocate", "connect", "satisfy", "verify",
    "perform", "exhibit", "include", "assert", "assume", "require",
    "alias", "import", "doc", "comment", "rep", "language", "entry", "do", "exit",
    "then", "first", "until", "via", "to", "from", "by", "of", "about",
    "locale", "def", "enum", "connector", "binding", "conjugation",
    "specialization", "subsetting", "redefinition", "typing", "inverse",
}

DEF_USABLE_KEYWORDS = {
    "part", "port", "item", "attribute", "action", "state", "requirement",
    "constraint", "calc", "analysis", "verification", "case", "concern",
    "connection", "interface", "allocation", "flow", "enum", "occurrence",
    "metadata", "view", "viewpoint", "rendering", "individual", "use case",
    "ref", "snapshot", "timeslice", "event", "subject", "actor", "stakeholder",
    "objective", "message", "succession", "transition", "feature", "filter",
    "connector", "binding",
}

PROMOTABLE_USAGE_KINDS = {
    "part", "action", "state", "requirement", "use case", "case", "concern",
    "analysis", "verification", "occurrence", "individual", "snapshot",
    "timeslice", "fork", "join", "merge", "decide", "connection", "interface",
    "allocation", "view", "viewpoint", "rendering", "metadata", "enum",
    "constraint", "calc", "item", "port",
}


# ---------------------------------------------------------------------------
# Lexer
# ---------------------------------------------------------------------------

@dataclass
class Token:
    kind: str  # ID, QNAME, STR, NUM, COMMENT, OP, EOF
    val: str
    line: int


def tokenize(text: str) -> List[Token]:
    tokens: List[Token] = []
    n = len(text)
    i = 0
    line = 1
    while i < n:
        ch = text[i]
        if ch in " \t\r\f\v":
            i += 1
            continue
        if ch == "\n":
            line += 1
            i += 1
            continue
        # Line comment
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        # Block comment — preserved as COMMENT token
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            start_line = line
            i += 2
            start = i
            while i + 1 < n and not (text[i] == "*" and text[i + 1] == "/"):
                if text[i] == "\n":
                    line += 1
                i += 1
            body = text[start:i]
            i = min(n, i + 2)
            tokens.append(Token("COMMENT", body, start_line))
            continue
        # String literal "..."
        if ch == '"':
            start_line = line
            i += 1
            buf = []
            while i < n and text[i] != '"':
                if text[i] == "\\" and i + 1 < n:
                    nxt = text[i + 1]
                    if nxt == "\n":
                        line += 1
                    buf.append(nxt)
                    i += 2
                else:
                    if text[i] == "\n":
                        line += 1
                    buf.append(text[i])
                    i += 1
            if i < n:
                i += 1
            tokens.append(Token("STR", "".join(buf), start_line))
            continue
        # Unrestricted quoted name '...'
        if ch == "'":
            start_line = line
            i += 1
            buf = []
            while i < n and text[i] != "'":
                if text[i] == "\\" and i + 1 < n:
                    nxt = text[i + 1]
                    if nxt == "\n":
                        line += 1
                    buf.append(nxt)
                    i += 2
                else:
                    if text[i] == "\n":
                        line += 1
                    buf.append(text[i])
                    i += 1
            if i < n:
                i += 1
            tokens.append(Token("QNAME", "".join(buf), start_line))
            continue
        # Number
        if ch.isdigit():
            start_line = line
            start = i
            while i < n and (text[i].isdigit() or text[i] == "_"):
                i += 1
            if i + 1 < n and text[i] == "." and text[i + 1].isdigit():
                i += 1
                while i < n and (text[i].isdigit() or text[i] == "_"):
                    i += 1
            if i < n and text[i] in "eE":
                j = i + 1
                if j < n and text[j] in "+-":
                    j += 1
                if j < n and text[j].isdigit():
                    i = j
                    while i < n and text[i].isdigit():
                        i += 1
            tokens.append(Token("NUM", text[start:i], start_line))
            continue
        # Identifier
        if ch.isalpha() or ch == "_":
            start_line = line
            start = i
            while i < n and (text[i].isalnum() or text[i] == "_"):
                i += 1
            tokens.append(Token("ID", text[start:i], start_line))
            continue
        # Multi-character operators (longest first)
        matched = None
        for op in MULTI_CHAR_OPS:
            if text.startswith(op, i):
                matched = op
                break
        if matched:
            tokens.append(Token("OP", matched, line))
            i += len(matched)
            continue
        # Single-char operator/punctuation
        tokens.append(Token("OP", ch, line))
        i += 1
    tokens.append(Token("EOF", "", line))
    return tokens


# ---------------------------------------------------------------------------
# AST Node
# ---------------------------------------------------------------------------

@dataclass
class Node:
    kind: str  # e.g., "package", "part def", "part", "import", "transition", ...
    name: str = ""
    short_name: str = ""
    modifiers: List[str] = field(default_factory=list)
    user_metadata: List[str] = field(default_factory=list)
    multiplicity: str = ""
    types: List[Tuple[str, str]] = field(default_factory=list)  # list of (rel_op, target)
    value_expr: str = ""
    rel_sources: List[str] = field(default_factory=list)
    rel_targets: List[str] = field(default_factory=list)
    rel_label: str = ""
    rel_item: str = ""
    text: str = ""
    visibility: str = ""
    children: List["Node"] = field(default_factory=list)
    source_file: str = ""
    qname: str = ""
    parent: Optional["Node"] = field(default=None, repr=False)
    is_def: bool = False
    is_file_root: bool = False
    line: int = 0
    # Behavioral metadata
    is_perform: bool = False
    is_exhibit: bool = False
    is_include: bool = False
    is_assert: bool = False
    is_assume: bool = False
    is_require: bool = False
    is_satisfy: bool = False
    is_verify: bool = False
    is_entry: bool = False
    is_do: bool = False
    is_exit: bool = False
    is_event: bool = False
    is_ref: bool = False
    is_parallel: bool = False
    is_abstract: bool = False
    is_variation: bool = False
    is_variant: bool = False
    is_individual: bool = False
    is_alias_for: str = ""
    is_import_all: bool = False
    guard: str = ""
    trigger: str = ""
    effect: str = ""
    via: str = ""
    doc_lines: List[str] = field(default_factory=list)
    reps: List[str] = field(default_factory=list)


# ---------------------------------------------------------------------------
# Parser
# ---------------------------------------------------------------------------

class Parser:
    def __init__(self, tokens: List[Token], source_file: str):
        self.tokens = tokens
        self.pos = 0
        self.source_file = source_file
        self.warnings: List[str] = []

    def peek(self, offset: int = 0) -> Token:
        idx = self.pos + offset
        if idx >= len(self.tokens):
            return self.tokens[-1]
        return self.tokens[idx]

    def at(self, *vals: str) -> bool:
        t = self.peek()
        return t.kind != "EOF" and t.val in vals

    def advance(self) -> Token:
        t = self.peek()
        if t.kind != "EOF":
            self.pos += 1
        return t

    def skip_comments(self) -> None:
        while self.peek().kind == "COMMENT":
            self.pos += 1

    def eat_if(self, val: str, kind: Optional[str] = None) -> Optional[Token]:
        t = self.peek()
        if t.kind == "EOF":
            return None
        if kind is not None and t.kind != kind:
            return None
        if t.val == val:
            return self.advance()
        return None

    def is_name_token(self, t: Token) -> bool:
        return t.kind in ("ID", "QNAME")

    def parse_name(self) -> str:
        t = self.peek()
        if self.is_name_token(t):
            self.advance()
            return t.val
        return ""

    def parse_qualified_name(self, allow_tilde: bool = False, allow_wildcard: bool = False) -> str:
        parts: List[str] = []
        prefix = ""
        if allow_tilde and self.peek().kind == "OP" and self.peek().val == "~":
            prefix = "~"
            self.advance()
        if self.peek().val == "$":
            self.advance()
            if self.peek().val == "::":
                self.advance()
                parts.append("$")
        if self.is_name_token(self.peek()) or (allow_wildcard and self.peek().val in ("*", "**")):
            t = self.advance()
            parts.append(t.val)
        else:
            return prefix
        while True:
            if self.peek().kind == "OP" and self.peek().val in ("::", "."):
                sep = self.advance().val
                nxt = self.peek()
                if self.is_name_token(nxt) or (allow_wildcard and nxt.val in ("*", "**")):
                    parts.append(sep + self.advance().val)
                else:
                    # trailing separator? put back
                    self.pos -= 1
                    break
            else:
                break
        return prefix + "".join(parts)

    def parse_bracketed(self, open_ch: str, close_ch: str) -> str:
        if not (self.peek().kind == "OP" and self.peek().val == open_ch):
            return ""
        self.advance()
        depth = 1
        parts: List[str] = []
        while self.peek().kind != "EOF" and depth > 0:
            t = self.advance()
            if t.kind == "COMMENT":
                continue
            if t.kind == "OP" and t.val == open_ch:
                depth += 1
                parts.append(t.val)
            elif t.kind == "OP" and t.val == close_ch:
                depth -= 1
                if depth > 0:
                    parts.append(t.val)
            elif t.kind == "QNAME":
                parts.append(f"'{t.val}'")
            elif t.kind == "STR":
                parts.append(f'"{t.val}"')
            else:
                parts.append(t.val)
        return self._format_expr(parts)

    def _format_expr(self, parts: List[str]) -> str:
        if not parts:
            return ""
        out = []
        no_space_before = {".", "::", ",", ";", ")", "]", "}", ":", "?"}
        no_space_after = {".", "::", "(", "[", "{", "~", "@", "#"}
        for idx, p in enumerate(parts):
            if idx > 0 and p not in no_space_before and parts[idx - 1] not in no_space_after:
                out.append(" ")
            out.append(p)
        return "".join(out).strip()

    def read_expr_until(self, stop_vals: Set[str], stop_keywords: Set[str] = frozenset()) -> str:
        parts: List[str] = []
        paren = bracket = brace = 0
        op_stops = {s for s in stop_vals if not s.isidentifier()}
        kw_stops = set(stop_keywords) | {s for s in stop_vals if s.isidentifier()}
        while self.peek().kind != "EOF":
            t = self.peek()
            if t.kind == "COMMENT":
                break
            if paren == 0 and bracket == 0 and brace == 0:
                if t.kind == "OP" and t.val in op_stops:
                    break
                if t.kind == "ID" and t.val in kw_stops:
                    break
            t = self.advance()
            if t.kind == "OP":
                if t.val == "(":
                    paren += 1
                elif t.val == ")":
                    paren = max(0, paren - 1)
                elif t.val == "[":
                    bracket += 1
                elif t.val == "]":
                    bracket = max(0, bracket - 1)
                elif t.val == "{":
                    brace += 1
                elif t.val == "}":
                    brace = max(0, brace - 1)
            if t.kind == "QNAME":
                parts.append(f"'{t.val}'")
            elif t.kind == "STR":
                parts.append(f'"{t.val}"')
            else:
                parts.append(t.val)
        return self._format_expr(parts)

    def skip_to_sync(self) -> None:
        depth = 0
        while self.peek().kind != "EOF":
            t = self.peek()
            if t.kind == "OP" and t.val == "{":
                depth += 1
                self.advance()
            elif t.kind == "OP" and t.val == "}":
                if depth == 0:
                    return
                depth -= 1
                self.advance()
                if depth == 0:
                    return
            elif t.kind == "OP" and t.val == ";" and depth == 0:
                self.advance()
                return
            else:
                self.advance()

    def parse_body(self, owner: Node) -> None:
        if not (self.peek().kind == "OP" and self.peek().val == "{"):
            return
        self.advance()
        prev_behavior: Optional[Node] = None
        while self.peek().kind != "EOF":
            self.skip_comments()
            if self.peek().kind == "OP" and self.peek().val == "}":
                self.advance()
                return
            if self.peek().kind == "OP" and self.peek().val == ";":
                self.advance()
                continue
            nodes, new_prev, is_target_only_then = self.parse_statement(owner, prev_behavior)
            for nd in nodes:
                nd.parent = owner
                owner.children.append(nd)
            if is_target_only_then:
                # For `join J; then fork F { ... } then B1; then B2;` keep prev_behavior = F
                pass
            elif new_prev is not None:
                prev_behavior = new_prev

    def parse_file(self) -> Node:
        root = Node(kind="file", name=Path(self.source_file).stem, source_file=self.source_file, is_file_root=True)
        prev_behavior: Optional[Node] = None
        while self.peek().kind != "EOF":
            self.skip_comments()
            if self.peek().kind == "EOF":
                break
            if self.peek().kind == "OP" and self.peek().val == ";":
                self.advance()
                continue
            if self.peek().kind == "OP" and self.peek().val == "}":
                self.warnings.append(f"{self.source_file}:{self.peek().line}: unexpected '}}'")
                self.advance()
                continue
            nodes, new_prev, is_target_only_then = self.parse_statement(root, prev_behavior)
            for nd in nodes:
                nd.parent = root
                root.children.append(nd)
            if not is_target_only_then and new_prev is not None:
                prev_behavior = new_prev
        return root

    def _collect_prefixes(self) -> Tuple[List[str], List[str], str, Dict[str, bool]]:
        modifiers: List[str] = []
        user_meta: List[str] = []
        visibility = ""
        flags: Dict[str, bool] = {}
        while self.peek().kind != "EOF":
            self.skip_comments()
            t = self.peek()
            # #metadata prefix
            if t.kind == "OP" and t.val == "#":
                self.advance()
                mname = self.parse_qualified_name()
                if mname:
                    user_meta.append(mname)
                continue
            if t.kind == "ID":
                v = t.val
                if v in ("public", "private", "protected"):
                    # Keep visibility, unless followed by ':' or ';' or '='
                    if self.peek(1).val in (":", ";", "=", ":>", ":>>", "{"):
                        break
                    visibility = v
                    modifiers.append(v)
                    self.advance()
                    continue
                if v in PREFIX_MODIFIERS:
                    # Don't consume `individual` when followed by `def` (individual def X)
                    if v == "individual" and self.peek(1).val == "def":
                        break
                    # Don't consume `default` if it's part of a feature name
                    if v in ("ref", "individual", "portion", "derived", "constant",
                             "readonly", "ordered", "nonunique", "composite",
                             "variation", "variant", "abstract", "in", "out",
                             "inout", "return", "end", "all", "standard", "library",
                             "default", "var"):
                        # Avoid consuming modifier if followed directly by punctuation like `;`, `=`, `:`, `{`
                        nxt = self.peek(1)
                        if nxt.kind == "OP" and nxt.val in (";", "=", ":=", ":", ":>", ":>>", "::>", "{", ")", ","):
                            break
                        if v == "ref" and nxt.kind in ("ID", "QNAME") and nxt.val not in (
                            "part", "port", "item", "attribute", "action", "state",
                            "requirement", "constraint", "calc", "occurrence", "individual",
                            "connection", "interface", "allocation", "flow", "view",
                            "viewpoint", "rendering", "case", "use", "concern", "analysis",
                            "verification", "metadata", "redefines", "subsets", "references",
                        ):
                            # e.g., `ref publication;` or `ref part subscriber;`
                            break
                        if v == "individual" and nxt.kind in ("ID", "QNAME") and nxt.val not in (
                            "part", "item", "occurrence", "def", "attribute", "action",
                            "state", "port", "connection", "interface", "allocation",
                            "snapshot", "timeslice",
                        ):
                            break
                        if v in ("in", "out", "inout", "return", "end") and nxt.kind in ("ID", "QNAME") and nxt.val not in (
                            "part", "port", "item", "attribute", "action", "state",
                            "ref", "event", "occurrence", "individual", "requirement",
                            "constraint", "calc", "metadata", "flow", "connection",
                            "interface", "allocation", "def", "redefines", "subsets",
                        ):
                            # e.g. `out onOffCmd : OnOffCmd;` or `in a;`
                            break
                    modifiers.append(v)
                    if v == "abstract":
                        flags["is_abstract"] = True
                    elif v == "variation":
                        flags["is_variation"] = True
                    elif v == "variant":
                        flags["is_variant"] = True
                    elif v == "individual":
                        flags["is_individual"] = True
                    elif v == "ref":
                        flags["is_ref"] = True
                    self.advance()
                    continue
            break
        return modifiers, user_meta, visibility, flags

    def _is_behavior_node(self, node: Node) -> bool:
        return node.kind in (
            "action", "action def", "state", "state def", "fork", "join",
            "merge", "decide", "start", "done", "send", "assign", "terminate",
            "event", "event occurrence", "occurrence", "accept", "if", "while",
            "for", "loop", "perform", "exhibit", "entry", "exit", "do", "calc",
            "analysis", "verification", "use case",
        )

    def _parse_header_relations(self, node: Node, stop_at_keywords: Set[str] = frozenset()) -> None:
        """Parse optional multiplicity, :, :>, :>>, ::>, subsets, redefines, references, =, :=, default."""
        while self.peek().kind != "EOF":
            t = self.peek()
            if t.kind == "COMMENT":
                break
            if t.kind == "OP" and t.val in (";", "{", "}"):
                break
            if t.kind == "ID" and t.val in stop_at_keywords:
                break
            if t.kind == "OP" and t.val == "[":
                m = self.parse_bracketed("[", "]")
                if not node.multiplicity:
                    node.multiplicity = m
                continue
            if t.kind == "OP" and t.val == ":":
                self.advance()
                target = self.parse_qualified_name(allow_tilde=True)
                if target:
                    node.types.append((":", target))
                while self.eat_if(","):
                    t2 = self.parse_qualified_name(allow_tilde=True)
                    if t2:
                        node.types.append((":", t2))
                continue
            if t.kind == "ID" and t.val == "defined" and self.peek(1).val == "by":
                self.advance()
                self.advance()
                target = self.parse_qualified_name(allow_tilde=True)
                if target:
                    node.types.append((":", target))
                continue
            if t.kind == "OP" and t.val in (":>", ":>>", "::>"):
                op = self.advance().val
                target = self.parse_qualified_name(allow_tilde=True)
                if target:
                    node.types.append((op, target))
                while self.eat_if(","):
                    t2 = self.parse_qualified_name(allow_tilde=True)
                    if t2:
                        node.types.append((op, t2))
                continue
            if t.kind == "ID" and t.val in ("subsets", "specializes", "redefines", "references", "chains"):
                kw = self.advance().val
                op = ":>>" if kw == "redefines" else ("::>" if kw == "references" else ":>")
                target = self.parse_qualified_name(allow_tilde=True)
                if target:
                    node.types.append((op, target))
                while self.eat_if(","):
                    t2 = self.parse_qualified_name(allow_tilde=True)
                    if t2:
                        node.types.append((op, t2))
                continue
            if t.kind == "ID" and t.val == "parallel":
                self.advance()
                node.is_parallel = True
                continue
            if t.kind == "ID" and t.val == "nonunique":
                self.advance()
                node.modifiers.append("nonunique")
                continue
            if t.kind == "ID" and t.val == "ordered":
                self.advance()
                node.modifiers.append("ordered")
                continue
            if t.kind == "ID" and t.val == "default":
                self.advance()
                if self.peek().val in ("=", ":="):
                    self.advance()
                node.value_expr = self.read_expr_until({";", "{"}, stop_keywords=stop_at_keywords)
                break
            if t.kind == "OP" and t.val in ("=", ":="):
                self.advance()
                node.value_expr = self.read_expr_until({";", "{"}, stop_keywords=stop_at_keywords)
                break
            # Stop on connect/allocate/from/to/then/accept/if/do/via/by for specialized statements
            if t.kind == "ID" and t.val in ("connect", "allocate", "from", "to", "then", "accept", "do", "via", "by", "if"):
                break
            # Unknown trailing header token — advance safely
            break

    def _parse_connect_clause(self, node: Node) -> None:
        """Parse `connect a to b` or `connect (e1 ::> p1, e2 ::> p2, ...)`."""
        if self.peek().kind == "OP" and self.peek().val == "(":
            self.advance()
            parts: List[str] = []
            while self.peek().kind != "EOF" and not (self.peek().kind == "OP" and self.peek().val == ")"):
                if self.peek().kind == "COMMENT":
                    self.advance()
                    continue
                elem_parts: List[str] = []
                depth = 0
                while self.peek().kind != "EOF":
                    t = self.peek()
                    if t.kind == "COMMENT":
                        self.advance()
                        continue
                    if t.kind == "OP" and t.val == "," and depth == 0:
                        self.advance()
                        break
                    if t.kind == "OP" and t.val == ")" and depth == 0:
                        break
                    t = self.advance()
                    if t.kind == "OP" and t.val in ("(", "["):
                        depth += 1
                    elif t.kind == "OP" and t.val in (")", "]"):
                        depth = max(0, depth - 1)
                    elem_parts.append(f"'{t.val}'" if t.kind == "QNAME" else t.val)
                if elem_parts:
                    ep = self._format_expr(elem_parts)
                    parts.append(ep)
                    # Try extracting target after ::>, :>, :>>, :, =
                    m = re.search(r"(?:::>|:>>|:>|:|=)\s*(.+)$", ep)
                    if m:
                        node.rel_targets.append(m.group(1).strip())
                    else:
                        node.rel_targets.append(ep)
            self.eat_if(")")
            node.rel_label = ", ".join(parts)
            return
        # Binary or n-ary `a to b [to c]`
        src = self.read_expr_until({"to", ";", "{", ","})
        if src:
            node.rel_sources.append(src)
        while self.eat_if("to", "ID"):
            dst = self.read_expr_until({"to", ";", "{", ","})
            if dst:
                node.rel_targets.append(dst)

    def _finish_stmt(self, node: Node) -> None:
        if self.peek().kind == "OP" and self.peek().val == "{":
            self.parse_body(node)
        elif self.peek().kind == "OP" and self.peek().val == ";":
            self.advance()
        # Handle optional trailing `accept ... then ...` or `;`

    def _apply_flags(self, node: Node, modifiers: List[str], user_meta: List[str],
                     visibility: str, flags: Dict[str, bool]) -> None:
        node.modifiers.extend(modifiers)
        node.user_metadata.extend(user_meta)
        if visibility and not node.visibility:
            node.visibility = visibility
        for k, v in flags.items():
            setattr(node, k, v)

    def parse_statement(
        self, owner: Node, prev_behavior: Optional[Node]
    ) -> Tuple[List[Node], Optional[Node], bool]:
        self.skip_comments()
        start_line = self.peek().line

        # Handle `@Metadata ...`
        if self.peek().kind == "OP" and self.peek().val == "@":
            self.advance()
            mname = self.parse_qualified_name()
            nd = Node(kind="metadata_usage", name=mname, source_file=self.source_file, line=start_line)
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        modifiers, user_meta, visibility, flags = self._collect_prefixes()
        self.skip_comments()
        t = self.peek()
        if t.kind == "EOF" or (t.kind == "OP" and t.val in (";", "}")):
            if t.kind == "OP" and t.val == ";":
                self.advance()
            return [], prev_behavior, False

        # Handle `then ...` succession/transition shorthand!
        if t.kind == "ID" and t.val == "then":
            return self._parse_then_statement(owner, prev_behavior, modifiers, user_meta, visibility, flags)

        # Handle `entry; then S1;` or `entry action ...;` or `exit ...;` or `do ...;`
        if t.kind == "ID" and t.val in ("entry", "exit", "do"):
            return self._parse_state_action(owner, prev_behavior, modifiers, user_meta, visibility, flags)

        # Handle `accept ... [do ...] then <dst>;`
        if t.kind == "ID" and t.val == "accept":
            return self._parse_accept_transition(owner, prev_behavior, modifiers, user_meta, visibility, flags)

        # Handle `doc [name] [locale "..."] /* ... */`
        if t.kind == "ID" and t.val == "doc":
            return self._parse_doc_or_comment("doc", start_line), prev_behavior, False

        # Handle `comment [name] [about ...] [locale "..."] /* ... */`
        if t.kind == "ID" and t.val == "comment":
            return self._parse_doc_or_comment("comment", start_line), prev_behavior, False

        # Handle standalone `locale "..." /* ... */` comment shorthand (e.g. CommentTest.sysml)
        if t.kind == "ID" and t.val == "locale" and self.peek(1).kind == "STR":
            self.advance()
            self.advance()
            nd = Node(kind="comment", source_file=self.source_file, line=start_line)
            if self.peek().kind == "COMMENT":
                nd.text = self.advance().val
            self.eat_if(";")
            return [nd], prev_behavior, False

        # Handle `rep <name> language "..." /* ... */` or `language "..." /* ... */`
        if t.kind == "ID" and t.val in ("rep", "language"):
            return self._parse_rep(start_line), prev_behavior, False

        # Handle `import [all] <path>;`
        if t.kind == "ID" and t.val == "import":
            self.advance()
            is_all = bool(self.eat_if("all", "ID"))
            path = self.parse_qualified_name(allow_wildcard=True)
            nd = Node(
                kind="import", name=path, source_file=self.source_file,
                line=start_line, is_import_all=is_all,
            )
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `alias [<short>] <name> for <target>;`
        if t.kind == "ID" and t.val == "alias":
            self.advance()
            nd = Node(kind="alias", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            if self.peek().val != "for":
                nd.name = self.parse_name()
            if self.eat_if("for", "ID"):
                nd.is_alias_for = self.parse_qualified_name(allow_tilde=True)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `package <name> { ... }`
        if t.kind == "ID" and t.val == "package":
            self.advance()
            nd = Node(kind="package", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            nd.name = self.parse_name()
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `dependency [name] [from] <srcs> to <dsts>;`
        if t.kind == "ID" and t.val == "dependency":
            self.advance()
            nd = Node(kind="dependency", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            if self.peek().val != "from" and self.is_name_token(self.peek()) and self.peek(1).val in ("from", "to", ":"):
                nd.name = self.parse_name()
            if self.eat_if("from", "ID"):
                srcs = self.read_expr_until({"to", ";", "{"})
                nd.rel_sources = [s.strip() for s in srcs.split(",") if s.strip()]
            elif self.peek().val != "to":
                srcs = self.read_expr_until({"to", ";", "{"})
                nd.rel_sources = [s.strip() for s in srcs.split(",") if s.strip()]
            if self.eat_if("to", "ID"):
                dsts = self.read_expr_until({";", "{"})
                nd.rel_targets = [d.strip() for d in dsts.split(",") if d.strip()]
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `bind <lhs> = <rhs>;` or `binding [name] bind <lhs> = <rhs>;`
        if t.kind == "ID" and t.val in ("bind", "binding"):
            kw = self.advance().val
            nd = Node(kind="bind", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if kw == "binding" and self.peek().val != "bind" and self.peek().val != "of":
                if self.peek().kind == "OP" and self.peek().val == "<":
                    nd.short_name = self.parse_bracketed("<", ">")
                if self.peek().val not in (":", ":>", ":>>", ";", "{", "of", "bind"):
                    nd.name = self.parse_name()
                self._parse_header_relations(nd, {"bind", "of"})
            if kw == "binding":
                self.eat_if("of", "ID")
                self.eat_if("bind", "ID")
            lhs = self.read_expr_until({"=", ";", "{"})
            if lhs:
                nd.rel_sources.append(lhs)
            if self.eat_if("="):
                rhs = self.read_expr_until({";", "{"})
                if rhs:
                    nd.rel_targets.append(rhs)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `allocate <src> to <dst>;`
        if t.kind == "ID" and t.val == "allocate":
            self.advance()
            nd = Node(kind="allocation", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            src = self.read_expr_until({"to", ";", "{"})
            if src:
                nd.rel_sources.append(src)
            if self.eat_if("to", "ID"):
                dst = self.read_expr_until({";", "{"})
                if dst:
                    nd.rel_targets.append(dst)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `connect <a to b | (...)>;`
        if t.kind == "ID" and t.val == "connect":
            self.advance()
            nd = Node(kind="connection", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            self._parse_connect_clause(nd)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `satisfy` / `verify`
        if t.kind == "ID" and t.val in ("satisfy", "verify"):
            return self._parse_satisfy_verify(owner, start_line, modifiers, user_meta, visibility, flags), prev_behavior, False

        # Handle `perform` / `exhibit` / `include`
        if t.kind == "ID" and t.val in ("perform", "exhibit", "include"):
            return self._parse_ref_behavior(owner, prev_behavior, start_line, modifiers, user_meta, visibility, flags)

        # Handle `assert` / `assume` / `require`
        if t.kind == "ID" and t.val in ("assert", "assume", "require"):
            kw = self.advance().val
            flags[f"is_{kw}"] = True
            self.skip_comments()
            # Optional `not`
            is_not = bool(self.eat_if("not", "ID"))
            if is_not:
                modifiers.append("not")
            # Could be `assert constraint ...` or `assert req;` or `assume constraint { ... }`
            if self.peek().val in ("constraint", "requirement"):
                return self._parse_decl(owner, prev_behavior, start_line, modifiers, user_meta, visibility, flags)
            nd = Node(kind=kw, source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            if self.peek().kind not in ("OP", "EOF") and self.peek().val != "{" and self.peek().val != ";":
                # Could be an expression or name
                expr = self.read_expr_until({";", "{", ":", ":>", ":>>", "="})
                nd.name = expr
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `transition ...`
        if t.kind == "ID" and t.val == "transition":
            return self._parse_transition(owner, prev_behavior, start_line, modifiers, user_meta, visibility, flags)

        # Handle `succession [flow] ...` or `first <src> then <dst>`
        if t.kind == "ID" and t.val == "succession":
            self.advance()
            if self.peek().val == "flow":
                return self._parse_flow_or_message(owner, start_line, modifiers, user_meta, visibility, flags, is_succession=True), prev_behavior, False
            if self.peek().val == "first":
                return self._parse_first_then(owner, start_line, modifiers, user_meta, visibility, flags)
            # `succession [name] first <src> then <dst>`
            nd = Node(kind="succession", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().val != "first" and self.is_name_token(self.peek()) and self.peek(1).val in ("first", ":", ":>", ";", "{"):
                nd.name = self.parse_name()
            if self.eat_if("first", "ID"):
                src = self.read_expr_until({"then", ";", "{"})
                if src:
                    nd.rel_sources.append(src)
            if self.eat_if("then", "ID"):
                dst = self.read_expr_until({";", "{"})
                if dst:
                    nd.rel_targets.append(dst)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        if t.kind == "ID" and t.val == "first":
            return self._parse_first_then(owner, start_line, modifiers, user_meta, visibility, flags)

        # Handle `flow` / `message`
        if t.kind == "ID" and t.val in ("flow", "message"):
            return self._parse_flow_or_message(owner, start_line, modifiers, user_meta, visibility, flags, is_succession=False), prev_behavior, False

        # Handle control nodes: fork, join, merge, decide
        if t.kind == "ID" and t.val in ("fork", "join", "merge", "decide"):
            kw = self.advance().val
            nd = Node(kind=kw, source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.is_name_token(self.peek()):
                nd.name = self.parse_name()
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            return [nd], nd, False

        # Handle `send`, `assign`, `terminate`, `if`, `while`, `for`, `loop`
        if t.kind == "ID" and t.val in ("send", "assign", "terminate", "if", "while", "for", "loop"):
            kw = self.advance().val
            nd = Node(kind=kw, source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if kw == "send":
                expr = self.read_expr_until({"to", "via", ";", "{"})
                nd.value_expr = expr
                if self.eat_if("via", "ID"):
                    nd.via = self.read_expr_until({"to", ";", "{"})
                if self.eat_if("to", "ID"):
                    dst = self.read_expr_until({";", "{"})
                    if dst:
                        nd.rel_targets.append(dst)
                nd.name = f"send {expr}" if expr else "send"
            elif kw == "assign":
                lhs = self.read_expr_until({":=", "=", ";", "{"})
                if self.peek().val in (":=", "="):
                    self.advance()
                    rhs = self.read_expr_until({";", "{"})
                    nd.name = f"{lhs} := {rhs}" if rhs else lhs
                else:
                    nd.name = lhs
            elif kw in ("if", "while", "for", "loop"):
                cond = self.read_expr_until({"{", ";", "do", "then", "until"})
                nd.name = f"{kw} {cond}".strip()
                if self.eat_if("then", "ID"):
                    pass
                elif self.eat_if("do", "ID"):
                    pass
            else:
                nd.name = self.read_expr_until({";", "{"})
            self._finish_stmt(nd)
            # Optional `else`
            if kw == "if" and self.eat_if("else", "ID"):
                else_nd = Node(kind="else", source_file=self.source_file, line=self.peek().line)
                if self.peek().val == "if":
                    sub, _, _ = self.parse_statement(owner, nd)
                    else_nd.children.extend(sub)
                else:
                    self._finish_stmt(else_nd)
                return [nd, else_nd], nd, False
            return [nd], nd, False

        # Handle `expose`, `render`, `filter`
        if t.kind == "ID" and t.val in ("expose", "render", "filter"):
            kw = self.advance().val
            nd = Node(kind=kw, source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            nd.value_expr = self.read_expr_until({";", "{"})
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle `event [occurrence] ...`
        if t.kind == "ID" and t.val == "event":
            self.advance()
            flags["is_event"] = True
            if self.peek().val == "occurrence":
                return self._parse_decl(owner, prev_behavior, start_line, modifiers, user_meta, visibility, flags)
            nd = Node(kind="event", source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            if self.is_name_token(self.peek()) and self.peek(1).val not in ("(",) or self.peek().kind in ("ID", "QNAME"):
                nd.name = self.parse_qualified_name()
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            return [nd], nd, False

        # Handle `#tag name ...` (metadata-typed usage without built-in keyword, e.g. `#clouddd ArrowheadCore`)
        if user_meta and (
            t.val not in DEF_USABLE_KEYWORDS
            and not (t.val == "use" and self.peek(1).val == "case")
            and t.val != "def"
        ):
            nd = Node(kind=user_meta[-1], source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if self.peek().kind == "OP" and self.peek().val == "<":
                nd.short_name = self.parse_bracketed("<", ">")
            if self.is_name_token(self.peek()) and self.peek().val not in ("redefines", "subsets", "references"):
                nd.name = self.parse_name()
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            return [nd], prev_behavior, False

        # Handle built-in definitions & usages
        if t.kind == "ID" and (
            t.val in DEF_USABLE_KEYWORDS
            or (t.val == "use" and self.peek(1).val == "case")
            or t.val == "def"
        ):
            return self._parse_decl(owner, prev_behavior, start_line, modifiers, user_meta, visibility, flags)

        # Handle `end [0..1] item cart: ShoppingCart[1];` (multiplicity right after `end`)
        if t.kind == "OP" and t.val == "[" and "end" in modifiers:
            m = self.parse_bracketed("[", "]")
            sub_nodes, sub_prev, is_t = self.parse_statement(owner, prev_behavior)
            for s in sub_nodes:
                if not s.multiplicity:
                    s.multiplicity = m
                if "end" not in s.modifiers:
                    s.modifiers.append("end")
            return sub_nodes, sub_prev, is_t

        # Fallback: plain feature usage or shorthand redefinition (`:>> foo = bar;`, `x;`, `T1 = 10.0 [N * m];`)
        if t.kind in ("ID", "QNAME") or (t.kind == "OP" and t.val in (":>", ":>>", "::>")):
            # Distinguish shorthand feature vs `redefines x = y`
            nd = Node(kind="attribute" if "attribute" in modifiers else "feature",
                      source_file=self.source_file, line=start_line)
            self._apply_flags(nd, modifiers, user_meta, visibility, flags)
            if t.kind == "ID" and t.val == "redefines":
                pass
            elif t.kind == "OP" and t.val in (":>", ":>>", "::>"):
                pass
            else:
                if t.kind == "ID" and t.val in ("in", "out", "inout", "return", "end"):
                    modifiers.append(self.advance().val)
                if self.peek().kind == "OP" and self.peek().val == "<":
                    nd.short_name = self.parse_bracketed("<", ">")
                if self.is_name_token(self.peek()):
                    nd.name = self.parse_name()
            self._parse_header_relations(nd)
            self._finish_stmt(nd)
            # Detect enum literal inside enum def
            if owner.kind in ("enum def", "enum") and not nd.types and not nd.value_expr and nd.name:
                nd.kind = "enum_literal"
            # Infer kind from parent if shorthand redefinition
            if nd.kind == "feature" and "in" in nd.modifiers or "out" in nd.modifiers or "inout" in nd.modifiers or "return" in nd.modifiers:
                nd.kind = "param"
            elif nd.kind == "feature" and "end" in nd.modifiers:
                nd.kind = "end"
            return [nd], prev_behavior, False

        # Unexpected token — recover safely
        self.warnings.append(f"{self.source_file}:{t.line}: skipped unexpected token {t.kind}({t.val!r})")
        self.skip_to_sync()
        return [], prev_behavior, False

    def _parse_doc_or_comment(self, kind: str, start_line: int) -> List[Node]:
        self.advance()  # doc / comment
        nd = Node(kind=kind, source_file=self.source_file, line=start_line)
        if self.peek().kind == "OP" and self.peek().val == "<":
            nd.short_name = self.parse_bracketed("<", ">")
        # optional name (not `about`, `locale`)
        if self.is_name_token(self.peek()) and self.peek().val not in ("about", "locale"):
            nd.name = self.parse_name()
        if self.eat_if("about", "ID"):
            targets_str = self.read_expr_until({"locale", ";"})
            nd.rel_targets = [x.strip() for x in targets_str.split(",") if x.strip()]
        if self.eat_if("locale", "ID"):
            if self.peek().kind == "STR":
                self.advance()
        if self.peek().kind == "COMMENT":
            nd.text = self.advance().val
        self.eat_if(";")
        return [nd]

    def _parse_rep(self, start_line: int) -> List[Node]:
        nd = Node(kind="rep", source_file=self.source_file, line=start_line)
        if self.eat_if("rep", "ID"):
            if self.is_name_token(self.peek()) and self.peek().val != "language":
                nd.name = self.parse_name()
        if self.eat_if("language", "ID"):
            if self.peek().kind == "STR":
                nd.rel_label = self.advance().val
        if self.peek().kind == "COMMENT":
            nd.text = self.advance().val
        self.eat_if(";")
        return [nd]

    def _parse_decl(
        self, owner: Node, prev_behavior: Optional[Node], start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        t = self.peek()
        if t.val == "use" and self.peek(1).val == "case":
            self.advance()
            self.advance()
            base_kind = "use case"
        else:
            base_kind = self.advance().val
        is_def = False
        if self.eat_if("def", "ID"):
            is_def = True
            kind = f"{base_kind} def" if base_kind != "def" else "def"
        else:
            kind = base_kind

        # Special: `individual def X` -> mark is_individual
        if base_kind == "individual":
            flags["is_individual"] = True
        if base_kind == "occurrence" and flags.get("is_event"):
            kind = "event occurrence"

        nd = Node(kind=kind, source_file=self.source_file, line=start_line, is_def=is_def)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)

        # Optional multiplicity before name, e.g. `part [2] wheels`
        if self.peek().kind == "OP" and self.peek().val == "[":
            nd.multiplicity = self.parse_bracketed("[", "]")

        # Optional short name `<...>`
        if self.peek().kind == "OP" and self.peek().val == "<":
            nd.short_name = self.parse_bracketed("<", ">")

        # Name (skip if next token is a relationship keyword or punctuation)
        # For flow/interface/connection usages, if followed by `.` or `to`, it's a source path, not a name
        if self.is_name_token(self.peek()) and self.peek().val not in (
            "redefines", "subsets", "specializes", "references", "defined",
            "connect", "allocate", "parallel", "chains", "nonunique", "ordered",
            "from", "to", "then", "default",
        ):
            if base_kind in ("flow", "interface", "connection") and not is_def and self.peek(1).val in (".", "to"):
                pass
            else:
                nd.name = self.parse_name()

        # Header relationships (: Type, :> Super, :>> Redef, ::> Ref, [mult], = val)
        stop_kws = {"connect", "allocate", "from", "to", "then", "accept", "do", "via", "by"}
        self._parse_header_relations(nd, stop_at_keywords=stop_kws)

        # Handle inline `connect ...` or shorthand `<src> to <dst>` for interface / connection
        if base_kind in ("interface", "connection") and not is_def:
            if self.eat_if("connect", "ID"):
                self._parse_connect_clause(nd)
            elif self.peek().val in (".", "to") or (self.is_name_token(self.peek()) and self.peek(1).val in (".", "to")):
                self._parse_connect_clause(nd)

        # Handle inline `allocate <src> to <dst>` for allocation
        if base_kind == "allocation" and self.eat_if("allocate", "ID"):
            src = self.read_expr_until({"to", ";", "{"})
            if src:
                nd.rel_sources.append(src)
            if self.eat_if("to", "ID"):
                dst = self.read_expr_until({";", "{"})
                if dst:
                    nd.rel_targets.append(dst)

        # Handle inline `flow [of X] [from] src to dst`
        if base_kind == "flow" and not is_def:
            if self.eat_if("of", "ID"):
                nd.rel_item = self.read_expr_until({"from", "to", ";", "{"})
            if self.eat_if("from", "ID"):
                src = self.read_expr_until({"to", ";", "{"})
                if src:
                    nd.rel_sources.append(src)
            elif self.peek().val == "to":
                if nd.name:
                    nd.rel_sources.append(nd.name)
                    nd.name = ""
            elif not nd.rel_sources and (self.is_name_token(self.peek()) and self.peek(1).val in (".", "to")):
                src = self.read_expr_until({"to", ";", "{"})
                if src:
                    nd.rel_sources.append(src)
            if self.eat_if("to", "ID"):
                dst = self.read_expr_until({";", "{"})
                if dst:
                    nd.rel_targets.append(dst)

        # Handle `action A : Type { ... }` or `state S parallel { ... }`
        self._finish_stmt(nd)

        # Enum literal inside enum def when keyword happens to be e.g. `enum red;`
        if owner.kind in ("enum def", "enum") and nd.kind == "enum" and not is_def and nd.name and not nd.children:
            nd.kind = "enum_literal"

        new_prev = nd if self._is_behavior_node(nd) else prev_behavior
        return [nd], new_prev, False

    def _parse_flow_or_message(
        self, owner: Node, start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
        is_succession: bool,
    ) -> List[Node]:
        kw = self.advance().val  # flow or message
        is_def = bool(self.eat_if("def", "ID"))
        kind = f"{kw} def" if is_def else ("succession flow" if is_succession else kw)
        nd = Node(kind=kind, source_file=self.source_file, line=start_line, is_def=is_def)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        if self.peek().kind == "OP" and self.peek().val == "<":
            nd.short_name = self.parse_bracketed("<", ">")
        # Distinguish `flow name of X from a to b` vs `flow name from a to b` vs `flow a.x to b.y`
        if self.peek().val not in ("of", "from", "to", ";", "{"):
            # Peek ahead: if next is `.` or `to`, it's a source path, not a name!
            if self.peek(1).val in (".", "to"):
                src = self.read_expr_until({"to", ";", "{"})
                if src:
                    nd.rel_sources.append(src)
            else:
                nd.name = self.parse_name()
        if not nd.rel_sources:
            self._parse_header_relations(nd, {"of", "from", "to"})
            if self.eat_if("of", "ID"):
                nd.rel_item = self.read_expr_until({"from", "to", ";", "{"})
            if self.eat_if("from", "ID"):
                src = self.read_expr_until({"to", ";", "{"})
                if src:
                    nd.rel_sources.append(src)
        if self.eat_if("to", "ID"):
            dst = self.read_expr_until({";", "{"})
            if dst:
                nd.rel_targets.append(dst)
        self._finish_stmt(nd)
        return [nd]

    def _parse_first_then(
        self, owner: Node, start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        self.advance()  # first
        nd = Node(kind="succession", source_file=self.source_file, line=start_line)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        src = self.read_expr_until({"then", ";", "{"})
        if src:
            nd.rel_sources.append(src)
        if self.eat_if("then", "ID"):
            dst = self.read_expr_until({";", "{"})
            if dst:
                nd.rel_targets.append(dst)
        self._finish_stmt(nd)
        return [nd], None, False

    def _parse_then_statement(
        self, owner: Node, prev_behavior: Optional[Node],
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        start_line = self.advance().line  # consume 'then'
        self.skip_comments()
        t = self.peek()
        results: List[Node] = []
        src_name = prev_behavior.name if (prev_behavior and prev_behavior.name) else (prev_behavior.kind if prev_behavior else "")

        # Case 1: `then` followed by a declaration / control node / event / action / state
        decl_kws = {
            "action", "state", "fork", "join", "merge", "decide", "event",
            "occurrence", "send", "assign", "terminate", "if", "while", "for",
            "loop", "perform", "exhibit", "include", "accept",
        }
        if t.kind == "ID" and (t.val in decl_kws or t.val in PREFIX_MODIFIERS):
            sub_nodes, sub_prev, _ = self.parse_statement(owner, prev_behavior)
            results.extend(sub_nodes)
            target_node = sub_prev if sub_prev is not None else (sub_nodes[0] if sub_nodes else None)
            if prev_behavior is not None and target_node is not None and target_node is not prev_behavior:
                tgt_name = target_node.name or target_node.kind
                if src_name and tgt_name:
                    edge = Node(
                        kind="succession",
                        rel_sources=[src_name],
                        rel_targets=[tgt_name],
                        source_file=self.source_file,
                        line=start_line,
                    )
                    results.append(edge)
            return results, target_node, False

        # Case 2: target-only `then <target>;` (e.g., `then J;`, `then B1;`, `then done;`, `then S1;`)
        dst = self.read_expr_until({";", "{", "then"})
        if dst:
            edge = Node(
                kind="succession",
                rel_sources=[src_name] if src_name else [],
                rel_targets=[dst],
                source_file=self.source_file,
                line=start_line,
            )
            self._apply_flags(edge, modifiers, user_meta, visibility, flags)
            self._finish_stmt(edge)
            results.append(edge)
        else:
            self.eat_if(";")
        # Do NOT overwrite prev_behavior for target-only `then B1; then B2;`!
        return results, prev_behavior, True

    def _parse_state_action(
        self, owner: Node, prev_behavior: Optional[Node],
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        kw = self.advance().val  # entry, exit, do
        start_line = self.peek().line
        flags[f"is_{kw}"] = True
        nd = Node(kind=kw, name=kw, source_file=self.source_file, line=start_line)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        if self.peek().kind == "OP" and self.peek().val == ";":
            self.advance()
            return [nd], nd, False
        if self.peek().kind == "OP" and self.peek().val == "{":
            self.parse_body(nd)
            return [nd], nd, False
        # e.g. `do action A;` / `do send ...;` / `exit act;`
        if self.peek().val in ("action", "send", "assign", "perform"):
            sub_nodes, _, _ = self.parse_statement(owner, prev_behavior)
            for s in sub_nodes:
                setattr(s, f"is_{kw}", True)
            return sub_nodes, (sub_nodes[0] if sub_nodes else nd), False
        nd.value_expr = self.read_expr_until({";", "{"})
        nd.name = f"{kw} {nd.value_expr}".strip()
        self._finish_stmt(nd)
        return [nd], nd, False

    def _parse_accept_transition(
        self, owner: Node, prev_behavior: Optional[Node],
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        start_line = self.advance().line  # accept
        trig = self.read_expr_until({"via", "if", "do", "then", ";", "{"})
        via = ""
        guard = ""
        effect = ""
        if self.eat_if("via", "ID"):
            via = self.read_expr_until({"if", "do", "then", ";", "{"})
        if self.eat_if("if", "ID"):
            guard = self.read_expr_until({"do", "then", ";", "{"})
        if self.eat_if("do", "ID"):
            effect = self.read_expr_until({"then", ";", "{"})
        if self.eat_if("then", "ID"):
            dst = self.read_expr_until({";", "{"})
            src = prev_behavior.name if (prev_behavior and prev_behavior.name) else ""
            tr = Node(
                kind="transition",
                rel_sources=[src] if src else [],
                rel_targets=[dst] if dst else [],
                trigger=trig, via=via, guard=guard, effect=effect,
                source_file=self.source_file, line=start_line,
            )
            self._apply_flags(tr, modifiers, user_meta, visibility, flags)
            self._finish_stmt(tr)
            return [tr], prev_behavior, True
        nd = Node(
            kind="accept", name=f"accept {trig}".strip(),
            trigger=trig, via=via, guard=guard, effect=effect,
            source_file=self.source_file, line=start_line,
        )
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        self._finish_stmt(nd)
        return [nd], nd, False

    def _parse_transition(
        self, owner: Node, prev_behavior: Optional[Node], start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        self.advance()  # transition
        tr = Node(kind="transition", source_file=self.source_file, line=start_line)
        self._apply_flags(tr, modifiers, user_meta, visibility, flags)
        if self.is_name_token(self.peek()) and self.peek().val not in ("first", "accept", "if", "do", "then"):
            tr.name = self.parse_name()
        if self.eat_if("first", "ID"):
            src = self.read_expr_until({"accept", "if", "do", "then", ";", "{"})
            if src:
                tr.rel_sources.append(src)
        if self.eat_if("accept", "ID"):
            tr.trigger = self.read_expr_until({"via", "if", "do", "then", ";", "{"})
            if self.eat_if("via", "ID"):
                tr.via = self.read_expr_until({"if", "do", "then", ";", "{"})
        if self.eat_if("if", "ID"):
            tr.guard = self.read_expr_until({"do", "then", ";", "{"})
        if self.eat_if("do", "ID"):
            tr.effect = self.read_expr_until({"then", ";", "{"})
        if self.eat_if("then", "ID"):
            dst = self.read_expr_until({";", "{"})
            if dst:
                tr.rel_targets.append(dst)
        self._finish_stmt(tr)
        return [tr], prev_behavior, True

    def _parse_satisfy_verify(
        self, owner: Node, start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> List[Node]:
        kw = self.advance().val  # satisfy / verify
        flags[f"is_{kw}"] = True
        nd = Node(kind=kw, source_file=self.source_file, line=start_line)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        if self.eat_if("requirement", "ID"):
            pass
        req = self.read_expr_until({"by", ":", ":>", ";", "{"})
        if req:
            nd.name = req
            nd.rel_targets.append(req)
        self._parse_header_relations(nd, {"by"})
        if self.eat_if("by", "ID"):
            subj = self.read_expr_until({";", "{"})
            if subj:
                nd.rel_sources.append(subj)
        self._finish_stmt(nd)
        return [nd]

    def _parse_ref_behavior(
        self, owner: Node, prev_behavior: Optional[Node], start_line: int,
        modifiers: List[str], user_meta: List[str], visibility: str, flags: Dict[str, bool],
    ) -> Tuple[List[Node], Optional[Node], bool]:
        kw = self.advance().val  # perform / exhibit / include
        flags[f"is_{kw}"] = True
        # e.g. `perform action takePicture[*] :> PictureTaking::takePicture;`
        # or   `perform takePicture.focus;`
        # or   `exhibit state vehicleStates { ... }`
        # or   `include use case uc1;`
        nxt = self.peek()
        if nxt.kind == "ID" and (nxt.val in ("action", "state") or (nxt.val == "use" and self.peek(1).val == "case")):
            sub_nodes, sub_prev, _ = self.parse_statement(owner, prev_behavior)
            for s in sub_nodes:
                setattr(s, f"is_{kw}", True)
            return sub_nodes, sub_prev, False
        nd = Node(kind=kw, source_file=self.source_file, line=start_line)
        self._apply_flags(nd, modifiers, user_meta, visibility, flags)
        ref = self.parse_qualified_name()
        if ref:
            nd.name = ref
            nd.rel_targets.append(ref)
        self._parse_header_relations(nd)
        self._finish_stmt(nd)
        return [nd], nd, False


# ---------------------------------------------------------------------------
# Workspace & Cross-File Resolution
# ---------------------------------------------------------------------------

class Workspace:
    def __init__(self, name: str, rel_out_path: Path, sysml_files: List[Path]):
        self.name = name
        self.rel_out_path = rel_out_path  # without extension
        self.sysml_files = sysml_files
        self.file_roots: List[Node] = []
        self.warnings: List[str] = []
        self.by_qname: Dict[str, Node] = {}
        self.by_name: Dict[str, List[Node]] = {}
        self.imports_by_ns: Dict[int, List[Tuple[str, bool, bool]]] = {}  # id(ns) -> [(path, is_public, is_recursive)]
        self.all_nodes: List[Node] = []

    def parse_all(self) -> None:
        for path in self.sysml_files:
            text = path.read_text(encoding="utf-8", errors="replace")
            tokens = tokenize(text)
            parser = Parser(tokens, str(path))
            root = parser.parse_file()
            self.file_roots.append(root)
            self.warnings.extend(parser.warnings)
        self._index()

    def _index(self) -> None:
        def walk(node: Node, prefix: str) -> None:
            self.all_nodes.append(node)
            if node.kind == "import":
                ns = node.parent
                if ns is not None:
                    raw = node.name.strip()
                    is_rec = raw.endswith("::**")
                    is_pub = node.visibility == "public"
                    self.imports_by_ns.setdefault(id(ns), []).append((raw, is_pub, is_rec))
                return
            if node.name and node.kind not in ("file", "doc", "comment", "rep", "succession", "transition", "bind", "dependency"):
                clean = node.name.strip("'")
                qn = f"{prefix}::{clean}" if prefix else clean
                node.qname = qn
                self.by_qname.setdefault(qn, node)
                self.by_name.setdefault(clean, []).append(node)
                next_prefix = qn
            else:
                next_prefix = prefix
            for ch in node.children:
                walk(ch, next_prefix)

        for r in self.file_roots:
            walk(r, "")

    def _is_stdlib(self, path: str) -> bool:
        clean = path.lstrip("~").strip()
        if not clean:
            return False
        root = clean.split("::")[0].split(".")[0].strip("'")
        return root in STDLIB_ROOTS

    def _find_child(self, ns: Node, part: str) -> Optional[Node]:
        p_clean = part.strip("'")
        for ch in ns.children:
            if ch.name and ch.name.strip("'") == p_clean and ch.kind not in ("import", "doc", "comment", "rep"):
                return ch
        return None

    def _follow_path_from(self, base: Node, parts: List[str]) -> Optional[Node]:
        cur = base
        for p in parts:
            nxt = self._find_child(cur, p)
            if nxt is None:
                return None
            cur = nxt
        return cur

    def _lookup_in_ns(self, ns: Node, parts: List[str], visited_ns: Set[int], public_only: bool = False) -> Optional[Node]:
        if id(ns) in visited_ns:
            return None
        visited_ns.add(id(ns))
        # Direct child match
        found = self._follow_path_from(ns, parts)
        if found is not None:
            return found
        # Check imports in ns
        for raw, is_pub, is_rec in self.imports_by_ns.get(id(ns), []):
            if public_only and not is_pub:
                continue
            if self._is_stdlib(raw):
                continue
            if raw.endswith("::**"):
                base_path = raw[:-4]
                imp_ns = self._resolve_absolute(base_path)
                if imp_ns is not None:
                    # Recursive search under imp_ns
                    hit = self._lookup_recursive(imp_ns, parts, visited_ns)
                    if hit is not None:
                        return hit
            elif raw.endswith("::*"):
                base_path = raw[:-3]
                imp_ns = self._resolve_absolute(base_path)
                if imp_ns is not None:
                    hit = self._lookup_in_ns(imp_ns, parts, visited_ns, public_only=True)
                    if hit is not None:
                        return hit
            else:
                # Explicit element import: `import P::Foo;`
                segs = [s.strip("'") for s in raw.split("::")]
                if segs and segs[-1] == parts[0].strip("'"):
                    imp_target = self._resolve_absolute(raw)
                    if imp_target is not None:
                        if len(parts) == 1:
                            return imp_target
                        hit = self._follow_path_from(imp_target, parts[1:])
                        if hit is not None:
                            return hit
        return None

    def _lookup_recursive(self, ns: Node, parts: List[str], visited_ns: Set[int]) -> Optional[Node]:
        hit = self._follow_path_from(ns, parts)
        if hit is not None:
            return hit
        for ch in ns.children:
            if ch.kind in ("package", "part def", "part", "action def", "action", "state def", "state"):
                if id(ch) in visited_ns:
                    continue
                visited_ns.add(id(ch))
                hit = self._lookup_recursive(ch, parts, visited_ns)
                if hit is not None:
                    return hit
        return None

    def _resolve_absolute(self, path: str) -> Optional[Node]:
        clean = path.lstrip("~").strip()
        if not clean or self._is_stdlib(clean):
            return None
        segs = [s.strip("'") for s in clean.replace(".", "::").split("::") if s]
        if not segs:
            return None
        qn = "::".join(segs)
        if qn in self.by_qname:
            return self.by_qname[qn]
        # Search top-level children of all file roots (workspace-level cross-file lookup)
        for root in self.file_roots:
            hit = self._follow_path_from(root, segs)
            if hit is not None:
                return hit
        return None

    def resolve(self, raw_path: str, ctx: Optional[Node]) -> Tuple[Optional[Node], str]:
        """
        Resolve raw_path relative to ctx (walking enclosing namespaces + imports).
        Returns (resolved_node, trailing_subpath). If unresolved, (None, raw_path).
        """
        clean = raw_path.lstrip("~").strip()
        # Strip multiplicity / indexing expressions like `frontWheel#(1)` -> `frontWheel`
        clean = re.sub(r"\s*#\(.*\)$", "", clean).strip()
        clean = re.sub(r"\s*\[.*\]$", "", clean).strip()
        if not clean or self._is_stdlib(clean):
            return None, ""

        # Split on `::` and `.`
        parts = [p.strip("'") for p in re.split(r"::|\.", clean) if p.strip()]
        if not parts:
            return None, ""

        # 1. Absolute qname match
        hit = self._resolve_absolute(clean)
        if hit is not None:
            return hit, ""

        # 2. Walk enclosing namespaces upward from ctx
        cur = ctx
        while cur is not None:
            visited: Set[int] = set()
            hit = self._lookup_in_ns(cur, parts, visited)
            if hit is not None:
                return hit, ""
            cur = cur.parent

        # 3. Try all file roots (cross-file top-level packages / defs)
        for root in self.file_roots:
            visited = set()
            hit = self._lookup_in_ns(root, parts, visited)
            if hit is not None:
                return hit, ""

        # 4. Partial prefix match for dotted paths (e.g., `producer.publish_source_event`)
        if len(parts) > 1:
            for k in range(len(parts) - 1, 0, -1):
                prefix_str = "::".join(parts[:k])
                trailing = ".".join(parts[k:])
                hit, _ = self.resolve(prefix_str, ctx)
                if hit is not None:
                    return hit, trailing

        # 5. Unique simple name fallback within workspace
        if len(parts) == 1:
            cands = self.by_name.get(parts[0], [])
            if len(cands) == 1:
                return cands[0], ""
            defs = [c for c in cands if c.is_def]
            if len(defs) == 1:
                return defs[0], ""

        return None, clean


# ---------------------------------------------------------------------------
# PlantUML Emitter (compatible with PlantUML 1.2020.02)
# ---------------------------------------------------------------------------

PUML_HEADER = """@startuml
hide circle
hide empty members
skinparam shadowing false
skinparam wrapWidth 260
skinparam packageStyle folder
skinparam defaultFontName sans-serif
skinparam ArrowColor #4A5568
skinparam NoteBackgroundColor #FFFDE7
skinparam NoteBorderColor #C0A000
skinparam PackageBackgroundColor #F9FAFB
skinparam PackageBorderColor #718096
skinparam class {
  BackgroundColor #FFFFFF
  BorderColor #4A5568
  RoundCorner 4
  AttributeFontSize 11
  StereotypeFontSize 10
  BackgroundColor<<part def>> #E3F0FC
  BorderColor<<part def>> #2B5B84
  BackgroundColor<<part>> #F0F7FD
  BorderColor<<part>> #2B5B84
  RoundCorner<<part>> 14
  BackgroundColor<<item def>> #E8F4FA
  BorderColor<<item def>> #2C6E91
  BackgroundColor<<item>> #F2F9FC
  BorderColor<<item>> #2C6E91
  RoundCorner<<item>> 14
  BackgroundColor<<attribute def>> #EDF2F7
  BorderColor<<attribute def>> #4A5568
  BackgroundColor<<enum def>> #EDF2F7
  BorderColor<<enum def>> #4A5568
  BackgroundColor<<port def>> #E0F5F2
  BorderColor<<port def>> #1F7A73
  BackgroundColor<<port>> #EFFAF8
  BorderColor<<port>> #1F7A73
  RoundCorner<<port>> 14
  BackgroundColor<<interface def>> #E0F5F2
  BorderColor<<interface def>> #1F7A73
  BackgroundColor<<interface>> #EFFAF8
  BorderColor<<interface>> #1F7A73
  BackgroundColor<<connection def>> #E0F5F2
  BorderColor<<connection def>> #1F7A73
  BackgroundColor<<connection>> #EFFAF8
  BorderColor<<connection>> #1F7A73
  BackgroundColor<<allocation def>> #E0F5F2
  BorderColor<<allocation def>> #1F7A73
  BackgroundColor<<allocation>> #EFFAF8
  BorderColor<<allocation>> #1F7A73
  BackgroundColor<<flow def>> #E0F5F2
  BorderColor<<flow def>> #1F7A73
  BackgroundColor<<action def>> #E6F6EC
  BorderColor<<action def>> #2E7D4F
  BackgroundColor<<action>> #F1FAF4
  BorderColor<<action>> #2E7D4F
  RoundCorner<<action>> 16
  BackgroundColor<<state def>> #E6F6EC
  BorderColor<<state def>> #2E7D4F
  BackgroundColor<<state>> #F1FAF4
  BorderColor<<state>> #2E7D4F
  RoundCorner<<state>> 16
  BackgroundColor<<calc def>> #E6F6EC
  BorderColor<<calc def>> #2E7D4F
  BackgroundColor<<calc>> #F1FAF4
  BorderColor<<calc>> #2E7D4F
  RoundCorner<<calc>> 16
  BackgroundColor<<fork>> #D8F0E2
  BorderColor<<fork>> #2E7D4F
  BackgroundColor<<join>> #D8F0E2
  BorderColor<<join>> #2E7D4F
  BackgroundColor<<merge>> #D8F0E2
  BorderColor<<merge>> #2E7D4F
  BackgroundColor<<decide>> #D8F0E2
  BorderColor<<decide>> #2E7D4F
  BackgroundColor<<requirement def>> #FFF8E1
  BorderColor<<requirement def>> #B28704
  BackgroundColor<<requirement>> #FFFCF0
  BorderColor<<requirement>> #B28704
  RoundCorner<<requirement>> 14
  BackgroundColor<<constraint def>> #FFF8E1
  BorderColor<<constraint def>> #B28704
  BackgroundColor<<constraint>> #FFFCF0
  BorderColor<<constraint>> #B28704
  BackgroundColor<<concern def>> #FFF8E1
  BorderColor<<concern def>> #B28704
  BackgroundColor<<analysis def>> #FFF3E0
  BorderColor<<analysis def>> #C06C00
  BackgroundColor<<analysis>> #FFF8EE
  BorderColor<<analysis>> #C06C00
  BackgroundColor<<verification def>> #FFF3E0
  BorderColor<<verification def>> #C06C00
  BackgroundColor<<verification>> #FFF8EE
  BorderColor<<verification>> #C06C00
  BackgroundColor<<use case def>> #FFF3E0
  BorderColor<<use case def>> #C06C00
  BackgroundColor<<use case>> #FFF8EE
  BorderColor<<use case>> #C06C00
  RoundCorner<<use case>> 18
  BackgroundColor<<occurrence def>> #F1ECFA
  BorderColor<<occurrence def>> #6B46C1
  BackgroundColor<<occurrence>> #F7F4FC
  BorderColor<<occurrence>> #6B46C1
  RoundCorner<<occurrence>> 14
  BackgroundColor<<individual def>> #F1ECFA
  BorderColor<<individual def>> #6B46C1
  BackgroundColor<<individual>> #F7F4FC
  BorderColor<<individual>> #6B46C1
  RoundCorner<<individual>> 14
  BackgroundColor<<snapshot>> #F1ECFA
  BorderColor<<snapshot>> #6B46C1
  BackgroundColor<<timeslice>> #F1ECFA
  BorderColor<<timeslice>> #6B46C1
  BackgroundColor<<metadata def>> #ECEFF4
  BorderColor<<metadata def>> #5E6C84
  BackgroundColor<<view def>> #ECEFF4
  BorderColor<<view def>> #5E6C84
  BackgroundColor<<viewpoint def>> #ECEFF4
  BorderColor<<viewpoint def>> #5E6C84
  BackgroundColor<<rendering def>> #ECEFF4
  BorderColor<<rendering def>> #5E6C84
}
"""


def sanitize_label(s: str, max_len: int = 100) -> str:
    s = re.sub(r"\s+", " ", s).strip()
    s = s.replace('"', "'")
    if len(s) > max_len:
        s = s[: max_len - 3] + "..."
    return s


def sanitize_member(s: str, max_len: int = 110) -> str:
    s = re.sub(r"\s+", " ", s).strip()
    # Prevent PlantUML creole separator lines or brace issues inside class bodies
    s = s.replace("{", "(").replace("}", ")")
    s = s.replace("--", "−-").replace("==", "＝=").replace("..", "·.").replace("__", "_ ")
    if len(s) > max_len:
        s = s[: max_len - 3] + "..."
    return s


def sanitize_stereo(s: str) -> str:
    # NEVER allow `#` inside <<...>> in PlantUML 1.2020.02!
    s = s.replace("#", "").replace("<", "").replace(">", "").strip()
    s = re.sub(r"\s+", " ", s)
    return s


class PlantUMLEmitter:
    def __init__(self, ws: Workspace):
        self.ws = ws
        self.total_lines = sum(
            sum(1 for _ in f.open(encoding="utf-8", errors="replace"))
            for f in ws.sysml_files
        )
        self.is_huge = self.total_lines > 1000
        self.promoted_ids: Set[int] = set()
        self.alias_map: Dict[int, str] = {}
        self.counter = 0
        self.edges: List[str] = []
        self.seen_edges: Set[str] = set()
        self.edge_refs: Set[int] = set()  # nodes referenced as explicit edge endpoints
        self.notes: List[Tuple[str, str, List[int]]] = []  # (alias, text, target_node_ids)
        self.manifest_nodes: List[Dict[str, object]] = []
        self.manifest_edges: List[Dict[str, object]] = []
        self.seen_manifest_edges: Set[Tuple[str, str, str, str, str]] = set()
        self.alias_to_node_index: Dict[str, int] = {}

    def _new_alias(self, prefix: str, node: Node) -> str:
        if id(node) in self.alias_map:
            return self.alias_map[id(node)]
        self.counter += 1
        a = f"{prefix}_{self.counter}"
        self.alias_map[id(node)] = a
        return a

    def _record_manifest_node(
        self,
        alias: str,
        name: str,
        raw_name: str,
        stereotype: str,
        parent_alias: Optional[str],
        qname: str,
        compartments: Dict[str, List[str]],
    ) -> None:
        if alias in self.alias_to_node_index:
            return
        non_empty = {k: list(v) for k, v in compartments.items() if v}
        flat_members: List[str] = []
        for entries in non_empty.values():
            flat_members.extend(entries)
        self.alias_to_node_index[alias] = len(self.manifest_nodes)
        self.manifest_nodes.append(
            {
                "alias": alias,
                "name": name,
                "raw_name": raw_name,
                "stereotype": stereotype,
                "parent": parent_alias,
                "qname": qname,
                "compartments": non_empty,
                "members": flat_members,
            }
        )

    def _parent_alias_for(self, node: Node) -> Optional[str]:
        cur = node.parent
        while cur is not None:
            pa = self.alias_map.get(id(cur))
            if pa:
                return pa
            cur = cur.parent
        return None

    def _add_edge(self, src_alias: str, arrow: str, dst_alias: str, label: str = "") -> None:
        if not src_alias or not dst_alias or src_alias == dst_alias:
            return
        lbl = sanitize_label(label, 80) if label else ""
        # Avoid `:` inside edge label breaking layout if unescaped; keep clean
        line = f"{src_alias} {arrow} {dst_alias}" + (f" : {lbl}" if lbl else "")
        if line not in self.seen_edges:
            self.seen_edges.add(line)
            self.edges.append(line)
        kind = classify_edge(arrow, lbl)
        ekey = (src_alias, dst_alias, arrow, kind, lbl)
        if ekey not in self.seen_manifest_edges:
            self.seen_manifest_edges.add(ekey)
            self.manifest_edges.append(
                {
                    "src": src_alias,
                    "dst": dst_alias,
                    "arrow": arrow,
                    "kind": kind,
                    "label": lbl,
                }
            )

    def _is_structural_container(self, node: Node) -> bool:
        return node.kind in ("package", "file")

    def _has_promotable_children(self, node: Node) -> bool:
        for ch in node.children:
            if ch.kind in ("part", "action", "state", "requirement", "use case", "occurrence",
                           "individual", "fork", "join", "merge", "decide", "interface",
                           "connection", "allocation", "snapshot", "timeslice", "view",
                           "analysis", "verification", "constraint", "calc"):
                return True
            if ch.is_def:
                return True
        return False

    def _has_meaningful_body(self, node: Node) -> bool:
        for ch in node.children:
            if ch.kind not in ("doc", "comment", "import"):
                return True
        return False

    def _mark_edge_refs(self) -> None:
        """First pass: mark nodes explicitly referenced by edges so they get promoted."""
        for nd in self.ws.all_nodes:
            if nd.kind in ("connection", "interface", "allocation", "flow", "succession flow",
                           "message", "succession", "transition", "bind", "dependency",
                           "satisfy", "verify", "perform", "exhibit", "include"):
                ctx = nd.parent
                for s in nd.rel_sources:
                    hit, _ = self.ws.resolve(s, ctx)
                    if hit is not None and not self._is_structural_container(hit):
                        self.edge_refs.add(id(hit))
                for t in nd.rel_targets:
                    hit, _ = self.ws.resolve(t, ctx)
                    if hit is not None and not self._is_structural_container(hit):
                        self.edge_refs.add(id(hit))
            if nd.kind == "comment":
                for t in nd.rel_targets:
                    hit, _ = self.ws.resolve(t, nd.parent)
                    if hit is not None:
                        self.edge_refs.add(id(hit))
            for _, tgt in nd.types:
                hit, _ = self.ws.resolve(tgt, nd.parent)
                if hit is not None and not self._is_structural_container(hit):
                    self.edge_refs.add(id(hit))

    def _should_promote(self, node: Node) -> bool:
        if node.kind in ("file", "package", "import", "doc", "comment", "rep",
                         "enum_literal", "param", "end", "alias", "expose",
                         "render", "filter", "bind", "dependency", "succession",
                         "transition", "flow", "succession flow", "message",
                         "satisfy", "verify", "perform", "exhibit", "include",
                         "assert", "assume", "require", "entry", "do", "exit",
                         "send", "assign", "terminate", "accept", "if", "while",
                         "for", "loop", "else", "metadata_usage", "feature",
                         "attribute", "event", "event occurrence"):
            return False
        if node.is_def:
            return True
        parent = node.parent
        is_top_level = parent is not None and parent.kind in ("file", "package")
        if is_top_level:
            # In huge workspaces, keep leaf top-level items/ports/constraints/attributes compact
            if self.is_huge and not self._has_meaningful_body(node) and node.kind in ("item", "port", "attribute", "constraint"):
                return False
            return True
        # Nested usages
        if node.kind in ("fork", "join", "merge", "decide"):
            return True
        if node.kind in ("connection", "interface", "allocation") and (node.rel_sources or node.rel_targets):
            # Render as edges rather than extra boxes unless they have a body
            return self._has_meaningful_body(node)
        if node.kind in PROMOTABLE_USAGE_KINDS or node.user_metadata:
            if self.is_huge:
                # For huge models (Vehicle Example / SimpleVehicleModel.sysml), only promote composite nodes
                return self._has_promotable_children(node) or (id(node) in self.edge_refs and self._has_meaningful_body(node))
            if self._has_promotable_children(node):
                return True
            if id(node) in self.edge_refs and node.kind in ("part", "action", "state", "requirement", "use case", "occurrence", "individual", "analysis", "verification", "port"):
                return True
        return False

    def _compute_promotions(self) -> None:
        self._mark_edge_refs()
        for nd in self.ws.all_nodes:
            if self._should_promote(nd):
                self.promoted_ids.add(id(nd))
        # Ensure packages that hold declarations have aliases
        for nd in self.ws.all_nodes:
            if nd.kind == "package":
                self._new_alias("pkg", nd)
            elif id(nd) in self.promoted_ids:
                self._new_alias("n", nd)

    def _nearest_diagram_entity(self, node: Optional[Node]) -> Tuple[Optional[Node], str]:
        """Walk upward from node to nearest promoted node or package."""
        sub: List[str] = []
        cur = node
        while cur is not None:
            if id(cur) in self.promoted_ids or cur.kind == "package":
                return cur, ".".join(reversed(sub))
            if cur.name and cur.kind != "file":
                sub.append(cur.name)
            cur = cur.parent
        return None, ""

    def _resolve_endpoint(self, raw: str, ctx: Optional[Node]) -> Tuple[Optional[str], str]:
        hit, tail = self.ws.resolve(raw, ctx)
        if hit is None:
            return None, tail or raw
        ent, extra = self._nearest_diagram_entity(hit)
        if ent is None:
            return None, tail or raw
        sub = ".".join(x for x in (extra, tail) if x)
        return self.alias_map.get(id(ent)), sub

    def _stereotype_for(self, node: Node) -> str:
        if node.user_metadata:
            base = node.user_metadata[-1]
            if node.kind in DEF_USABLE_KEYWORDS or node.is_def:
                if node.kind != base:
                    return sanitize_stereo(f"{base} {node.kind}")
            return sanitize_stereo(base)
        if node.is_individual and not node.kind.startswith("individual"):
            return sanitize_stereo(f"individual {node.kind}")
        if node.is_variation:
            return sanitize_stereo(f"variation {node.kind}")
        if node.is_variant:
            return sanitize_stereo(f"variant {node.kind}")
        if node.is_abstract:
            return sanitize_stereo(f"abstract {node.kind}")
        return sanitize_stereo(node.kind)

    def _display_name_for(self, node: Node) -> str:
        parts = []
        if node.short_name:
            parts.append(f"<{node.short_name}>")
        if node.name:
            parts.append(node.name)
        elif node.types:
            parts.append(f": {node.types[0][1]}")
        else:
            parts.append(f"({node.kind})")
        if node.multiplicity:
            parts.append(f"[{node.multiplicity}]")
        return sanitize_label(" ".join(parts), 72)

    def _format_member_line(self, ch: Node) -> str:
        bits: List[str] = []
        if ch.modifiers:
            keep = [m for m in ch.modifiers if m in ("in", "out", "inout", "return", "end", "ref", "abstract", "variation", "variant", "derived", "constant")]
            if keep:
                bits.append(" ".join(keep))
        # Avoid duplicating kind when name already starts with it (e.g. `send ...`, `accept ...`, `exit ...`)
        if ch.kind not in ("feature", "param", "end", "enum_literal", "doc", "rep"):
            if not (ch.name and (ch.name == ch.kind or ch.name.startswith(ch.kind + " "))):
                bits.append(ch.kind)
        if ch.short_name:
            bits.append(f"<{ch.short_name}>")
        if ch.name:
            nm = ch.name
            if ch.multiplicity:
                nm += f"[{ch.multiplicity}]"
            bits.append(nm)
        for op, tgt in ch.types[:2]:
            bits.append(f"{op} {tgt}")
        if ch.value_expr and ch.kind not in ("send", "entry", "do", "exit", "if", "while", "for", "loop"):
            val = sanitize_member(ch.value_expr, 48)
            bits.append(f"= {val}")
        return sanitize_member(" ".join(bits))

    def _emit_class(self, node: Node, indent: str, lines: List[str]) -> None:
        alias = self._new_alias("n", node)
        disp = self._display_name_for(node)
        stereo = self._stereotype_for(node)

        # Bucket non-promoted children into clean compartments
        compartments: Dict[str, List[str]] = {
            "attributes": [],
            "ports": [],
            "parts": [],
            "items": [],
            "actions": [],
            "states": [],
            "constraints": [],
            "requirements": [],
            "perform / exhibit": [],
            "events": [],
            "doc": [],
            "members": [],
        }

        for ch in node.children:
            if ch.kind in ("import", "comment"):
                continue
            if id(ch) in self.promoted_ids:
                continue
            if ch.kind == "doc":
                txt = sanitize_member(ch.text, 100)
                if txt:
                    compartments["doc"].append(txt)
                continue
            if ch.kind == "rep":
                lang = ch.rel_label or "code"
                txt = sanitize_member(ch.text, 80)
                compartments["members"].append(f"[{lang}] {txt}" if txt else f"[{lang}]")
                continue
            if ch.kind in ("connection", "interface", "allocation", "flow", "succession flow",
                           "message", "succession", "transition", "bind", "dependency",
                           "satisfy", "verify"):
                # Emitted as edges in edge pass
                continue
            if ch.kind in ("perform", "exhibit", "include") or ch.is_perform or ch.is_exhibit or ch.is_include:
                compartments["perform / exhibit"].append(self._format_member_line(ch))
                continue
            if ch.kind in ("attribute", "param"):
                compartments["attributes"].append(self._format_member_line(ch))
            elif ch.kind == "port":
                compartments["ports"].append(self._format_member_line(ch))
            elif ch.kind == "part":
                compartments["parts"].append(self._format_member_line(ch))
            elif ch.kind == "item":
                compartments["items"].append(self._format_member_line(ch))
            elif ch.kind in ("action", "entry", "do", "exit", "send", "assign", "terminate", "accept", "if", "while", "for", "loop"):
                compartments["actions"].append(self._format_member_line(ch))
            elif ch.kind == "state":
                compartments["states"].append(self._format_member_line(ch))
            elif ch.kind in ("constraint", "assert", "assume", "require", "calc"):
                compartments["constraints"].append(self._format_member_line(ch))
            elif ch.kind in ("requirement", "objective", "subject", "actor", "stakeholder"):
                compartments["requirements"].append(self._format_member_line(ch))
            elif ch.kind in ("event", "event occurrence"):
                compartments["events"].append(self._format_member_line(ch))
            elif ch.kind == "enum_literal":
                compartments["members"].append(sanitize_member(ch.name))
            elif ch.kind == "alias":
                compartments["members"].append(f"alias {ch.name} = {ch.is_alias_for}")
            elif ch.kind in ("expose", "render", "filter"):
                compartments["members"].append(sanitize_member(f"{ch.kind} {ch.value_expr}"))
            else:
                line = self._format_member_line(ch)
                if line:
                    compartments["members"].append(line)

        has_members = any(v for v in compartments.values())
        self._record_manifest_node(
            alias=alias,
            name=disp,
            raw_name=node.name or disp,
            stereotype=stereo,
            parent_alias=self._parent_alias_for(node),
            qname=node.qname,
            compartments=compartments,
        )
        if not has_members:
            lines.append(f'{indent}class "{disp}" as {alias} <<{stereo}>>')
            return

        lines.append(f'{indent}class "{disp}" as {alias} <<{stereo}>> {{')
        max_per_comp = 16 if self.is_huge else 30
        for cname, entries in compartments.items():
            if not entries:
                continue
            lines.append(f"{indent}  -- {cname} --")
            for entry in entries[:max_per_comp]:
                lines.append(f"{indent}  {entry}")
            if len(entries) > max_per_comp:
                lines.append(f"{indent}  ... ({len(entries) - max_per_comp} more)")
        lines.append(f"{indent}}}")

    def _emit_container(self, node: Node, indent: str, lines: List[str]) -> None:
        if node.kind == "package":
            alias = self._new_alias("pkg", node)
            disp = sanitize_label(node.name or "(package)", 72)
            self._record_manifest_node(
                alias=alias,
                name=disp,
                raw_name=node.name or disp,
                stereotype="package",
                parent_alias=self._parent_alias_for(node),
                qname=node.qname,
                compartments={},
            )
            lines.append(f'{indent}package "{disp}" as {alias} {{')
            sub_indent = indent + "  "
            for ch in node.children:
                if ch.kind == "package":
                    self._emit_container(ch, sub_indent, lines)
                elif id(ch) in self.promoted_ids:
                    self._emit_class(ch, sub_indent, lines)
            lines.append(f"{indent}}}")
        else:
            # file root: emit packages and top-level promoted classes
            for ch in node.children:
                if ch.kind == "package":
                    self._emit_container(ch, indent, lines)
                elif id(ch) in self.promoted_ids:
                    self._emit_class(ch, indent, lines)

    def _emit_nested_promoted(self, lines: List[str]) -> None:
        """Emit promoted nodes whose parent is NOT a package/file (e.g., nested parts/states/actions)."""
        # Group them inside the enclosing package block or at root with composition edges
        for nd in self.ws.all_nodes:
            if id(nd) not in self.promoted_ids:
                continue
            if nd.parent is None or nd.parent.kind in ("file", "package"):
                continue
            self._emit_class(nd, "", lines)

    def _collect_edges_and_notes(self) -> None:
        # Track package-level imports
        for ns_id, imps in self.ws.imports_by_ns.items():
            ns = next((n for n in self.ws.all_nodes if id(n) == ns_id), None)
            if ns is None or ns.kind != "package":
                continue
            src_alias = self.alias_map.get(id(ns))
            if not src_alias:
                continue
            for raw, _, _ in imps:
                if self.ws._is_stdlib(raw):
                    continue
                base = re.sub(r"::\*\*?$", "", raw)
                hit, _ = self.ws.resolve(base, ns)
                if hit is not None and hit.kind == "package":
                    dst_alias = self.alias_map.get(id(hit))
                    if dst_alias and dst_alias != src_alias:
                        self._add_edge(src_alias, "..>", dst_alias, "<<import>>")

        for nd in self.ws.all_nodes:
            # Composition edges for promoted nested children
            if id(nd) in self.promoted_ids and nd.parent is not None and id(nd.parent) in self.promoted_ids:
                p_alias = self.alias_map.get(id(nd.parent))
                c_alias = self.alias_map.get(id(nd))
                if p_alias and c_alias:
                    self._add_edge(p_alias, "*--", c_alias)

            # Type / specialization / redefinition / reference edges from promoted nodes
            if id(nd) in self.promoted_ids:
                src_alias = self.alias_map.get(id(nd))
                for op, tgt in nd.types:
                    dst_alias, sub = self._resolve_endpoint(tgt, nd.parent)
                    if not dst_alias or dst_alias == src_alias:
                        continue
                    if op == ":":
                        # Typing: usage ..|> def
                        lbl = f": {sub}" if sub else ""
                        self._add_edge(src_alias, "..|>", dst_alias, lbl)
                    elif op == ":>>":
                        self._add_edge(src_alias, "--|>", dst_alias, f":>> {sub}".strip())
                    elif op == ":>":
                        self._add_edge(src_alias, "--|>", dst_alias, sub)
                    elif op == "::>":
                        self._add_edge(src_alias, "..>", dst_alias, f"::> {sub}".strip())

            # Perform / exhibit / include references
            if nd.kind in ("perform", "exhibit", "include") or nd.is_perform or nd.is_exhibit or nd.is_include:
                owner_ent, _ = self._nearest_diagram_entity(nd.parent)
                if owner_ent is not None:
                    src_alias = self.alias_map.get(id(owner_ent))
                    stereo = "<<perform>>" if (nd.kind == "perform" or nd.is_perform) else (
                        "<<exhibit>>" if (nd.kind == "exhibit" or nd.is_exhibit) else "<<include>>"
                    )
                    targets = list(nd.rel_targets)
                    for op, tgt in nd.types:
                        if op in (":>", ":>>", ":"):
                            targets.append(tgt)
                    for tgt in targets:
                        dst_alias, sub = self._resolve_endpoint(tgt, nd.parent)
                        if dst_alias and dst_alias != src_alias:
                            lbl = f"{stereo} {sub}".strip() if sub else stereo
                            self._add_edge(src_alias, "..>", dst_alias, lbl)

            # Connections / Interfaces
            if nd.kind in ("connection", "interface") and (nd.rel_sources or nd.rel_targets):
                if nd.rel_sources and nd.rel_targets:
                    src_a, src_sub = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                    for tgt in nd.rel_targets:
                        dst_a, dst_sub = self._resolve_endpoint(tgt, nd.parent)
                        if src_a and dst_a:
                            tag = "<<interface>>" if nd.kind == "interface" else "<<connect>>"
                            parts = [tag]
                            if nd.name:
                                parts.append(nd.name)
                            if src_sub or dst_sub:
                                parts.append(f"({src_sub or '?'} - {dst_sub or '?'})")
                            self._add_edge(src_a, "--", dst_a, " ".join(parts))
                elif len(nd.rel_targets) >= 2:
                    # N-ary connect (...)
                    resolved = [self._resolve_endpoint(t, nd.parent) for t in nd.rel_targets]
                    valid = [(a, s) for a, s in resolved if a]
                    if valid:
                        hub_a = self.alias_map.get(id(nd))
                        if hub_a:
                            for a, s in valid:
                                self._add_edge(hub_a, "--", a, s)
                        else:
                            for i in range(len(valid) - 1):
                                self._add_edge(valid[i][0], "--", valid[i + 1][0], f"<<{nd.kind}>> {nd.name}".strip())

            # Allocations
            if nd.kind == "allocation" and nd.rel_sources and nd.rel_targets:
                src_a, src_sub = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                dst_a, dst_sub = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if src_a and dst_a:
                    self._add_edge(src_a, "..>", dst_a, f"<<allocate>> {nd.name}".strip())

            # Bindings
            if nd.kind == "bind" and nd.rel_sources and nd.rel_targets:
                src_a, src_sub = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                dst_a, dst_sub = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if src_a and dst_a:
                    ep = f" ({src_sub} = {dst_sub})" if (src_sub or dst_sub) else ""
                    self._add_edge(src_a, "..", dst_a, f"<<bind>>{ep}")

            # Dependencies
            if nd.kind == "dependency":
                for s in nd.rel_sources:
                    src_a, _ = self._resolve_endpoint(s, nd.parent)
                    for t in nd.rel_targets:
                        dst_a, _ = self._resolve_endpoint(t, nd.parent)
                        if src_a and dst_a:
                            lbl = f"<<dependency>> {nd.name}".strip()
                            self._add_edge(src_a, "..>", dst_a, lbl)

            # Flows / Succession flows / Messages
            if nd.kind in ("flow", "succession flow", "message") and nd.rel_sources and nd.rel_targets:
                src_a, src_sub = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                dst_a, dst_sub = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if src_a and dst_a:
                    tag = "<<message>>" if nd.kind == "message" else "<<flow>>"
                    parts = [tag]
                    if nd.name:
                        parts.append(nd.name)
                    if nd.rel_item:
                        parts.append(f"of {nd.rel_item}")
                    self._add_edge(src_a, "-->", dst_a, " ".join(parts))

            # Transitions
            if nd.kind == "transition" and nd.rel_sources and nd.rel_targets:
                src_a, _ = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                dst_a, _ = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if src_a and dst_a:
                    parts = []
                    if nd.name:
                        parts.append(f"{nd.name}:")
                    if nd.trigger:
                        parts.append(nd.trigger)
                    if nd.via:
                        parts.append(f"via {nd.via}")
                    if nd.guard:
                        parts.append(f"[{nd.guard}]")
                    if nd.effect:
                        parts.append(f"/ {nd.effect}")
                    self._add_edge(src_a, "-->", dst_a, " ".join(parts))

            # Successions (`first A then B`, `then B`)
            if nd.kind == "succession" and nd.rel_sources and nd.rel_targets:
                src_a, _ = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                dst_a, _ = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if src_a and dst_a:
                    self._add_edge(src_a, "..>", dst_a, "<<then>>")

            # Satisfy / Verify
            if nd.kind in ("satisfy", "verify") and nd.rel_targets:
                tag = "<<satisfy>>" if nd.kind == "satisfy" else "<<verify>>"
                dst_a, _ = self._resolve_endpoint(nd.rel_targets[0], nd.parent)
                if nd.rel_sources:
                    src_a, _ = self._resolve_endpoint(nd.rel_sources[0], nd.parent)
                else:
                    owner_ent, _ = self._nearest_diagram_entity(nd.parent)
                    src_a = self.alias_map.get(id(owner_ent)) if owner_ent else None
                if src_a and dst_a:
                    self._add_edge(src_a, "..>", dst_a, tag)

            # Standalone comments -> PlantUML notes
            if nd.kind == "comment" and nd.text.strip():
                self.counter += 1
                note_alias = f"note_{self.counter}"
                note_text = sanitize_label(nd.text, 160)
                t_ids: List[int] = []
                for tgt in nd.rel_targets:
                    hit, _ = self.ws.resolve(tgt, nd.parent)
                    if hit is not None:
                        ent, _ = self._nearest_diagram_entity(hit)
                        if ent is not None and id(ent) in self.alias_map:
                            t_ids.append(id(ent))
                self.notes.append((note_alias, note_text, t_ids))

    def emit(self) -> str:
        self._compute_promotions()
        lines: List[str] = [PUML_HEADER.rstrip()]
        lines.append(f'title "{sanitize_label(self.ws.name, 90)}"')
        lines.append("")

        # Emit packages and top-level promoted nodes
        body_lines: List[str] = []
        for root in self.ws.file_roots:
            self._emit_container(root, "", body_lines)

        # Emit promoted nested nodes outside packages so Graphviz clusters stay clean
        nested_lines: List[str] = []
        self._emit_nested_promoted(nested_lines)

        if not body_lines and not nested_lines:
            # Ensure diagram is never completely empty (e.g. ImportTest / RootPackageTest edge cases)
            lines.append(f'class "{sanitize_label(self.ws.name, 72)}" as empty_1 <<model>>')
        else:
            lines.extend(body_lines)
            if nested_lines:
                lines.append("")
                lines.extend(nested_lines)

        # Collect edges and notes
        self._collect_edges_and_notes()

        # Emit notes
        if self.notes:
            lines.append("")
            for na, nt, t_ids in self.notes:
                lines.append(f'note "{nt}" as {na}')
                for tid in t_ids:
                    ta = self.alias_map.get(tid)
                    if ta:
                        self._add_edge(na, "..", ta)

        # Emit edges
        if self.edges:
            lines.append("")
            lines.extend(self.edges)

        lines.append("")
        lines.append("@enduml")
        lines.append("")
        return "\n".join(lines)


# ---------------------------------------------------------------------------
# Discovery & Grouping
# ---------------------------------------------------------------------------

def discover_workspaces(
    examples_root: Path,
    output_root: Path,
    ws_filter: Optional[str] = None,
) -> List[Workspace]:
    workspaces: List[Workspace] = []
    excluded_diagrams = (examples_root / "diagrams").resolve()
    resolved_output = output_root.resolve()
    needle = ws_filter.lower() if ws_filter else None
    for dirpath, dirnames, filenames in sorted(os.walk(examples_root)):
        cur = Path(dirpath).resolve()
        dirnames[:] = sorted(
            d
            for d in dirnames
            if (cur / d).resolve() not in (excluded_diagrams, resolved_output)
        )
        sysmls = sorted(Path(dirpath) / f for f in filenames if f.endswith(".sysml"))
        if not sysmls:
            continue
        rel_dir = Path(dirpath).relative_to(examples_root)
        if rel_dir == Path("Simple Tests"):
            for sf in sysmls:
                ws_name = sf.stem
                rel_out = rel_dir / sf.stem
                ws = Workspace(ws_name, rel_out, [sf])
                if not needle or needle in str(rel_out).lower() or needle in ws_name.lower():
                    workspaces.append(ws)
        else:
            if len(sysmls) == 1:
                stem = sysmls[0].stem
                ws_name = stem
                rel_out = rel_dir / stem
            else:
                folder_name = rel_dir.name
                ws_name = folder_name
                rel_out = rel_dir / folder_name
            ws = Workspace(ws_name, rel_out, sysmls)
            if not needle or needle in str(rel_out).lower() or needle in ws_name.lower():
                workspaces.append(ws)
    return workspaces


def render_batch(puml_files: List[Path], plantuml_jar: Path) -> Tuple[int, str]:
    cmd = [
        "java", "-Xmx1g", "-Djava.awt.headless=true",
        "-DPLANTUML_LIMIT_SIZE=32768",
        "-jar", str(plantuml_jar),
        "-tsvg",
        "-charset", "UTF-8",
    ] + [str(p) for p in puml_files]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=180)
    return proc.returncode, (proc.stderr or "") + (proc.stdout or "")


def write_readme(workspaces: List[Workspace], output_root: Path) -> None:
    lines = [
        "# SysML v2 Example Diagrams",
        "",
        "Generated PlantUML (`.puml`) and SVG (`.svg`) diagrams from `sysml/src/examples/`.",
        "",
        "- **Simple Tests/**: each `.sysml` file is converted as an isolated workspace.",
        "- **All other leaf folders**: all `.sysml` files in the folder are loaded into a single shared workspace so cross-file imports, typing, specializations, redefinitions, flows, messages, interfaces, and connections resolve across files.",
        "",
        "To regenerate:",
        "",
        "```bash",
        "python3 tools/omg-diagram-audit/generate_reference.py --write-puml --render-svg",
        "```",
        "",
    ]

    example_ws = [w for w in workspaces if w.rel_out_path.parts[0] != "Simple Tests"]
    simple_ws = [w for w in workspaces if w.rel_out_path.parts[0] == "Simple Tests"]

    def make_table(ws_list: List[Workspace]) -> List[str]:
        rows = [
            "| Workspace / Model | Source `.sysml` Files | PUML | SVG |",
            "| --- | --- | --- | --- |",
        ]
        for w in ws_list:
            puml_rel = f"{w.rel_out_path}.puml"
            svg_rel = f"{w.rel_out_path}.svg"
            puml_url = urllib.parse.quote(puml_rel)
            svg_url = urllib.parse.quote(svg_rel)
            src_names = ", ".join(f"`{f.name}`" for f in w.sysml_files)
            rows.append(f"| {w.rel_out_path.parent / w.name if len(w.rel_out_path.parts) > 1 else w.name} | {src_names} | [.puml]({puml_url}) | [.svg]({svg_url}) |")
        return rows

    lines.append(f"## Example Workspaces ({len(example_ws)} diagrams, {sum(len(w.sysml_files) for w in example_ws)} files)")
    lines.append("")
    lines.extend(make_table(example_ws))
    lines.append("")
    lines.append(f"## Simple Tests ({len(simple_ws)} diagrams, {sum(len(w.sysml_files) for w in simple_ws)} files)")
    lines.append("")
    lines.extend(make_table(simple_ws))
    lines.append("")

    (output_root / "README.md").write_text("\n".join(lines), encoding="utf-8")


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Generate SysML v2 reference JSON manifest (and optional PlantUML/SVG) from OMG examples."
    )
    parser.add_argument(
        "--examples-dir",
        type=Path,
        default=DEFAULT_EXAMPLES_ROOT,
        help="Path to sysml/src/examples (or SysML-v2-Release repo root).",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=DEFAULT_OUTPUT_ROOT,
        help="Directory for optional .puml/.svg outputs.",
    )
    parser.add_argument(
        "--json-manifest",
        type=Path,
        default=None,
        help="Write structured JSON manifest to this path.",
    )
    parser.add_argument(
        "--write-puml",
        action="store_true",
        help="Write .puml files under --output-dir.",
    )
    parser.add_argument(
        "--render-svg",
        action="store_true",
        help="Render PlantUML .svg files using Java + --plantuml-jar (implies --write-puml).",
    )
    parser.add_argument(
        "--plantuml-jar",
        type=Path,
        default=DEFAULT_PLANTUML_JAR,
        help="Path to plantuml.jar (used only with --render-svg).",
    )
    parser.add_argument(
        "--workspace",
        type=str,
        default=None,
        help="Optional case-insensitive substring filter on workspace id/name.",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    examples_root: Path = args.examples_dir
    if (examples_root / "sysml" / "src" / "examples").is_dir():
        examples_root = examples_root / "sysml" / "src" / "examples"
    if not examples_root.is_dir():
        print(f"ERROR: examples directory not found: {examples_root}", file=sys.stderr)
        return 2

    output_root: Path = args.output_dir
    write_puml = args.write_puml or args.render_svg
    workspaces = discover_workspaces(examples_root, output_root, args.workspace)
    total_files = sum(len(w.sysml_files) for w in workspaces)
    print(f"Discovered {len(workspaces)} workspaces covering {total_files} .sysml files.")

    if write_puml:
        output_root.mkdir(parents=True, exist_ok=True)
    puml_paths: List[Path] = []
    manifest_workspaces: List[Dict[str, object]] = []
    all_warnings: List[str] = []

    for ws in workspaces:
        ws.parse_all()
        all_warnings.extend(ws.warnings)
        emitter = PlantUMLEmitter(ws)
        puml_text = emitter.emit()
        if write_puml:
            out_puml = output_root / f"{ws.rel_out_path}.puml"
            out_puml.parent.mkdir(parents=True, exist_ok=True)
            out_puml.write_text(puml_text, encoding="utf-8")
            puml_paths.append(out_puml)
        if args.json_manifest is not None:
            manifest_workspaces.append(
                {
                    "id": ws.rel_out_path.as_posix(),
                    "name": ws.name,
                    "sysml_files": [
                        f.relative_to(examples_root).as_posix() for f in ws.sysml_files
                    ],
                    "nodes": emitter.manifest_nodes,
                    "edges": emitter.manifest_edges,
                    "warnings": list(ws.warnings),
                }
            )

    if args.json_manifest is not None:
        args.json_manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest = {
            "schema_version": 1,
            "examples_commit": detect_git_commit(examples_root),
            "workspaces": manifest_workspaces,
        }
        args.json_manifest.write_text(
            json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        print(f"Wrote JSON manifest to {args.json_manifest} ({len(manifest_workspaces)} workspaces).")

    print(f"Processed {len(workspaces)} workspaces. Parse warnings: {len(all_warnings)}")
    for w in all_warnings[:20]:
        print("  WARN:", w)
    if len(all_warnings) > 20:
        print(f"  ... ({len(all_warnings) - 20} more warnings)")

    failures = 0
    if args.render_svg:
        batch_size = 8
        batches = [puml_paths[i : i + batch_size] for i in range(0, len(puml_paths), batch_size)]
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
            futs = [ex.submit(render_batch, b, args.plantuml_jar) for b in batches]
            for idx, fut in enumerate(concurrent.futures.as_completed(futs), 1):
                rc, output = fut.result()
                if rc != 0:
                    failures += 1
                    print(f"Batch {idx}/{len(batches)} failed (rc={rc}):\n{output[:500]}")
                else:
                    print(f"Batch {idx}/{len(batches)} rendered OK.")
        write_readme(workspaces, output_root)
        print(f"Wrote README.md. Total batch failures: {failures}")

    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

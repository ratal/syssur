#!/usr/bin/env python3
"""Generate executable, production-specific textual conformance cases.

The SysML and KerML BNF grammars are expanded with a deterministic shortest
derivation.  Cases are then executable by the Rust test harness; unsupported
lexical-only productions are reported separately rather than counted as parser
evidence.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from dataclasses import dataclass
from pathlib import Path

try:
    from generate_production_coverage import SOURCES, parse_source
except ModuleNotFoundError:
    from .generate_production_coverage import SOURCES, parse_source

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RELEASE_DIR = REPO_ROOT / "SysML-v2-Release"
DEFAULT_OUTPUT = Path(__file__).with_name("textual_production_cases.json")


@dataclass(frozen=True)
class Token:
    kind: str
    value: str = ""


def lex(expression: str) -> list[Token]:
    tokens: list[Token] = []
    index = 0
    while index < len(expression):
        char = expression[index]
        if char.isspace():
            index += 1
        elif char in "'\"":
            quote = char
            end = index + 1
            escaped = False
            while end < len(expression):
                if escaped:
                    escaped = False
                elif expression[end] == "\\":
                    escaped = True
                elif expression[end] == quote:
                    end += 1
                    break
                end += 1
            raw = expression[index:end]
            tokens.append(Token("literal", raw[1:-1]))
            index = end
        elif char.isalpha() or char == "_":
            end = index + 1
            while end < len(expression) and (
                expression[end].isalnum() or expression[end] in "_"
            ):
                end += 1
            tokens.append(Token("symbol", expression[index:end]))
            index = end
        elif expression.startswith(("+=", "?="), index):
            tokens.append(Token("assign", expression[index : index + 2]))
            index += 2
        elif char in "()[]|?*+{}":
            tokens.append(Token("syntax", char))
            index += 1
        elif char == "=":
            tokens.append(Token("assign", char))
            index += 1
        else:
            index += 1
    return tokens


class ExpressionParser:
    def __init__(self, expression: str):
        self.tokens = lex(expression)
        self.position = 0

    def peek(self, value: str | None = None) -> bool:
        if self.position >= len(self.tokens):
            return False
        token = self.tokens[self.position]
        if value is None:
            return True
        if token.value != value:
            return False
        return value not in {"|", "?", "*", "+", "(", ")", "[", "]", "{", "}"} or (
            token.kind == "syntax"
        )

    def take(self, expected: str | None = None) -> Token:
        if self.position >= len(self.tokens):
            raise ValueError(f"unexpected end while parsing; expected {expected}")
        token = self.tokens[self.position]
        if expected is not None and token.value != expected:
            raise ValueError(f"expected {expected}, found {token.value}")
        self.position += 1
        return token

    def sequence(self, closing: str | None = None) -> tuple:
        items: list[object] = []
        while self.position < len(self.tokens):
            if closing and self.peek(closing):
                break
            if self.peek("|"):
                break
            items.append(self.atom())
        return ("sequence", tuple(items))

    def atom(self) -> tuple:
        token = self.take()
        if token.kind == "literal":
            node: tuple = ("literal", token.value)
        elif token.kind == "symbol":
            if self.position < len(self.tokens) and self.tokens[
                self.position
            ].kind == "assign":
                self.take()
                node = ("sequence", ())
            else:
                node = ("symbol", token.value)
        elif token.value == "(":
            choices = self.choices(")")
            node = choices
        elif token.value == "[":
            choices = self.choices("]")
            node = ("crossref", choices)
        elif token.value == "{":
            depth = 1
            while self.position < len(self.tokens) and depth:
                action = self.take()
                if action.value == "{":
                    depth += 1
                elif action.value == "}":
                    depth -= 1
            node = ("sequence", ())
        elif token.kind == "assign":
            node = ("sequence", ())
        else:
            raise ValueError(f"unexpected token {token}")

        if self.peek("?") or self.peek("*") or self.peek("+"):
            suffix = self.take().value
            node = ("repeat", suffix, node)
        return node

    def choices(self, closing: str) -> tuple:
        choices: list[object] = [self.sequence(closing)]
        while self.peek("|"):
            self.take("|")
            choices.append(self.sequence(closing))
        self.take(closing)
        return choices[0] if len(choices) == 1 else ("choice", tuple(choices))

    def parse(self) -> tuple:
        choices: list[object] = [self.sequence()]
        while self.peek("|"):
            self.take("|")
            choices.append(self.sequence())
        if self.position != len(self.tokens):
            raise ValueError(f"trailing tokens at {self.tokens[self.position:]}")
        return choices[0] if len(choices) == 1 else ("choice", tuple(choices))


LEXICAL = {
    "LINE_TERMINATOR": "\n",
    "LINE_TEXT": "line text",
    "WHITE_SPACE": " ",
    "SINGLE_LINE_NOTE": "// note\n",
    "MULTILINE_NOTE": "//* note */",
    "REGULAR_COMMENT": "/* note */",
    "COMMENT_TEXT": "note",
    "COMMENT_LINE_TEXT": "note",
    "NAME": "GeneratedName",
    "BASIC_NAME": "GeneratedName",
    "UNRESTRICTED_NAME": "'quoted name'",
    "SINGLE_QUOTE": "'",
    "BASIC_INITIAL_CHARACTER": "N",
    "BASIC_NAME_CHARACTER": "n",
    "ALPHABETIC_CHARACTER": "N",
    "DECIMAL_DIGIT": "1",
    "NAME_CHARACTER": "n",
    "ESCAPE_SEQUENCE": "\\n",
    "DECIMAL_VALUE": "1",
    "EXPONENTIAL_VALUE": "1e2",
    "STRING_VALUE": '"text"',
    "STRING_CHARACTER": "t",
    "QualifiedName": "Generated",
    "ActionBody": ";",
    "Identification": "Generated",
    "FeatureIdentification": "Generated",
    # The SysML grammar imports this symbol from the KerML grammar, while the
    # production inventories are expanded independently.
    "MetadataFeature": "@ Generated;",
}

COMPACT_PRODUCTIONS = {
    "BASIC_NAME",
    "UNRESTRICTED_NAME",
    "DECIMAL_VALUE",
    "EXPONENTIAL_VALUE",
    "RealValue",
    "STRING_VALUE",
    "SINGLE_LINE_NOTE",
    "MULTILINE_NOTE",
    "REGULAR_COMMENT",
}

TERMINAL_ALTERNATIVE_SAMPLES = {
    ("COMMENT_LINE_TEXT", 0): "line text",
    ("LINE_TEXT", 0): "line text",
    ("SINGLE_QUOTE", 0): "'",
    ("STRING_CHARACTER", 0): "t",
}

EXPLICIT_CASE_SOURCES = {
    (
        "sysml-textual",
        "AllocationDefinition",
        1,
    ): "allocation def Generated;\n",
    (
        "sysml-textual",
        "ForVariableDeclaration",
        1,
    ): "action def X { for value in values { } }\n",
    ("sysml-textual", "MetadataBody", 1): "@Generated;\n",
    ("sysml-textual", "MetadataBody", 2): "@Generated { }\n",
    (
        "sysml-textual",
        "MetadataBodyUsage",
        1,
    ): "@Generated { redefines Other; }\n",
    (
        "sysml-textual",
        "MetadataBodyUsageMember",
        1,
    ): "@Generated { redefines Other; }\n",
    ("sysml-textual", "MetadataUsage", 1): "@Generated;\n",
    (
        "sysml-textual",
        "MetadataUsageDeclaration",
        1,
    ): "@Named : Generated;\n",
    (
        "kerml-textual",
        "NonFeatureChainPrimaryArgument",
        1,
    ): "public import Generated [ Generated [ 0 ] ];\n",
    (
        "kerml-textual",
        "NonFeatureChainPrimaryArgumentValue",
        1,
    ): "public import Generated [ Generated [ 0 ] ];\n",
    (
        "kerml-textual",
        "OwnedExpressionReferenceMember",
        1,
    ): "public import Generated [ Generated ];\n",
    (
        "sysml-textual",
        "IfNodeParameterMember",
        1,
    ): "action def X { if condition { } else if alternate { } }\n",
}


def symbols(node: tuple) -> set[str]:
    kind = node[0]
    if kind == "symbol":
        return {node[1]}
    if kind == "literal":
        return set()
    if kind == "sequence" or kind == "choice":
        result: set[str] = set()
        for child in node[1]:
            result |= symbols(child)
        return result
    if kind == "repeat":
        return symbols(node[2])
    if kind == "crossref":
        return symbols(node[1])
    raise ValueError(f"unknown node {node}")


class Grammar:
    def __init__(self, inventory: dict):
        self.productions = {
            production["name"]: [
                ExpressionParser(alternative["expression"]).parse()
                for alternative in production["alternatives"]
            ]
            for production in inventory["productions"]
        }
        self.metadata = {
            production["name"]: production for production in inventory["productions"]
        }
        self.cost_cache: dict[str, int] = {}
        self.best_cache: dict[str, tuple] = {}
        self.path_cache: dict[str, list[tuple[str, int]] | None] = {}
        for symbol, alternatives in self.productions.items():
            self.cost_cache[symbol] = 10_000
        for _ in range(100):
            changed = False
            for symbol, alternatives in self.productions.items():
                value = min(self.cost(alternative) for alternative in alternatives)
                if value < self.cost_cache[symbol]:
                    self.cost_cache[symbol] = value
                    changed = True
            if not changed:
                break

    def render(
        self,
        node: tuple,
        force: dict[str, int] | None = None,
        active: tuple[str, ...] = (),
        compact: bool = False,
    ) -> str:
        kind = node[0]
        if kind == "literal":
            return node[1]
        if kind == "sequence":
            return self.join(node[1], force, active, compact)
        if kind == "choice":
            choices = node[1]
            selected = next(
                (
                    index
                    for index, child in enumerate(choices)
                    if force and force.keys() & symbols(child)
                ),
                None,
            )
            return self.render(
                choices[
                    selected
                    if selected is not None
                    else self.cheapest_choice(choices)
                ],
                force,
                active,
                compact,
            )
        if kind == "repeat":
            # Keep one occurrence when it carries a required forced branch.
            forced_below = bool(force and force.keys() & symbols(node[2]))
            return (
                self.render(node[2], force, active, compact)
                if node[1] == "+" or forced_below
                else ""
            )
        if kind == "crossref":
            return "Generated"
        if kind == "symbol":
            symbol = node[1]
            if force and symbol in force and symbol not in active:
                remaining = dict(force)
                selected = remaining.pop(symbol)
                return self.render_alternative(symbol, selected, remaining, active)
            if symbol in active and symbol in self.productions:
                nonrecursive = [
                    index
                    for index, alternative in enumerate(self.productions[symbol])
                    if not symbols(alternative) & set(active)
                ]
                if nonrecursive:
                    selected = min(
                        nonrecursive,
                        key=lambda index: self.cost(self.productions[symbol][index]),
                    )
                    return self.render_alternative(symbol, selected, force, active)
            if symbol in LEXICAL:
                return LEXICAL[symbol]
            if symbol in active:
                return "Generated"
            return self.render_production(symbol, force, active)
        raise ValueError(f"unknown node {node}")

    def join(
        self,
        children: tuple,
        force: dict[str, int] | None,
        active: tuple[str, ...],
        compact: bool = False,
    ) -> str:
        pieces = [
            self.render(child, force, active, compact)
            for child in children
            if child[0] != "symbol" or child[1] not in {"ownedRelationship"}
        ]
        separator = "" if compact else " "
        return separator.join(piece for piece in pieces if piece).strip()

    def cost(self, node: tuple, active: tuple[str, ...] = ()) -> int:
        kind = node[0]
        if kind == "literal":
            return max(1, len(node[1]))
        if kind == "sequence":
            return sum(self.cost(child, active) for child in node[1]) + 2
        if kind == "choice":
            return min(self.cost(child, active) for child in node[1])
        if kind == "repeat":
            return self.cost(node[2], active) if node[1] == "+" else 1
        if kind == "crossref":
            return 8
        if kind == "symbol":
            symbol = node[1]
            if symbol in LEXICAL:
                return len(LEXICAL[symbol]) + 1
            if symbol in self.cost_cache:
                return self.cost_cache[symbol]
            if symbol not in self.productions:
                return 8
            return 10_000
        raise ValueError(f"unknown node {node}")

    def cheapest_choice(self, choices: tuple) -> int:
        return min(range(len(choices)), key=lambda index: self.cost(choices[index]))

    def render_production(
        self,
        symbol: str,
        force: dict[str, int] | None,
        active: tuple[str, ...],
    ) -> str:
        if symbol not in self.productions:
            return "Generated"
        if symbol in self.best_cache:
            index, _ = self.best_cache[symbol]
        else:
            index = min(
                range(len(self.productions[symbol])),
                key=lambda item: self.cost(self.productions[symbol][item], active),
            )
            self.best_cache[symbol] = (index, self.productions[symbol][index])
        return self.render_alternative(symbol, index, force, active)

    def render_alternative(
        self,
        symbol: str,
        index: int,
        force: dict[str, int] | None,
        active: tuple[str, ...],
    ) -> str:
        sample = TERMINAL_ALTERNATIVE_SAMPLES.get((symbol, index))
        if sample is not None:
            return sample
        return self.render(
            self.productions[symbol][index],
            force=force,
            active=active + (symbol,),
            compact=symbol in COMPACT_PRODUCTIONS,
        )

    def containing_alternatives(self, target: str) -> list[tuple[str, int]]:
        found = []
        for production, alternatives in self.productions.items():
            for index, node in enumerate(alternatives):
                if target in symbols(node):
                    found.append((production, index))
        return found

    def context_path(self, target: str) -> list[tuple[str, int]] | None:
        if target in self.path_cache:
            return self.path_cache[target]
        queue: list[tuple[str, list[tuple[str, int]]]] = [(target, [])]
        visited = {target}
        while queue:
            current, path = queue.pop(0)
            if current == "RootNamespace":
                self.path_cache[target] = path
                return path
            for parent, index in self.containing_alternatives(current):
                if parent not in visited:
                    visited.add(parent)
                    queue.append((parent, [(parent, index), *path]))
        self.path_cache[target] = None
        return None

    def render_case(self, production: str, alternative_index: int) -> str | None:
        if production == "RootNamespace":
            return self.render_alternative(production, alternative_index, None, ())
        path = self.context_path(production)
        if path is None:
            return None
        forced = {production: alternative_index, **dict(path)}
        root_index = forced.pop("RootNamespace")
        return self.render_alternative(
            "RootNamespace", root_index, forced, ()
        )


def case_id(grammar: str, production: str, alternative: int, expression: str) -> str:
    raw = "\0".join((grammar, production, str(alternative), expression)).encode()
    return f"P2C-{hashlib.sha256(raw).hexdigest()[:20].upper()}"


def generate(release_dir: Path) -> dict:
    cases = []
    unreachable = []
    for source in SOURCES[:2]:
        inventory = parse_source(source, release_dir)
        grammar = Grammar(inventory)
        for production in inventory["productions"]:
            for alternative in production["alternatives"]:
                text = EXPLICIT_CASE_SOURCES.get(
                    (source["id"], production["name"], alternative["index"])
                )
                if text is None:
                    text = grammar.render_case(
                        production["name"], alternative["index"] - 1
                    )
                entry = {
                    "id": case_id(
                        source["id"],
                        production["name"],
                        alternative["index"],
                        alternative["expression"],
                    ),
                    "requirement_id": alternative["id"],
                    "grammar": source["id"],
                    "production": production["name"],
                    "alternative": alternative["index"],
                    "expression": alternative["expression"],
                }
                if text is None:
                    entry["unsupported_reason"] = (
                        "lexical-only production has no derivation path from "
                        "RootNamespace"
                    )
                    unreachable.append(entry)
                else:
                    entry["source"] = text.strip() + "\n"
                    cases.append(entry)
    return {
        "schema_version": 1,
        "scope": (
            "Deterministic shortest BNF derivations for production-specific "
            "parser, AST, formatter, and canonical-model tests."
        ),
        "case_count": len(cases),
        "unsupported_count": len(unreachable),
        "cases": cases,
        "unsupported": unreachable,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=str(DEFAULT_RELEASE_DIR),
        type=Path,
    )
    parser.add_argument("--output", default=str(DEFAULT_OUTPUT), type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()

    content = json.dumps(generate(args.release_dir), indent=2, ensure_ascii=False) + "\n"
    if args.check:
        if not args.output.is_file() or args.output.read_text(encoding="utf-8") != content:
            raise SystemExit("textual production cases are out of date")
        return 0
    args.output.write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

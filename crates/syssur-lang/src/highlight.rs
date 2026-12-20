//! AST-aware SysML v2 syntax highlighter built over `sysmlv2-syntax`.
//!
//! Lexes every token via `sysmlv2_syntax::lexer::tokenize` and overlays semantic roles
//! extracted from the parsed `SourceUnit` AST (`sysmlv2_syntax::visit::Visit`). Because
//! SysML v2 uses contextual keywords (words like `part`, `port`, or `state` can also serve
//! as user element names), AST-recorded identifier spans take precedence over keyword
//! classification, with a contextual lexical fallback when mid-edit syntax prevents parsing.

use std::collections::HashMap;
use sysmlv2_syntax::ast::{
    DefKind, FeatureSpecialization, Identification, Member, MemberKind, Package, QualifiedName,
    SourceUnit, TargetRef, Usage, UsageDetail, UsageKind,
};
use sysmlv2_syntax::lexer::tokenize;
use sysmlv2_syntax::parser::parse_source;
use sysmlv2_syntax::token::{Token, TokenKind};
use sysmlv2_syntax::visit::{self, Visit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Keyword,
    Modifier,
    TypeName,
    ElementName,
    Namespace,
    Metadata,
    String,
    UnrestrictedName,
    Number,
    DocComment,
    Comment,
    Operator,
    Punctuation,
    Error,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: HighlightKind,
}

/// Modifier keywords separated from structural keywords for distinct visual emphasis.
const MODIFIERS: &[&str] = &[
    "abstract",
    "all",
    "composite",
    "const",
    "constant",
    "default",
    "derived",
    "end",
    "in",
    "individual",
    "inout",
    "library",
    "nonunique",
    "ordered",
    "out",
    "parallel",
    "portion",
    "private",
    "protected",
    "public",
    "readonly",
    "ref",
    "return",
    "standard",
    "var",
    "variant",
    "variation",
];

/// Full SysML v2 & KerML keyword vocabulary (sorted ascending for `binary_search`).
const KEYWORDS: &[&str] = &[
    "about",
    "abstract",
    "accept",
    "action",
    "actor",
    "after",
    "alias",
    "all",
    "allocate",
    "allocation",
    "analysis",
    "and",
    "as",
    "assert",
    "assign",
    "assoc",
    "assume",
    "assumption",
    "at",
    "attribute",
    "behavior",
    "bind",
    "binding",
    "bool",
    "by",
    "calc",
    "case",
    "chains",
    "class",
    "classifier",
    "comment",
    "composite",
    "concern",
    "conjugate",
    "conjugates",
    "conjugation",
    "connect",
    "connection",
    "connector",
    "const",
    "constant",
    "constraint",
    "crosses",
    "datatype",
    "decide",
    "def",
    "default",
    "defined",
    "dependency",
    "derived",
    "differences",
    "disjoining",
    "disjoint",
    "do",
    "doc",
    "effect",
    "else",
    "end",
    "entry",
    "enum",
    "event",
    "exhibit",
    "exit",
    "expose",
    "expr",
    "false",
    "feature",
    "featured",
    "featuring",
    "filter",
    "first",
    "flow",
    "for",
    "fork",
    "frame",
    "from",
    "function",
    "guard",
    "hastype",
    "if",
    "implies",
    "import",
    "in",
    "include",
    "individual",
    "inout",
    "interaction",
    "interface",
    "intersects",
    "inv",
    "inverse",
    "inverting",
    "istype",
    "item",
    "join",
    "language",
    "library",
    "locale",
    "loop",
    "member",
    "merge",
    "message",
    "meta",
    "metaclass",
    "metadata",
    "multiplicity",
    "namespace",
    "new",
    "nonunique",
    "not",
    "null",
    "objective",
    "occurrence",
    "of",
    "or",
    "ordered",
    "out",
    "package",
    "parallel",
    "part",
    "perform",
    "port",
    "portion",
    "predicate",
    "private",
    "protected",
    "public",
    "readonly",
    "redefines",
    "redefinition",
    "ref",
    "references",
    "render",
    "rendering",
    "rep",
    "require",
    "requirement",
    "return",
    "satisfy",
    "send",
    "snapshot",
    "specialization",
    "specializes",
    "stakeholder",
    "standard",
    "state",
    "step",
    "struct",
    "subclassifier",
    "subject",
    "subset",
    "subsets",
    "subtype",
    "succession",
    "terminate",
    "then",
    "timeslice",
    "to",
    "transition",
    "trigger",
    "true",
    "type",
    "typed",
    "typing",
    "unions",
    "until",
    "use",
    "var",
    "variant",
    "variation",
    "verification",
    "verify",
    "via",
    "view",
    "viewpoint",
    "when",
    "while",
    "xor",
];

struct AstRoles {
    span_kinds: HashMap<(u32, u32), HighlightKind>,
    doc_ranges: Vec<(u32, u32)>,
    in_enum: bool,
}

impl AstRoles {
    fn new() -> Self {
        Self {
            span_kinds: HashMap::new(),
            doc_ranges: Vec::new(),
            in_enum: false,
        }
    }

    fn record_id(&mut self, id: &Identification, kind: HighlightKind) {
        for n in id.short_name.iter().chain(id.name.iter()) {
            self.span_kinds.insert((n.span.start, n.span.end), kind);
        }
    }

    fn record_qn(&mut self, qn: &QualifiedName, leaf_kind: HighlightKind) {
        let len = qn.segments.len();
        for (idx, seg) in qn.segments.iter().enumerate() {
            let kind = if idx + 1 < len {
                HighlightKind::Namespace
            } else {
                leaf_kind
            };
            self.span_kinds.insert((seg.span.start, seg.span.end), kind);
        }
    }

    fn record_target(&mut self, target: &TargetRef, leaf_kind: HighlightKind) {
        if let TargetRef::Name(qn) = target {
            self.record_qn(qn, leaf_kind);
        }
    }

    fn is_inside_doc(&self, start: u32, end: u32) -> bool {
        self.doc_ranges
            .iter()
            .any(|&(ds, de)| start >= ds && end <= de)
    }
}

impl<'a> Visit<'a> for AstRoles {
    fn visit_qualified_name(&mut self, qn: &'a QualifiedName) {
        let len = qn.segments.len();
        for (idx, seg) in qn.segments.iter().enumerate() {
            let kind = if idx + 1 < len {
                HighlightKind::Namespace
            } else {
                HighlightKind::ElementName
            };
            self.span_kinds
                .entry((seg.span.start, seg.span.end))
                .or_insert(kind);
        }
    }

    fn visit_member(&mut self, m: &'a Member) {
        match &m.kind {
            MemberKind::Alias(a) => self.record_id(&a.id, HighlightKind::ElementName),
            MemberKind::Dependency(d) => self.record_id(&d.id, HighlightKind::ElementName),
            MemberKind::Comment(c) => {
                self.record_id(&c.id, HighlightKind::ElementName);
                for qn in &c.about {
                    self.visit_qualified_name(qn);
                }
            }
            MemberKind::Doc(d) => {
                self.record_id(&d.id, HighlightKind::ElementName);
                self.doc_ranges.push((m.span.start, m.span.end));
            }
            MemberKind::TextualRep(r) => self.record_id(&r.id, HighlightKind::ElementName),
            MemberKind::MultiplicityDecl(md) => self.record_id(&md.id, HighlightKind::ElementName),
            MemberKind::Relationship(r) => self.record_id(&r.id, HighlightKind::ElementName),
            _ => {}
        }
        visit::walk_member(self, m);
    }

    fn visit_package(&mut self, p: &'a Package) {
        self.record_id(&p.id, HighlightKind::Namespace);
        for meta in &p.metadata {
            self.record_qn(meta, HighlightKind::Metadata);
        }
        let prev = std::mem::replace(&mut self.in_enum, false);
        visit::walk_package(self, p);
        self.in_enum = prev;
    }

    fn visit_import(&mut self, i: &'a sysmlv2_syntax::ast::Import) {
        if i.is_namespace || i.is_recursive {
            for seg in &i.target.segments {
                self.span_kinds
                    .insert((seg.span.start, seg.span.end), HighlightKind::Namespace);
            }
        } else {
            self.record_qn(&i.target, HighlightKind::TypeName);
        }
        visit::walk_import(self, i);
    }

    fn visit_definition(&mut self, d: &'a sysmlv2_syntax::ast::Definition) {
        for meta in &d.prefix.metadata {
            self.record_qn(meta, HighlightKind::Metadata);
        }
        self.record_id(&d.id, HighlightKind::TypeName);
        for t in d
            .specializes
            .iter()
            .chain(&d.conjugates)
            .chain(&d.disjoint_from)
            .chain(&d.unions)
            .chain(&d.intersects)
        {
            self.record_target(t, HighlightKind::TypeName);
        }
        let prev = std::mem::replace(&mut self.in_enum, d.kind == DefKind::Enum);
        visit::walk_definition(self, d);
        self.in_enum = prev;
    }

    fn visit_feature_declaration(&mut self, d: &'a sysmlv2_syntax::ast::FeatureDeclaration) {
        for n in d.id.short_name.iter().chain(d.id.name.iter()) {
            self.span_kinds
                .entry((n.span.start, n.span.end))
                .or_insert(HighlightKind::ElementName);
        }
        for s in &d.specializations {
            if let FeatureSpecialization::TypedBy(types) = s {
                for t in types {
                    self.record_target(&t.target, HighlightKind::TypeName);
                }
            }
        }
        visit::walk_feature_declaration(self, d);
    }

    fn visit_connector_end(&mut self, e: &'a sysmlv2_syntax::ast::ConnectorEnd) {
        if let Some(n) = &e.name {
            self.span_kinds
                .insert((n.span.start, n.span.end), HighlightKind::ElementName);
        }
        visit::walk_connector_end(self, e);
    }

    fn visit_payload(&mut self, p: &'a sysmlv2_syntax::ast::PayloadPart) {
        self.record_id(&p.id, HighlightKind::ElementName);
        for s in &p.specializations {
            if let FeatureSpecialization::TypedBy(types) = s {
                for t in types {
                    self.record_target(&t.target, HighlightKind::TypeName);
                }
            }
        }
        visit::walk_payload(self, p);
    }

    fn visit_usage(&mut self, u: &'a Usage) {
        for meta in &u.prefix.metadata {
            self.record_qn(meta, HighlightKind::Metadata);
        }
        let id_kind = if self.in_enum && matches!(u.kind, UsageKind::Default | UsageKind::Enum) {
            HighlightKind::Number
        } else if u.kind == UsageKind::Metadata {
            HighlightKind::Metadata
        } else {
            HighlightKind::ElementName
        };
        self.record_id(&u.declaration.id, id_kind);
        let type_leaf_kind =
            if u.kind == UsageKind::Metadata || matches!(u.detail, UsageDetail::Metadata { .. }) {
                HighlightKind::Metadata
            } else {
                HighlightKind::TypeName
            };
        for s in &u.declaration.specializations {
            if let FeatureSpecialization::TypedBy(types) = s {
                for t in types {
                    self.record_target(&t.target, type_leaf_kind);
                }
            }
        }
        let prev = std::mem::replace(&mut self.in_enum, false);
        visit::walk_usage(self, u);
        self.in_enum = prev;
    }
}

fn collect_ast_roles(unit: &SourceUnit) -> AstRoles {
    let mut roles = AstRoles::new();
    roles.visit_unit(unit);
    roles
}

fn classify_ident(
    tokens: &[Token],
    idx: usize,
    tok: &Token,
    source: &str,
    roles: &AstRoles,
) -> HighlightKind {
    if let Some(&ast_kind) = roles.span_kinds.get(&(tok.span.start, tok.span.end)) {
        return ast_kind;
    }

    let prev_sig = tokens[..idx].iter().rev().find(|t| !t.kind.is_trivia());
    let next_sig = tokens
        .get(idx + 1..)
        .and_then(|rest| rest.iter().find(|t| !t.kind.is_trivia()));

    if matches!(
        prev_sig.map(|t| t.kind),
        Some(TokenKind::At | TokenKind::AtAt | TokenKind::Hash)
    ) {
        return HighlightKind::Metadata;
    }
    if matches!(next_sig.map(|t| t.kind), Some(TokenKind::ColonColon)) {
        return HighlightKind::Namespace;
    }

    let word = tok.text(source);
    if MODIFIERS.binary_search(&word).is_ok() {
        HighlightKind::Modifier
    } else if KEYWORDS.binary_search(&word).is_ok() {
        HighlightKind::Keyword
    } else if prev_sig.is_some_and(|t| {
        matches!(
            t.kind,
            TokenKind::Colon | TokenKind::ColonGt | TokenKind::ColonColon
        )
    }) {
        HighlightKind::TypeName
    } else {
        HighlightKind::Plain
    }
}

fn push_merged(out: &mut Vec<HighlightSpan>, start: usize, end: usize, kind: HighlightKind) {
    if start >= end {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.end == start && last.kind == kind {
            last.end = end;
            return;
        }
    }
    out.push(HighlightSpan { start, end, kind });
}

/// Produces contiguous, non-overlapping highlight spans covering `[0..source.len()]`.
pub fn highlight_sysml(source: &str) -> Vec<HighlightSpan> {
    if source.is_empty() {
        return Vec::new();
    }

    let (tokens, _) = tokenize(source);
    let parsed = parse_source(source);
    let roles = collect_ast_roles(&parsed.unit);

    let mut out = Vec::with_capacity(tokens.len());
    let mut cursor = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        if tok.kind == TokenKind::Eof {
            break;
        }
        let start = (tok.span.start as usize).min(source.len());
        let end = (tok.span.end as usize).min(source.len());
        if start < cursor || start >= end {
            continue;
        }
        if start > cursor {
            push_merged(&mut out, cursor, start, HighlightKind::Plain);
        }

        let kind = match tok.kind {
            TokenKind::Ident => classify_ident(&tokens, idx, tok, source, &roles),
            TokenKind::UnrestrictedName => roles
                .span_kinds
                .get(&(tok.span.start, tok.span.end))
                .copied()
                .unwrap_or(HighlightKind::UnrestrictedName),
            TokenKind::String => HighlightKind::String,
            TokenKind::Decimal | TokenKind::Exp => HighlightKind::Number,
            TokenKind::Dot
                if idx > 0
                    && tokens[idx - 1].kind == TokenKind::Decimal
                    && tokens[idx - 1].span.end == tok.span.start
                    && tokens.get(idx + 1).is_some_and(|next| {
                        matches!(next.kind, TokenKind::Decimal | TokenKind::Exp)
                            && tok.span.end == next.span.start
                    }) =>
            {
                HighlightKind::Number
            }
            TokenKind::RegularComment => {
                if roles.is_inside_doc(tok.span.start, tok.span.end) {
                    HighlightKind::DocComment
                } else {
                    HighlightKind::Comment
                }
            }
            TokenKind::LineNote | TokenKind::BlockNote => HighlightKind::Comment,
            TokenKind::Whitespace => HighlightKind::Plain,
            TokenKind::Semi
            | TokenKind::Comma
            | TokenKind::Dot
            | TokenKind::LParen
            | TokenKind::RParen
            | TokenKind::LBracket
            | TokenKind::RBracket
            | TokenKind::LBrace
            | TokenKind::RBrace => HighlightKind::Punctuation,
            TokenKind::Error => HighlightKind::Error,
            TokenKind::Eof => HighlightKind::Plain,
            _ => HighlightKind::Operator,
        };

        push_merged(&mut out, start, end, kind);
        cursor = end;
    }

    if cursor < source.len() {
        push_merged(&mut out, cursor, source.len(), HighlightKind::Plain);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_for_substrings(source: &str, needles: &[&str]) -> Vec<(&'static str, HighlightKind)> {
        let spans = highlight_sysml(source);
        needles
            .iter()
            .map(|&needle| {
                let start = source
                    .find(needle)
                    .unwrap_or_else(|| panic!("missing needle `{needle}`"));
                let end = start + needle.len();
                let kind = spans
                    .iter()
                    .find(|s| s.start <= start && s.end >= end)
                    .map(|s| s.kind)
                    .unwrap_or(HighlightKind::Plain);
                (
                    Box::leak(needle.to_string().into_boxed_str()) as &'static str,
                    kind,
                )
            })
            .collect()
    }

    #[test]
    fn covers_entire_buffer_contiguously() {
        let src = "package Demo {\n    doc /* Vehicle doc */\n    // line note\n    part def Vehicle;\n}\n";
        let spans = highlight_sysml(src);
        assert_eq!(spans.first().unwrap().start, 0);
        assert_eq!(spans.last().unwrap().end, src.len());
        for w in spans.windows(2) {
            assert_eq!(w[0].end, w[1].start);
            assert_ne!(w[0].kind, w[1].kind);
        }
    }

    #[test]
    fn distinguishes_contextual_keywords_from_user_names() {
        let src = "package P {\n    part def Step;\n    part step : Step;\n}\n";
        let spans = highlight_sysml(src);
        let step_usage_pos = src.rfind("step :").unwrap();
        let step_usage_kind = spans
            .iter()
            .find(|s| s.start <= step_usage_pos && s.end >= step_usage_pos + 4)
            .unwrap()
            .kind;
        assert_eq!(step_usage_kind, HighlightKind::ElementName);

        assert_eq!(
            kinds_for_substrings(src, &["package"])[0].1,
            HighlightKind::Keyword
        );
        let type_pos = src.find(": Step").unwrap() + 2;
        let type_kind = spans
            .iter()
            .find(|s| s.start <= type_pos && s.end >= type_pos + 4)
            .unwrap()
            .kind;
        assert_eq!(type_kind, HighlightKind::TypeName);
    }

    #[test]
    fn classifies_doc_comments_strings_numbers_metadata_and_unrestricted_names() {
        let src = r#"package 'Test Model' {
    doc /* Main spec */
    // quick note
    metadata def Risk;
    part def Sensor {
        @Risk { level = 3; label = "high"; }
        attribute mass :> ISQ::mass = 1.5e2;
    }
}
"#;
        let spans = highlight_sysml(src);
        let find_kind = |needle: &str| {
            let start = src.find(needle).unwrap();
            spans
                .iter()
                .find(|s| s.start <= start && s.end >= start + needle.len())
                .unwrap()
                .kind
        };
        assert_eq!(find_kind("'Test Model'"), HighlightKind::Namespace);
        assert_eq!(find_kind("/* Main spec */"), HighlightKind::DocComment);
        assert_eq!(find_kind("// quick note"), HighlightKind::Comment);
        assert_eq!(find_kind("Risk"), HighlightKind::TypeName);
        assert_eq!(find_kind("1.5e2"), HighlightKind::Number);
        assert_eq!(find_kind("\"high\""), HighlightKind::String);
        assert_eq!(find_kind(":>"), HighlightKind::Operator);
    }

    #[test]
    fn handles_incomplete_syntax_gracefully() {
        let src = "package Broken {\n    part def Motor\n    part m : ";
        let spans = highlight_sysml(src);
        assert_eq!(spans.first().unwrap().start, 0);
        assert_eq!(spans.last().unwrap().end, src.len());
        let def_pos = src.find("def").unwrap();
        let def_kind = spans
            .iter()
            .find(|s| s.start <= def_pos && s.end >= def_pos + 3)
            .unwrap()
            .kind;
        assert_eq!(def_kind, HighlightKind::Keyword);
    }

    #[test]
    fn highlights_kebnf_behavioral_and_requirement_keywords() {
        assert!(KEYWORDS.windows(2).all(|w| w[0] < w[1]));
        let src = "assumption effect guard trigger";
        for kw in ["assumption", "effect", "guard", "trigger"] {
            assert_eq!(
                kinds_for_substrings(src, &[kw])[0].1,
                HighlightKind::Keyword
            );
        }
    }
}

use crate::stdlib_catalog::{parse_library_symbols, stdlib_catalog, stdlib_source, LibrarySymbol};
use std::sync::OnceLock;
use sysmlv2_syntax::lexer::tokenize;
use sysmlv2_syntax::token::{Token, TokenKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CompletionContext {
    Suppressed,
    NamespaceMember(String),
    FeatureMember(Vec<String>),
    TypeOrSpecialization,
    Metadata,
    Import,
    General,
}

pub(super) fn cached_stdlib_symbols() -> &'static [(String, Vec<LibrarySymbol>)] {
    static CACHE: OnceLock<Vec<(String, Vec<LibrarySymbol>)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        stdlib_catalog()
            .iter()
            .map(|entry| {
                let src = stdlib_source(&entry.rel_path).unwrap_or_else(|| {
                    panic!(
                        "embedded standard-library source is missing: {}",
                        entry.rel_path
                    )
                });
                let syms = parse_library_symbols(&entry.rel_path, src, entry.category);
                (entry.package_name.clone(), syms)
            })
            .collect()
    })
}

pub(super) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn cursor_in_comment_or_string(tokens: &[Token], source: &str, cursor: usize) -> bool {
    if tokens.iter().any(|tok| {
        matches!(
            tok.kind,
            TokenKind::String
                | TokenKind::LineNote
                | TokenKind::BlockNote
                | TokenKind::RegularComment
        ) && cursor > tok.span.start as usize
            && cursor <= tok.span.end as usize
    }) {
        return true;
    }

    // Handle unclosed string literals (`"...`) or block comments (`/* ...`) mid-edit.
    let bytes = &source.as_bytes()[..cursor.min(source.len())];
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
        } else if in_block_comment {
            if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if in_string {
            if b == b'\\' {
                i += 2;
            } else if b == b'"' {
                in_string = false;
                i += 1;
            } else {
                i += 1;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            in_line_comment = true;
            i += 2;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block_comment = true;
            i += 2;
        } else if b == b'"' {
            in_string = true;
            i += 1;
        } else {
            i += 1;
        }
    }
    in_string || in_line_comment || in_block_comment
}

fn collect_colon_chain(sig_tokens: &[&Token], source: &str) -> Option<String> {
    if !sig_tokens
        .last()
        .is_some_and(|t| t.kind == TokenKind::ColonColon)
    {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    let mut idx = sig_tokens.len().saturating_sub(2);
    while let Some(tok) = sig_tokens.get(idx) {
        if matches!(tok.kind, TokenKind::Ident | TokenKind::UnrestrictedName) {
            parts.push(tok.text(source).trim_matches('\''));
        } else {
            break;
        }
        if idx >= 2 && sig_tokens[idx - 1].kind == TokenKind::ColonColon {
            idx -= 2;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        parts.reverse();
        Some(parts.join("::"))
    }
}

fn collect_dot_chain(sig_tokens: &[&Token], source: &str) -> Option<Vec<String>> {
    if !sig_tokens.last().is_some_and(|t| t.kind == TokenKind::Dot) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut idx = sig_tokens.len().saturating_sub(2);
    while let Some(tok) = sig_tokens.get(idx) {
        if matches!(tok.kind, TokenKind::Ident | TokenKind::UnrestrictedName) {
            parts.push(tok.text(source).trim_matches('\'').to_string());
        } else {
            break;
        }
        if idx >= 2 && sig_tokens[idx - 1].kind == TokenKind::Dot {
            idx -= 2;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        parts.reverse();
        Some(parts)
    }
}

pub(super) fn detect_context(
    source: &str,
    replace_start: usize,
    cursor: usize,
) -> CompletionContext {
    let (tokens, _) = tokenize(source);
    if cursor_in_comment_or_string(&tokens, source, cursor) {
        return CompletionContext::Suppressed;
    }

    let sig_before: Vec<&Token> = tokens
        .iter()
        .filter(|t| {
            t.kind != TokenKind::Eof
                && !t.kind.is_trivia()
                && (t.span.end as usize) <= replace_start
        })
        .collect();

    if let Some(ns) = collect_colon_chain(&sig_before, source) {
        return CompletionContext::NamespaceMember(ns);
    }
    if let Some(chain) = collect_dot_chain(&sig_before, source) {
        return CompletionContext::FeatureMember(chain);
    }

    let last = sig_before.last().copied();
    let prev = sig_before
        .len()
        .checked_sub(2)
        .and_then(|i| sig_before.get(i).copied());

    if let Some(t) = last {
        match t.kind {
            TokenKind::At | TokenKind::AtAt | TokenKind::Hash => {
                return CompletionContext::Metadata;
            }
            TokenKind::Colon
            | TokenKind::ColonGt
            | TokenKind::ColonGtGt
            | TokenKind::ColonColonGt => {
                return CompletionContext::TypeOrSpecialization;
            }
            TokenKind::Ident => {
                let word = t.text(source);
                if matches!(word, "specializes" | "subsets" | "redefines" | "conjugates")
                    || (word == "by" && prev.is_some_and(|p| p.is_kw(source, "defined")))
                {
                    return CompletionContext::TypeOrSpecialization;
                }
                if word == "import"
                    || (word == "all" && prev.is_some_and(|p| p.is_kw(source, "import")))
                {
                    return CompletionContext::Import;
                }
            }
            _ => {}
        }
    }

    CompletionContext::General
}

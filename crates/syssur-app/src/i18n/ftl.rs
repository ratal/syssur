//! Minimal, zero-extra-dependency Project Fluent (`.ftl`) parser & formatter
//! supporting messages, terms, multi-line continuations, `{ $var }` / `{ -term }`
//! placeables, `{ $var -> [key] ... *[default] ... }` selectors, and CLDR plurals.

use std::borrow::Cow;
use std::collections::BTreeMap;
#[cfg(test)]
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FtlError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for FtlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FTL line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for FtlError {}

#[derive(Clone, Debug, PartialEq)]
pub enum FluentValue<'a> {
    Str(Cow<'a, str>),
    Int(i64),
    Float(f64),
}

impl<'a> From<&'a str> for FluentValue<'a> {
    fn from(s: &'a str) -> Self {
        Self::Str(Cow::Borrowed(s))
    }
}

impl From<String> for FluentValue<'_> {
    fn from(s: String) -> Self {
        Self::Str(Cow::Owned(s))
    }
}

impl From<usize> for FluentValue<'_> {
    fn from(n: usize) -> Self {
        Self::Int(n as i64)
    }
}

impl From<i64> for FluentValue<'_> {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}

impl From<f64> for FluentValue<'_> {
    fn from(n: f64) -> Self {
        Self::Float(n)
    }
}

impl FluentValue<'_> {
    fn display_string(&self) -> String {
        match self {
            Self::Str(s) => s.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Float(v) => v.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SelectVariant {
    pub key: String,
    pub pattern: Vec<PatternPart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PatternPart {
    Literal(String),
    Var(String),
    TermRef(String),
    Select {
        selector: String,
        variants: Vec<SelectVariant>,
        default_idx: usize,
    },
}

#[derive(Clone, Debug)]
pub struct FtlBundle {
    pub(crate) locale: String,
    pub(crate) messages: BTreeMap<String, Vec<PatternPart>>,
    pub(crate) terms: BTreeMap<String, Vec<PatternPart>>,
}

impl FtlBundle {
    pub fn parse_str(bcp47: &str, src: &str) -> Result<Self, FtlError> {
        let mut bundle = Self {
            locale: bcp47.to_string(),
            messages: BTreeMap::new(),
            terms: BTreeMap::new(),
        };

        let lines: Vec<&str> = src.lines().collect();
        let mut i = 0usize;
        while i < lines.len() {
            let line_no = i + 1;
            let raw = lines[i];
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                i += 1;
                continue;
            }
            if raw.starts_with(char::is_whitespace) {
                return Err(FtlError {
                    line: line_no,
                    message: format!("unexpected leading indentation outside message: '{trimmed}'"),
                });
            }

            let Some((raw_id, first_rhs)) = raw.split_once('=') else {
                return Err(FtlError {
                    line: line_no,
                    message: format!("expected '=' in message definition: '{trimmed}'"),
                });
            };
            let id = raw_id.trim();
            if !is_valid_id(id) {
                return Err(FtlError {
                    line: line_no,
                    message: format!("invalid FTL identifier '{id}'"),
                });
            }

            let mut block_lines = Vec::new();
            let first_val = first_rhs.trim_start();
            if !first_val.is_empty() {
                block_lines.push(first_val);
            }
            let mut brace_depth = net_placeable_brace_delta(first_val);

            i += 1;
            while i < lines.len() {
                let next = lines[i];
                let next_trim = next.trim();
                let is_indented = next.starts_with(' ') || next.starts_with('\t');
                let inside_select = brace_depth > 0;
                if !is_indented && !inside_select && !next_trim.is_empty() {
                    break;
                }
                if next_trim.is_empty() && !inside_select {
                    // Blank line still ends block unless immediately followed by indented continuation
                    let has_indented_after = lines
                        .get(i + 1)
                        .is_some_and(|l| l.starts_with(' ') || l.starts_with('\t'));
                    if !has_indented_after {
                        break;
                    }
                }
                if !next_trim.starts_with('#') {
                    brace_depth = (brace_depth + net_placeable_brace_delta(next)).max(0);
                    block_lines.push(next);
                }
                i += 1;
            }

            let value_raw = join_continuation_lines(&block_lines);
            let parts = parse_pattern(&value_raw, line_no)?;

            if let Some(term_id) = id.strip_prefix('-') {
                if bundle.terms.contains_key(term_id) {
                    return Err(FtlError {
                        line: line_no,
                        message: format!("duplicate term '-{term_id}'"),
                    });
                }
                bundle.terms.insert(term_id.to_string(), parts);
            } else {
                if bundle.messages.contains_key(id) {
                    return Err(FtlError {
                        line: line_no,
                        message: format!("duplicate message '{id}'"),
                    });
                }
                bundle.messages.insert(id.to_string(), parts);
            }
        }

        Ok(bundle)
    }

    pub fn merge(&mut self, other: FtlBundle) -> Result<(), FtlError> {
        for (id, parts) in other.terms {
            if self.terms.contains_key(&id) {
                return Err(FtlError {
                    line: 0,
                    message: format!("duplicate term '-{id}' across files"),
                });
            }
            self.terms.insert(id, parts);
        }
        for (id, parts) in other.messages {
            if self.messages.contains_key(&id) {
                return Err(FtlError {
                    line: 0,
                    message: format!("duplicate message '{id}' across files"),
                });
            }
            self.messages.insert(id, parts);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn message_ids(&self) -> impl Iterator<Item = &str> {
        self.messages.keys().map(String::as_str)
    }

    #[cfg(test)]
    pub fn variables_in(&self, id: &str) -> BTreeSet<String> {
        let mut vars = BTreeSet::new();
        if let Some(parts) = self.messages.get(id) {
            collect_vars_from_parts(parts, &mut vars);
        }
        vars
    }

    pub fn format(&self, id: &str, args: &[(&str, FluentValue<'_>)]) -> Option<String> {
        self.format_with_mode(id, args, false)
    }

    pub(crate) fn format_pseudo(
        &self,
        id: &str,
        args: &[(&str, FluentValue<'_>)],
    ) -> Option<String> {
        let raw = self.format_with_mode(id, args, true)?;
        Some(format!("[!! {raw} !!]"))
    }

    fn format_with_mode(
        &self,
        id: &str,
        args: &[(&str, FluentValue<'_>)],
        pseudo_literals: bool,
    ) -> Option<String> {
        let parts = self.messages.get(id)?;
        let mut out = String::new();
        self.render_parts(parts, args, pseudo_literals, &mut out, 0);
        Some(out)
    }

    fn render_parts(
        &self,
        parts: &[PatternPart],
        args: &[(&str, FluentValue<'_>)],
        pseudo_literals: bool,
        out: &mut String,
        depth: usize,
    ) {
        if depth > 8 {
            return;
        }
        for part in parts {
            match part {
                PatternPart::Literal(lit) => {
                    if pseudo_literals {
                        out.push_str(&pseudo_transform_plain(lit));
                    } else {
                        out.push_str(lit);
                    }
                }
                PatternPart::Var(name) => {
                    if let Some((_, val)) = args.iter().find(|(k, _)| k == name) {
                        out.push_str(&val.display_string());
                    } else {
                        out.push('{');
                        out.push_str(" $");
                        out.push_str(name);
                        out.push_str(" }");
                    }
                }
                PatternPart::TermRef(term) => {
                    if let Some(term_parts) = self.terms.get(term) {
                        self.render_parts(term_parts, args, pseudo_literals, out, depth + 1);
                    } else {
                        out.push('{');
                        out.push_str(" -");
                        out.push_str(term);
                        out.push_str(" }");
                    }
                }
                PatternPart::Select {
                    selector,
                    variants,
                    default_idx,
                } => {
                    let chosen_idx = args
                        .iter()
                        .find(|(k, _)| k == selector)
                        .and_then(|(_, val)| pick_variant(&self.locale, variants, val))
                        .unwrap_or(*default_idx);
                    if let Some(variant) = variants.get(chosen_idx) {
                        self.render_parts(
                            &variant.pattern,
                            args,
                            pseudo_literals,
                            out,
                            depth + 1,
                        );
                    }
                }
            }
        }
    }
}

pub fn cldr_plural_category(bcp47: &str, n: i64) -> &'static str {
    let base = bcp47
        .split(['-', '_'])
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase();
    let abs_n = n.unsigned_abs();
    match base.as_str() {
        "fr" | "pt" => {
            if abs_n == 0 || abs_n == 1 {
                "one"
            } else {
                "other"
            }
        }
        "ja" | "zh" | "ko" => "other",
        _ => {
            if abs_n == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
}

/// Converts ASCII letters outside `{ ... }` placeables into accented pseudo-localized
/// characters (~30% padded with `[!! ... !!]`) to expose hardcoded strings and clipping.
pub fn pseudo_localize(input: &str) -> String {
    let mut out = String::from("[!! ");
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut brace_depth = 0usize;

    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        if ch == '{' {
            brace_depth += 1;
            out.push('{');
        } else if ch == '}' && brace_depth > 0 {
            brace_depth -= 1;
            out.push('}');
        } else if brace_depth > 0 {
            out.push(ch);
        } else {
            out.push(pseudo_char(ch));
        }
        i += ch_len;
    }

    out.push_str(" !!]");
    out
}

fn pseudo_transform_plain(input: &str) -> String {
    input.chars().map(pseudo_char).collect()
}

fn pseudo_char(ch: char) -> char {
    match ch {
        'a' => 'å',
        'b' => 'ƀ',
        'c' => 'ç',
        'd' => 'ð',
        'e' => 'ê',
        'f' => 'ƒ',
        'g' => 'ĝ',
        'h' => 'ĥ',
        'i' => 'î',
        'j' => 'ĵ',
        'k' => 'ķ',
        'l' => 'ł',
        'm' => 'ɱ',
        'n' => 'ñ',
        'o' => 'ö',
        'p' => 'þ',
        'q' => 'ǫ',
        'r' => 'ř',
        's' => 'š',
        't' => 'ţ',
        'u' => 'ü',
        'v' => 'ṽ',
        'w' => 'ŵ',
        'x' => 'ẋ',
        'y' => 'ÿ',
        'z' => 'ž',
        'A' => 'Å',
        'B' => 'Ɓ',
        'C' => 'Ç',
        'D' => 'Ð',
        'E' => 'Ê',
        'F' => 'Ƒ',
        'G' => 'Ĝ',
        'H' => 'Ĥ',
        'I' => 'Î',
        'J' => 'Ĵ',
        'K' => 'Ķ',
        'L' => 'Ł',
        'M' => 'M',
        'N' => 'Ñ',
        'O' => 'Ö',
        'P' => 'Þ',
        'Q' => 'Ǫ',
        'R' => 'Ř',
        'S' => 'Š',
        'T' => 'Ţ',
        'U' => 'Ü',
        'V' => 'Ṽ',
        'W' => 'Ŵ',
        'X' => 'Ẋ',
        'Y' => 'Ÿ',
        'Z' => 'Ž',
        other => other,
    }
}

fn pick_variant(
    locale: &str,
    variants: &[SelectVariant],
    val: &FluentValue<'_>,
) -> Option<usize> {
    match val {
        FluentValue::Str(s) => variants.iter().position(|v| v.key == s.as_ref()),
        FluentValue::Int(n) => {
            let exact = n.to_string();
            if let Some(pos) = variants.iter().position(|v| v.key == exact) {
                return Some(pos);
            }
            let cat = cldr_plural_category(locale, *n);
            variants.iter().position(|v| v.key == cat)
        }
        FluentValue::Float(f) => {
            let exact = f.to_string();
            if let Some(pos) = variants.iter().position(|v| v.key == exact) {
                return Some(pos);
            }
            let cat = if (f - 1.0).abs() < f64::EPSILON {
                "one"
            } else {
                "other"
            };
            variants.iter().position(|v| v.key == cat)
        }
    }
}

#[cfg(test)]
fn collect_vars_from_parts(parts: &[PatternPart], vars: &mut BTreeSet<String>) {
    for part in parts {
        match part {
            PatternPart::Literal(_) | PatternPart::TermRef(_) => {}
            PatternPart::Var(v) => {
                vars.insert(v.clone());
            }
            PatternPart::Select {
                selector,
                variants,
                ..
            } => {
                vars.insert(selector.clone());
                for v in variants {
                    collect_vars_from_parts(&v.pattern, vars);
                }
            }
        }
    }
}

fn is_valid_id(id: &str) -> bool {
    let bare = id.strip_prefix('-').unwrap_or(id);
    let mut chars = bare.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn net_placeable_brace_delta(s: &str) -> isize {
    let mut delta = 0isize;
    let mut in_quotes = false;
    let mut prev_escape = false;
    for b in s.bytes() {
        if prev_escape {
            prev_escape = false;
            continue;
        }
        if b == b'\\' && in_quotes {
            prev_escape = true;
            continue;
        }
        if b == b'"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes {
            if b == b'{' {
                delta += 1;
            } else if b == b'}' {
                delta -= 1;
            }
        }
    }
    delta
}

fn join_continuation_lines(lines: &[&str]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    if lines.len() == 1 {
        return lines[0].to_string();
    }
    let min_indent = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.bytes().take_while(|b| *b == b' ' || *b == b'\t').count())
        .min()
        .unwrap_or(0);

    let mut out = String::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if idx == 0 {
            out.push_str(line);
        } else if line.trim().is_empty() {
            // preserve blank lines as empty
        } else {
            let ws = line.bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
            let strip = min_indent.min(ws);
            out.push_str(&line[strip..]);
        }
    }
    out
}

fn parse_pattern(input: &str, line_no: usize) -> Result<Vec<PatternPart>, FtlError> {
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut i = 0usize;

    while i < input.len() {
        let ch = input[i..].chars().next().unwrap();
        if ch == '{' {
            if !lit.is_empty() {
                parts.push(PatternPart::Literal(std::mem::take(&mut lit)));
            }
            let (end_idx, expr) = read_balanced_braces(input, i).ok_or_else(|| FtlError {
                line: line_no,
                message: "unclosed '{' placeable".to_string(),
            })?;
            parts.push(parse_placeable(expr, line_no)?);
            i = end_idx + 1;
        } else {
            lit.push(ch);
            i += ch.len_utf8();
        }
    }

    if !lit.is_empty() {
        parts.push(PatternPart::Literal(lit));
    }
    Ok(parts)
}

fn read_balanced_braces(input: &str, open_idx: usize) -> Option<(usize, &str)> {
    let mut depth = 0usize;
    let mut in_quotes = false;
    let mut prev_escape = false;
    for (rel, ch) in input[open_idx..].char_indices() {
        if prev_escape {
            prev_escape = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            prev_escape = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        let abs = open_idx + rel;
                        return Some((abs, &input[open_idx + 1..abs]));
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn parse_placeable(expr: &str, line_no: usize) -> Result<PatternPart, FtlError> {
    let trimmed = expr.trim();
    if let Some((selector_part, variants_part)) = trimmed.split_once("->") {
        let selector_raw = selector_part.trim();
        let selector = selector_raw
            .strip_prefix('$')
            .filter(|s| !s.is_empty() && is_valid_id(s))
            .ok_or_else(|| FtlError {
                line: line_no,
                message: format!("invalid select expression selector '{selector_raw}'"),
            })?;
        let (variants, default_idx) = parse_select_variants(variants_part, line_no)?;
        return Ok(PatternPart::Select {
            selector: selector.to_string(),
            variants,
            default_idx,
        });
    }

    if let Some(var) = trimmed.strip_prefix('$') {
        if !is_valid_id(var) {
            return Err(FtlError {
                line: line_no,
                message: format!("invalid variable reference '${var}'"),
            });
        }
        return Ok(PatternPart::Var(var.to_string()));
    }

    if let Some(term) = trimmed.strip_prefix('-') {
        if !is_valid_id(term) {
            return Err(FtlError {
                line: line_no,
                message: format!("invalid term reference '-{term}'"),
            });
        }
        return Ok(PatternPart::TermRef(term.to_string()));
    }

    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        let unescaped = inner.replace("\\\"", "\"").replace("\\\\", "\\");
        return Ok(PatternPart::Literal(unescaped));
    }

    Err(FtlError {
        line: line_no,
        message: format!("unsupported placeable expression '{{ {trimmed} }}'"),
    })
}

fn parse_select_variants(
    raw: &str,
    line_no: usize,
) -> Result<(Vec<SelectVariant>, usize), FtlError> {
    let mut variants = Vec::new();
    let mut default_idx: Option<usize> = None;

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let (is_default, rest) = if let Some(r) = t.strip_prefix('*') {
            (true, r.trim_start())
        } else {
            (false, t)
        };
        let after_open = rest.strip_prefix('[').ok_or_else(|| FtlError {
            line: line_no,
            message: format!("expected '[key]' in select variant: '{t}'"),
        })?;
        let Some((key_raw, val_raw)) = after_open.split_once(']') else {
            return Err(FtlError {
                line: line_no,
                message: format!("unclosed '[' in select variant: '{t}'"),
            });
        };
        let key = key_raw.trim().to_string();
        let val_trimmed = val_raw.strip_prefix(' ').unwrap_or(val_raw);
        let pattern = parse_pattern(val_trimmed, line_no)?;
        if is_default {
            default_idx = Some(variants.len());
        }
        variants.push(SelectVariant { key, pattern });
    }

    if variants.is_empty() {
        return Err(FtlError {
            line: line_no,
            message: "select expression has no variants".to_string(),
        });
    }
    let def = default_idx.ok_or_else(|| FtlError {
        line: line_no,
        message: "select expression is missing '*[default]' variant".to_string(),
    })?;
    Ok((variants, def))
}

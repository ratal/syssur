/// Formats a SysML v2 identifier: bare when `[A-Za-z_][A-Za-z0-9_]*`,
/// single-quoted (`'Doorbell System'`) otherwise.
pub fn format_sysml_name(name: &str) -> String {
    let trimmed = name.trim().trim_matches('\'');
    let mut chars = trimmed.chars();
    let bare_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if bare_ok {
        trimmed.to_string()
    } else {
        format!("'{}'", trimmed.replace('\'', "\\'"))
    }
}

/// Formats a possibly dotted/qualified SysML path segment-by-segment so
/// `battery.powerOut` stays `battery.powerOut` rather than `'battery.powerOut'`.
pub fn format_sysml_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.contains("::") {
        trimmed
            .split("::")
            .map(format_sysml_path)
            .collect::<Vec<_>>()
            .join("::")
    } else if trimmed.contains('.') {
        trimmed
            .split('.')
            .map(format_sysml_name)
            .collect::<Vec<_>>()
            .join(".")
    } else {
        format_sysml_name(trimmed)
    }
}

pub(crate) fn escape_sysml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

pub(crate) fn format_endpoint(endpoint: &str) -> String {
    match endpoint {
        "start" => "start".to_string(),
        "done" => "done".to_string(),
        other => format_sysml_path(other),
    }
}

pub(crate) fn format_attribute_stmt(
    indent: &str,
    redefines: bool,
    name: &str,
    type_name: Option<&str>,
    value_expr: Option<&str>,
) -> String {
    let fname = format_sysml_name(name);
    let mut stmt = if redefines {
        format!("{indent}attribute redefines {fname}")
    } else {
        format!("{indent}attribute {fname}")
    };
    if let Some(ty) = type_name.map(str::trim).filter(|t| !t.is_empty()) {
        if ty.starts_with(":>") || ty.starts_with(":>>") {
            stmt.push(' ');
            stmt.push_str(ty);
        } else {
            stmt.push_str(" : ");
            stmt.push_str(ty);
        }
    }
    if let Some(val) = value_expr.map(str::trim).filter(|v| !v.is_empty()) {
        stmt.push_str(" = ");
        stmt.push_str(val);
    }
    stmt.push_str(";\n");
    stmt
}

/// Replaces whole SysML name tokens (both bare and single-quoted forms) with `new_name`.
pub(crate) fn replace_sysml_name_tokens(text: &str, old_name: &str, new_name: &str) -> String {
    let clean_old = old_name.trim().trim_matches('\'');
    let clean_new = new_name.trim().trim_matches('\'');
    if clean_old.is_empty() || clean_old == clean_new {
        return text.to_string();
    }
    let formatted_new = format_sysml_name(clean_new);
    let quoted_old = format!("'{clean_old}'");

    let bytes = text.as_bytes();
    let old_first = clean_old.as_bytes()[0];
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';

    let mut out = String::with_capacity(text.len());
    let mut chunk_start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && text[i..].starts_with(&quoted_old) {
            out.push_str(&text[chunk_start..i]);
            out.push_str(&formatted_new);
            i += quoted_old.len();
            chunk_start = i;
            continue;
        }
        if b == old_first && text[i..].starts_with(clean_old) {
            let prev_ok = i == 0 || !is_ident(bytes[i - 1]);
            let after_idx = i + clean_old.len();
            let next_ok = after_idx == bytes.len() || !is_ident(bytes[after_idx]);
            if prev_ok && next_ok {
                out.push_str(&text[chunk_start..i]);
                out.push_str(&formatted_new);
                i = after_idx;
                chunk_start = i;
                continue;
            }
        }
        i += if b < 0x80 {
            1
        } else {
            text[i..].chars().next().map_or(1, char::len_utf8)
        };
    }
    if chunk_start < text.len() {
        out.push_str(&text[chunk_start..]);
    }
    out
}

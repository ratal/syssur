//! Shared RFC 4180 CSV cell escaping for domain analysis reports.

/// Escapes a CSV cell according to RFC 4180 when it contains `,`, `"`, `\n`, or `\r`.
pub fn csv_escape(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_string()
    }
}

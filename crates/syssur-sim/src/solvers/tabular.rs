//! Pure-Rust CSV and Excel (`.xlsx` OOXML) table & sensor telemetry importer,
//! working identically on Native and `wasm32-unknown-unknown`.

use crate::fmi::zip_util::read_zip_entries;
use crate::fmi::TimeSeriesTable;
use crate::SimulationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabularDataset {
    pub source_name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl TabularDataset {
    /// Converts numeric columns into a `TimeSeriesTable` (using `time`/`t` column if present,
    /// otherwise synthetic 0.1s sample indices).
    pub fn to_time_series(&self, default_dt_s: f64) -> TimeSeriesTable {
        let mut ts = TimeSeriesTable::default();
        if self.headers.is_empty() {
            return ts;
        }
        let time_col = self.headers.iter().position(|h| {
            let l = h.trim().to_ascii_lowercase();
            l == "time" || l == "time_s" || l == "t" || l == "timestamp"
        });
        for (row_idx, row) in self.rows.iter().enumerate() {
            let t = time_col
                .and_then(|ci| row.get(ci))
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or_else(|| (row_idx as f64) * default_dt_s.max(1e-3));
            let mut vals = BTreeMap::new();
            for (ci, header) in self.headers.iter().enumerate() {
                if Some(ci) == time_col {
                    continue;
                }
                if let Some(num) = row.get(ci).and_then(|s| s.trim().parse::<f64>().ok()) {
                    vals.insert(header.clone(), num);
                }
            }
            if !vals.is_empty() {
                ts.record_row(t, &vals);
            }
        }
        ts
    }
}

/// Parses a comma- or semicolon-delimited CSV string into a `TabularDataset`.
pub fn parse_csv(source_name: &str, text: &str) -> TabularDataset {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(header_line) = lines.next() else {
        return TabularDataset {
            source_name: source_name.to_string(),
            ..Default::default()
        };
    };
    let delim = if header_line.contains(';') && !header_line.contains(',') {
        ';'
    } else {
        ','
    };
    let headers = split_csv_line(header_line, delim);
    let rows = lines.map(|l| split_csv_line(l, delim)).collect();
    TabularDataset {
        source_name: source_name.to_string(),
        headers,
        rows,
    }
}

fn split_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in line.chars() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == delim && !in_quotes {
            cols.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    cols.push(cur.trim().to_string());
    cols
}

/// Pure-Rust Excel `.xlsx` (OOXML ZIP + `sharedStrings.xml` + `sheet1.xml`) parser.
pub fn parse_xlsx(source_name: &str, bytes: &[u8]) -> Result<TabularDataset, SimulationError> {
    let entries = read_zip_entries(bytes).map_err(SimulationError::InvalidData)?;

    // 1. Parse optional sharedStrings.xml
    let mut shared_strings = Vec::new();
    if let Some(ss_bytes) = entries.get("xl/sharedStrings.xml") {
        let ss_xml = std::str::from_utf8(ss_bytes).map_err(|e| {
            SimulationError::InvalidData(format!("sharedStrings.xml UTF-8 error: {e}"))
        })?;
        let doc = roxmltree::Document::parse(ss_xml)
            .map_err(|e| SimulationError::InvalidData(format!("sharedStrings.xml: {e}")))?;
        for si in doc.descendants().filter(|n| n.tag_name().name() == "si") {
            let mut text = String::new();
            for t in si.descendants().filter(|n| n.tag_name().name() == "t") {
                if let Some(s) = t.text() {
                    text.push_str(s);
                }
            }
            shared_strings.push(text);
        }
    }

    // 2. Locate first worksheet (`xl/worksheets/sheet1.xml` or any `xl/worksheets/sheet*.xml`)
    let sheet_bytes = entries
        .get("xl/worksheets/sheet1.xml")
        .or_else(|| {
            entries
                .iter()
                .find(|(k, _)| k.starts_with("xl/worksheets/sheet") && k.ends_with(".xml"))
                .map(|(_, v)| v)
        })
        .ok_or_else(|| {
            SimulationError::InvalidData(
                "XLSX archive missing xl/worksheets/sheet1.xml".to_string(),
            )
        })?;
    let sheet_xml = std::str::from_utf8(sheet_bytes)
        .map_err(|e| SimulationError::InvalidData(format!("worksheet XML UTF-8 error: {e}")))?;
    let doc = roxmltree::Document::parse(sheet_xml)
        .map_err(|e| SimulationError::InvalidData(format!("worksheet XML: {e}")))?;

    let mut all_rows: Vec<Vec<String>> = Vec::new();
    for row_node in doc.descendants().filter(|n| n.tag_name().name() == "row") {
        let mut row_vals: Vec<String> = Vec::new();
        for cell in row_node.children().filter(|n| n.tag_name().name() == "c") {
            let col_idx = cell
                .attribute("r")
                .and_then(xlsx_col_index)
                .unwrap_or(row_vals.len());
            while row_vals.len() <= col_idx {
                row_vals.push(String::new());
            }
            let cell_type = cell.attribute("t").unwrap_or("");
            let val_text = if cell_type == "inlineStr" {
                cell.descendants()
                    .find(|n| n.tag_name().name() == "t")
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .to_string()
            } else {
                let raw = cell
                    .children()
                    .find(|n| n.tag_name().name() == "v")
                    .and_then(|n| n.text())
                    .unwrap_or("");
                if cell_type == "s" {
                    let index = raw.parse::<usize>().map_err(|e| {
                        SimulationError::InvalidData(format!(
                            "invalid shared-string index '{raw}': {e}"
                        ))
                    })?;
                    shared_strings.get(index).cloned().ok_or_else(|| {
                        SimulationError::InvalidData(format!(
                            "shared-string index {index} is out of range"
                        ))
                    })?
                } else {
                    raw.to_string()
                }
            };
            row_vals[col_idx] = val_text;
        }
        if !row_vals.is_empty() {
            all_rows.push(row_vals);
        }
    }

    let headers = if !all_rows.is_empty() {
        all_rows.remove(0)
    } else {
        Vec::new()
    };

    Ok(TabularDataset {
        source_name: source_name.to_string(),
        headers,
        rows: all_rows,
    })
}

fn xlsx_col_index(cell_ref: &str) -> Option<usize> {
    let mut idx = 0usize;
    let mut saw_alpha = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            saw_alpha = true;
            let digit = (b.to_ascii_uppercase() - b'A') as usize + 1;
            idx = idx * 26 + digit;
        } else {
            break;
        }
    }
    if saw_alpha && idx > 0 {
        Some(idx - 1)
    } else {
        None
    }
}

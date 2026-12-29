use crate::{CommandError, TextEdit};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Applies `edits` to `text`. All spans refer to the original `text`, in any order.
///
/// Fails without applying anything if a span is out of range, splits a UTF-8 character or
/// overlaps another span, because each of those would silently corrupt the source.
pub fn apply_text_edits<'a>(
    text: &str,
    edits: impl IntoIterator<Item = &'a TextEdit>,
) -> Result<String, CommandError> {
    let mut edits: Vec<&TextEdit> = edits.into_iter().collect();
    edits.sort_by_key(|edit| Reverse((edit.start, edit.end)));

    let mut out = text.to_string();
    let mut unedited_end = text.len();
    for edit in edits {
        let TextEdit {
            file, start, end, ..
        } = edit;
        if text.get(*start..*end).is_none() {
            return Err(CommandError::InvalidOperation(format!(
                "edit {start}..{end} is not a valid span of '{file}'"
            )));
        }
        if *end > unedited_end {
            return Err(CommandError::InvalidOperation(format!(
                "edit {start}..{end} overlaps another edit in '{file}'"
            )));
        }
        out.replace_range(*start..*end, &edit.replacement);
        unedited_end = *start;
    }
    Ok(out)
}

/// Applies edits across `files`, returning the new text of every created or changed file.
pub fn apply_workspace_edits(
    files: &BTreeMap<String, String>,
    edits: &[TextEdit],
) -> Result<BTreeMap<String, String>, CommandError> {
    let mut by_file: BTreeMap<&str, Vec<&TextEdit>> = BTreeMap::new();
    for edit in edits {
        by_file.entry(&edit.file).or_default().push(edit);
    }
    let mut changed = BTreeMap::new();
    for (file, file_edits) in by_file {
        let before = files.get(file);
        let after = apply_text_edits(before.map_or("", String::as_str), file_edits)?;
        if before != Some(&after) {
            changed.insert(file.to_string(), after);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(start: usize, end: usize, replacement: &str) -> TextEdit {
        TextEdit {
            file: "a.sysml".into(),
            start,
            end,
            replacement: replacement.into(),
        }
    }

    #[test]
    fn spans_refer_to_the_original_text_in_any_order() {
        let edits = [edit(0, 1, "long"), edit(4, 5, ""), edit(2, 2, "+")];
        assert_eq!(apply_text_edits("a-b-c", &edits).unwrap(), "long-+b-");
    }

    #[test]
    fn corrupting_spans_are_rejected() {
        for edits in [
            vec![edit(0, 99, "")],
            vec![edit(3, 2, "")],
            vec![edit(1, 2, "")],
            vec![edit(2, 5, "x"), edit(4, 6, "y")],
            vec![edit(2, 4, "x"), edit(2, 5, "y")],
        ] {
            assert!(apply_text_edits("é-abcd", &edits).is_err(), "{edits:?}");
        }
    }
}

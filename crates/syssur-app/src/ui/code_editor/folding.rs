use super::sticky_scroll::{line_byte_ranges, StickyScope};
use egui::TextBuffer;
use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct FoldKey {
    pub(super) header_line: usize,
    pub(super) open_line: usize,
    pub(super) depth: usize,
}

impl FoldKey {
    pub(super) fn from_scope(scope: &StickyScope) -> Self {
        Self {
            header_line: scope.header_line,
            open_line: scope.open_line,
            depth: scope.depth,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FoldControl {
    pub(super) display_line: usize,
    pub(super) key: FoldKey,
    pub(super) collapsed: bool,
}

#[derive(Clone, Debug)]
struct FoldSpan {
    key: FoldKey,
    source_start: usize,
    source_end: usize,
    marker: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SegmentKind {
    Visible,
    Folded(FoldKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectionSegment {
    display_start: usize,
    display_end: usize,
    source_start: usize,
    source_end: usize,
    kind: SegmentKind,
}

#[derive(Clone, Debug)]
pub(super) struct FoldedProjection {
    text: String,
    line_numbers: Vec<usize>,
    source_line_to_display: BTreeMap<usize, usize>,
    controls: Vec<FoldControl>,
    folds: Vec<FoldSpan>,
    segments: Vec<ProjectionSegment>,
}

impl FoldedProjection {
    pub(super) fn build(
        source: &str,
        scopes: &[StickyScope],
        folded_keys: &BTreeSet<FoldKey>,
    ) -> Self {
        let mut folds = Vec::new();
        for scope in scopes {
            let key = FoldKey::from_scope(scope);
            if !folded_keys.contains(&key) {
                continue;
            }
            let source_start = byte_to_char_idx(source, scope.header_byte_end);
            let source_end_byte = scope
                .close_byte
                .map(|close_byte| close_byte + 1)
                .unwrap_or(source.len());
            let source_end = byte_to_char_idx(source, source_end_byte);
            if source_end <= source_start {
                continue;
            }

            let marker = if scope.open_line > scope.header_line {
                if scope.close_byte.is_some() {
                    " { … }".to_string()
                } else {
                    " { …".to_string()
                }
            } else if scope.close_byte.is_some() {
                " … }".to_string()
            } else {
                " …".to_string()
            };
            folds.push(FoldSpan {
                key,
                source_start,
                source_end,
                marker,
            });
        }

        folds.sort_by(|a, b| {
            a.source_start
                .cmp(&b.source_start)
                .then_with(|| b.source_end.cmp(&a.source_end))
        });
        let mut effective_folds: Vec<FoldSpan> = Vec::new();
        for fold in folds {
            if effective_folds
                .last()
                .is_some_and(|parent| fold.source_end <= parent.source_end)
            {
                continue;
            }
            effective_folds.push(fold);
        }

        let mut projection = Self {
            text: String::new(),
            line_numbers: Vec::new(),
            source_line_to_display: BTreeMap::new(),
            controls: Vec::new(),
            folds: effective_folds,
            segments: Vec::new(),
        };
        projection.rebuild(source);
        projection.rebuild_controls(scopes);
        projection
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn line_numbers(&self) -> &[usize] {
        &self.line_numbers
    }

    pub(super) fn controls(&self) -> &[FoldControl] {
        &self.controls
    }

    pub(super) fn has_folds(&self) -> bool {
        !self.folds.is_empty()
    }

    pub(super) fn display_char_to_source_char(&self, display_char: usize) -> usize {
        self.display_boundary(display_char, false)
    }

    pub(super) fn source_char_to_display_char(&self, source_char: usize) -> usize {
        let mut display_end = 0;
        let mut source_end = 0;
        for segment in &self.segments {
            if source_char < segment.source_start {
                return display_end;
            }
            if source_char <= segment.source_end {
                let result = match segment.kind {
                    SegmentKind::Visible => {
                        segment.display_start + (source_char - segment.source_start)
                    }
                    SegmentKind::Folded(_) => {
                        if source_char == segment.source_end {
                            segment.display_end
                        } else {
                            segment.display_start
                        }
                    }
                };
                return result;
            }
            display_end = segment.display_end;
            source_end = segment.source_end;
        }
        if source_char > source_end {
            self.text.chars().count()
        } else {
            display_end
        }
    }

    pub(super) fn project_source_byte_ranges(
        &self,
        source: &str,
        source_start: usize,
        source_end: usize,
    ) -> Vec<Range<usize>> {
        let source_start = byte_to_char_idx(source, source_start);
        let source_end = byte_to_char_idx(source, source_end.max(source_start));
        let mut result = Vec::new();

        for segment in &self.segments {
            if segment.kind != SegmentKind::Visible {
                continue;
            }
            let start = source_start.max(segment.source_start);
            let end = source_end.min(segment.source_end);
            if start < end {
                let display_start = segment.display_start + (start - segment.source_start);
                let display_end = segment.display_start + (end - segment.source_start);
                result.push(
                    char_to_byte_idx(&self.text, display_start)
                        ..char_to_byte_idx(&self.text, display_end),
                );
            } else if source_start == source_end
                && segment.source_start <= source_start
                && source_start <= segment.source_end
            {
                let display = segment.display_start + (source_start - segment.source_start);
                let byte = char_to_byte_idx(&self.text, display);
                result.push(byte..byte);
                break;
            }
        }

        result
    }

    pub(super) fn remap_sticky_scopes(&self, scopes: &[StickyScope]) -> Vec<StickyScope> {
        scopes
            .iter()
            .filter_map(|scope| {
                let key = FoldKey::from_scope(scope);
                if let Some(control) = self
                    .controls
                    .iter()
                    .find(|control| control.key == key && control.collapsed)
                {
                    let mut projected = scope.clone();
                    projected.header_line = control.display_line;
                    projected.open_line = control.display_line;
                    projected.close_line = control.display_line;
                    return Some(projected);
                }

                let header_line = self
                    .source_line_to_display
                    .get(&scope.header_line)
                    .copied()?;
                let open_line = self.source_line_to_display.get(&scope.open_line).copied()?;
                let close_line = self
                    .source_line_to_display
                    .get(&scope.close_line)
                    .copied()?;
                let mut projected = scope.clone();
                projected.header_line = header_line;
                projected.open_line = open_line;
                projected.close_line = close_line;
                Some(projected)
            })
            .collect()
    }

    pub(super) fn apply_source_edit(
        &mut self,
        source: &str,
        source_start: usize,
        source_end: usize,
        inserted_chars: usize,
    ) {
        let old_len = source_end.saturating_sub(source_start);
        self.folds.retain_mut(|fold| {
            let before = if source_start == source_end {
                source_start < fold.source_start
            } else {
                source_end <= fold.source_start
            };
            let after = source_start >= fold.source_end;
            if before {
                fold.source_start = fold.source_start + inserted_chars - old_len;
                fold.source_end = fold.source_end + inserted_chars - old_len;
                true
            } else {
                after
            }
        });
        self.controls.clear();
        self.rebuild(source);
    }

    fn display_boundary(&self, display_char: usize, end_bias: bool) -> usize {
        let display_char = display_char.min(self.text.chars().count());
        for segment in &self.segments {
            if display_char > segment.display_end
                || display_char < segment.display_start
                || display_char == segment.display_end
                    && segment.display_end == segment.display_start
            {
                continue;
            }
            return match segment.kind {
                SegmentKind::Visible => {
                    segment.source_start + (display_char - segment.display_start)
                }
                SegmentKind::Folded(_) => {
                    if display_char == segment.display_start {
                        segment.source_start
                    } else if display_char == segment.display_end || end_bias {
                        segment.source_end
                    } else {
                        segment.source_start
                    }
                }
            };
        }
        self.segments
            .last()
            .map(|segment| segment.source_end)
            .unwrap_or(0)
    }

    fn display_range_to_source(&self, range: Range<usize>) -> Range<usize> {
        let start = self.display_boundary(range.start.min(range.end), false);
        let end = self.display_boundary(range.end.max(range.start), true);
        start..end
    }

    fn folded_keys_in_display_range(&self, range: Range<usize>) -> BTreeSet<FoldKey> {
        self.segments
            .iter()
            .filter_map(|segment| match segment.kind {
                SegmentKind::Folded(key)
                    if (range.start == range.end
                        && segment.display_start <= range.start
                        && range.start < segment.display_end)
                        || (range.start != range.end
                            && range.start < segment.display_end
                            && range.end > segment.display_start) =>
                {
                    Some(key)
                }
                _ => None,
            })
            .collect()
    }

    fn rebuild(&mut self, source: &str) {
        self.text.clear();
        self.segments.clear();

        let source_char_len = source.chars().count();
        let mut source_cursor = 0usize;
        for fold in self.folds.clone() {
            if fold.source_start < source_cursor
                || fold.source_start > source_char_len
                || fold.source_end > source_char_len
            {
                continue;
            }
            self.append_visible(source, source_cursor, fold.source_start);
            self.append_folded(fold.key, fold.source_start, fold.source_end, &fold.marker);
            source_cursor = fold.source_end;
        }
        self.append_visible(source, source_cursor, source_char_len);

        let source_line_starts =
            byte_offsets_to_char_indices(source, line_byte_ranges(source).iter().map(|v| v.0));
        self.line_numbers.clear();
        self.source_line_to_display.clear();
        let mut display_line = 1usize;
        let mut display_char = 0usize;
        let first_source_char = self.display_char_to_source_char(0);
        let first_line = source_line_at_char(&source_line_starts, first_source_char);
        self.line_numbers.push(first_line);
        self.source_line_to_display
            .entry(first_line)
            .or_insert(display_line);
        for ch in self.text.chars() {
            display_char += 1;
            if ch == '\n' {
                display_line += 1;
                let source_char = self.display_char_to_source_char(display_char);
                let source_line = source_line_at_char(&source_line_starts, source_char);
                self.line_numbers.push(source_line);
                self.source_line_to_display
                    .entry(source_line)
                    .or_insert(display_line);
            }
        }
    }

    fn rebuild_controls(&mut self, scopes: &[StickyScope]) {
        let active_keys: BTreeSet<FoldKey> = self.folds.iter().map(|fold| fold.key).collect();
        let mut controls = Vec::new();
        for scope in scopes {
            let key = FoldKey::from_scope(scope);
            let display_line = if let Some(control_line) = self.folded_key_display_line(key) {
                control_line
            } else {
                let Some(display_line) = self.source_line_to_display.get(&scope.header_line) else {
                    continue;
                };
                *display_line
            };
            controls.push(FoldControl {
                display_line,
                key,
                collapsed: active_keys.contains(&key),
            });
        }
        controls.sort_by_key(|control| (control.display_line, control.key.depth));
        controls.dedup_by_key(|control| control.display_line);
        self.controls = controls;
    }

    fn folded_key_display_line(&self, key: FoldKey) -> Option<usize> {
        let segment = self.segments.iter().find(
            |segment| matches!(segment.kind, SegmentKind::Folded(candidate) if candidate == key),
        )?;
        Some(
            self.text[..char_to_byte_idx(&self.text, segment.display_start)]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1,
        )
    }

    fn append_visible(&mut self, source: &str, source_start: usize, source_end: usize) {
        if source_start >= source_end {
            return;
        }
        let display_start = self.text.chars().count();
        let start_byte = char_to_byte_idx(source, source_start);
        let end_byte = char_to_byte_idx(source, source_end);
        self.text.push_str(&source[start_byte..end_byte]);
        self.segments.push(ProjectionSegment {
            display_start,
            display_end: self.text.chars().count(),
            source_start,
            source_end,
            kind: SegmentKind::Visible,
        });
    }

    fn append_folded(
        &mut self,
        key: FoldKey,
        source_start: usize,
        source_end: usize,
        marker: &str,
    ) {
        let display_start = self.text.chars().count();
        self.text.push_str(marker);
        self.segments.push(ProjectionSegment {
            display_start,
            display_end: self.text.chars().count(),
            source_start,
            source_end,
            kind: SegmentKind::Folded(key),
        });
    }

    fn remove_folds_for_display_range(&mut self, source: &str, range: Range<usize>) -> bool {
        let keys = self.folded_keys_in_display_range(range);
        if keys.is_empty() {
            return false;
        }
        self.folds.retain(|fold| !keys.contains(&fold.key));
        self.controls.clear();
        self.rebuild(source);
        true
    }
}

pub(super) struct FoldedTextBuffer<'a> {
    source: &'a mut String,
    projection: FoldedProjection,
    mutable: bool,
    source_changed: bool,
    expanded_on_edit: bool,
    edit_cursor_source: Option<usize>,
}

impl<'a> FoldedTextBuffer<'a> {
    pub(super) fn new(source: &'a mut String, projection: FoldedProjection, mutable: bool) -> Self {
        Self {
            source,
            projection,
            mutable,
            source_changed: false,
            expanded_on_edit: false,
            edit_cursor_source: None,
        }
    }

    pub(super) fn projection(&self) -> &FoldedProjection {
        &self.projection
    }

    pub(super) fn source_changed(&self) -> bool {
        self.source_changed
    }

    pub(super) fn expanded_on_edit(&self) -> bool {
        self.expanded_on_edit
    }

    pub(super) fn edit_cursor_source(&self) -> Option<usize> {
        self.edit_cursor_source
    }

    fn replace_display_range(&mut self, display_range: Range<usize>, replacement: &str) -> usize {
        if !self
            .projection
            .folded_keys_in_display_range(display_range.clone())
            .is_empty()
        {
            let source_cursor = self
                .projection
                .display_char_to_source_char(display_range.start.min(display_range.end));
            self.projection
                .remove_folds_for_display_range(self.source, display_range);
            self.expanded_on_edit = true;
            self.edit_cursor_source = Some(source_cursor);
            return 0;
        }

        let source_range = self.projection.display_range_to_source(display_range);
        let start_byte = char_to_byte_idx(self.source, source_range.start);
        let end_byte = char_to_byte_idx(self.source, source_range.end);
        self.source.replace_range(start_byte..end_byte, replacement);
        let inserted_chars = replacement.chars().count();
        self.projection.apply_source_edit(
            self.source,
            source_range.start,
            source_range.end,
            inserted_chars,
        );
        self.source_changed = true;
        self.edit_cursor_source = Some(source_range.start + inserted_chars);
        inserted_chars
    }
}

impl TextBuffer for FoldedTextBuffer<'_> {
    fn is_mutable(&self) -> bool {
        self.mutable
    }

    fn as_str(&self) -> &str {
        self.projection.text()
    }

    fn insert_text(&mut self, text: &str, char_index: egui::text::CharIndex) -> usize {
        if text.is_empty() || !self.mutable || self.expanded_on_edit {
            return 0;
        }
        let index: usize = char_index.into();
        self.replace_display_range(index..index, text)
    }

    fn delete_char_range(&mut self, char_range: Range<egui::text::CharIndex>) {
        if !self.mutable || self.expanded_on_edit {
            return;
        }
        let start: usize = char_range.start.into();
        let end: usize = char_range.end.into();
        if start == end {
            return;
        }
        self.replace_display_range(start.min(end)..start.max(end), "");
    }

    fn replace_with(&mut self, text: &str) {
        if !self.mutable || self.expanded_on_edit || self.projection.text() == text {
            return;
        }
        let old_chars: Vec<char> = self.projection.text().chars().collect();
        let new_chars: Vec<char> = text.chars().collect();
        let prefix = old_chars
            .iter()
            .zip(&new_chars)
            .take_while(|(old, new)| old == new)
            .count();
        let suffix = old_chars[prefix..]
            .iter()
            .rev()
            .zip(new_chars[prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        let old_end = old_chars.len().saturating_sub(suffix);
        let new_end = new_chars.len().saturating_sub(suffix);
        let replacement: String = new_chars[prefix..new_end].iter().collect();
        self.replace_display_range(prefix..old_end, &replacement);
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<FoldedTextBuffer<'static>>()
    }
}

fn byte_to_char_idx(source: &str, byte_idx: usize) -> usize {
    let mut clamped = byte_idx.min(source.len());
    while clamped > 0 && !source.is_char_boundary(clamped) {
        clamped -= 1;
    }
    source[..clamped].chars().count()
}

fn char_to_byte_idx(source: &str, char_idx: usize) -> usize {
    source
        .char_indices()
        .nth(char_idx)
        .map(|(byte, _)| byte)
        .unwrap_or(source.len())
}

fn byte_offsets_to_char_indices(
    source: &str,
    byte_offsets: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let mut chars = source.char_indices().peekable();
    let mut char_idx = 0usize;
    byte_offsets
        .map(|byte_offset| {
            while chars.peek().is_some_and(|(byte, _)| *byte < byte_offset) {
                chars.next();
                char_idx += 1;
            }
            char_idx
        })
        .collect()
}

fn source_line_at_char(line_starts: &[usize], char_idx: usize) -> usize {
    line_starts
        .partition_point(|start| *start <= char_idx)
        .max(1)
}

#[cfg(test)]
mod tests {
    use super::super::sticky_scroll::compute_sticky_scopes;
    use super::*;

    const SOURCE: &str = "\
package Demo {
    part def A {
        attribute x;
    }
}
part value;
";

    #[test]
    fn outer_fold_compacts_nested_lines_and_preserves_source_line_numbers() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);

        assert_eq!(projection.text(), "package Demo { … }\npart value;\n");
        assert_eq!(projection.line_numbers(), &[1, 6, 7]);
        assert_eq!(projection.controls().len(), 1);
        assert!(projection.controls()[0].collapsed);
        assert_eq!(projection.controls()[0].display_line, 1);
    }

    #[test]
    fn nested_fold_leaves_parent_control_and_real_gutter_line_numbers() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[1])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);

        assert_eq!(
            projection.text(),
            "package Demo {\n    part def A { … }\n}\npart value;\n"
        );
        assert_eq!(projection.line_numbers(), &[1, 2, 5, 6, 7]);
        assert_eq!(projection.controls().len(), 2);
        assert!(!projection.controls()[0].collapsed);
        assert!(projection.controls()[1].collapsed);
    }

    #[test]
    fn edits_before_a_fold_keep_hidden_source_and_adjust_projection() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);
        let mut source = SOURCE.to_string();
        let mut buffer = FoldedTextBuffer::new(&mut source, projection, true);

        assert_eq!(buffer.insert_text(" // folded", 13.into()), 10);
        let displayed = buffer.as_str().to_string();
        drop(buffer);

        assert!(source.contains("        attribute x;"));
        assert_eq!(displayed, "package Demo  // folded{ … }\npart value;\n");
    }

    #[test]
    fn editing_fold_marker_expands_without_deleting_hidden_source() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);
        let marker = projection.text().find('…').unwrap();
        let marker_char = projection.text()[..marker].chars().count();
        let mut source = SOURCE.to_string();
        let mut buffer = FoldedTextBuffer::new(&mut source, projection, true);

        buffer.delete_char_range(marker_char.into()..(marker_char + 1).into());
        let displayed = buffer.as_str().to_string();
        let expanded_on_edit = buffer.expanded_on_edit();
        let source_changed = buffer.source_changed();
        drop(buffer);

        assert_eq!(source, SOURCE);
        assert_eq!(displayed, SOURCE);
        assert!(expanded_on_edit);
        assert!(!source_changed);
    }

    #[test]
    fn undoing_a_visible_edit_preserves_folded_source() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);
        let folded_snapshot = projection.text().to_string();
        let mut source = SOURCE.to_string();
        let mut buffer = FoldedTextBuffer::new(&mut source, projection, true);

        buffer.insert_text("x", 0.into());
        buffer.replace_with(&folded_snapshot);
        let displayed = buffer.as_str().to_string();
        drop(buffer);

        assert_eq!(source, SOURCE);
        assert_eq!(displayed, folded_snapshot);
    }

    #[test]
    fn source_ranges_skip_hidden_code_and_map_visible_suffixes() {
        let scopes = compute_sticky_scopes(SOURCE);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(SOURCE, &scopes, &keys);
        let hidden_start = SOURCE.find("attribute x").unwrap();
        let visible_start = SOURCE.find("part value").unwrap();

        assert!(projection
            .project_source_byte_ranges(SOURCE, hidden_start, hidden_start + "attribute x".len(),)
            .is_empty());
        let visible = projection.project_source_byte_ranges(
            SOURCE,
            visible_start,
            visible_start + "part value".len(),
        );
        assert_eq!(visible.len(), 1);
        assert_eq!(&projection.text()[visible[0].clone()], "part value");
    }

    #[test]
    fn allman_scope_folds_to_a_single_inline_block() {
        let source = "package Allman\n{\n    part child;\n}\n";
        let scopes = compute_sticky_scopes(source);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(source, &scopes, &keys);

        assert_eq!(projection.text(), "package Allman { … }\n");
        assert_eq!(projection.line_numbers(), &[1, 5]);
    }

    #[test]
    fn folding_preserves_text_after_the_matching_close_brace() {
        let source = "part inner {\n    attribute x;\n}; // keep\n";
        let scopes = compute_sticky_scopes(source);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(source, &scopes, &keys);

        assert_eq!(projection.text(), "part inner { … }; // keep\n");
    }

    #[test]
    fn editing_visible_text_after_a_fold_keeps_the_fold_active() {
        let source = "part inner {\n    attribute x;\n}; // keep\n";
        let scopes = compute_sticky_scopes(source);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(source, &scopes, &keys);
        let insertion = projection.text().find(';').unwrap();
        let insertion_char = projection.text()[..insertion].chars().count();
        let mut source = source.to_string();
        let mut buffer = FoldedTextBuffer::new(&mut source, projection, true);

        assert_eq!(buffer.insert_text(" ", insertion_char.into()), 1);
        let displayed = buffer.as_str().to_string();
        let expanded_on_edit = buffer.expanded_on_edit();
        drop(buffer);

        assert!(source.contains("    attribute x;"));
        assert_eq!(displayed, "part inner { … } ; // keep\n");
        assert!(!expanded_on_edit);
    }

    #[test]
    fn unclosed_scope_uses_an_ellipsis_without_a_fake_close_brace() {
        let source = "part incomplete {\n    attribute x;\n";
        let scopes = compute_sticky_scopes(source);
        let keys = BTreeSet::from([FoldKey::from_scope(&scopes[0])]);
        let projection = FoldedProjection::build(source, &scopes, &keys);

        assert_eq!(projection.text(), "part incomplete { …");
    }
}

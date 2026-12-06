#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTextDelta {
    pub file: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub summary: String,
    pub file: String,
    pub before: String,
    pub after: String,
    pub additional_files: Vec<FileTextDelta>,
}

impl HistoryEntry {
    /// Constructs a single-file undo/redo history entry.
    pub fn single(
        summary: impl Into<String>,
        file: impl Into<String>,
        before: String,
        after: String,
    ) -> Self {
        Self {
            summary: summary.into(),
            file: file.into(),
            before,
            after,
            additional_files: Vec::new(),
        }
    }

    /// Constructs a history entry from one or more per-file deltas.
    pub fn from_deltas(summary: impl Into<String>, mut deltas: Vec<FileTextDelta>) -> Option<Self> {
        if deltas.is_empty() {
            return None;
        }
        let first = deltas.remove(0);
        Some(Self {
            summary: summary.into(),
            file: first.file,
            before: first.before,
            after: first.after,
            additional_files: deltas,
        })
    }

    /// Returns all modified `(file, before, after)` triples covered by this entry.
    pub fn all_files(&self) -> Vec<(&str, &str, &str)> {
        let mut out = Vec::with_capacity(1 + self.additional_files.len());
        out.push((self.file.as_str(), self.before.as_str(), self.after.as_str()));
        for extra in &self.additional_files {
            out.push((
                extra.file.as_str(),
                extra.before.as_str(),
                extra.after.as_str(),
            ));
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommandHistory {
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
}

impl CommandHistory {
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.undo_stack
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn record(&mut self, entry: HistoryEntry) {
        self.undo_stack.push(entry);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}

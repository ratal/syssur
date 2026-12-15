#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTextDelta {
    pub file: String,
    pub before: String,
    pub after: String,
    pub existed_before: bool,
    pub exists_after: bool,
}

impl FileTextDelta {
    /// Constructs a delta representing an in-place modification to an existing file.
    pub fn modified(file: impl Into<String>, before: String, after: String) -> Self {
        Self {
            file: file.into(),
            before,
            after,
            existed_before: true,
            exists_after: true,
        }
    }

    /// Constructs a delta representing a newly created file.
    pub fn created(file: impl Into<String>, after: String) -> Self {
        Self {
            file: file.into(),
            before: String::new(),
            after,
            existed_before: false,
            exists_after: true,
        }
    }

    /// Constructs a delta representing a deleted file.
    pub fn deleted(file: impl Into<String>, before: String) -> Self {
        Self {
            file: file.into(),
            before,
            after: String::new(),
            existed_before: true,
            exists_after: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub summary: String,
    pub file: String,
    pub before: String,
    pub after: String,
    pub existed_before: bool,
    pub exists_after: bool,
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
            existed_before: true,
            exists_after: true,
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
            existed_before: first.existed_before,
            exists_after: first.exists_after,
            additional_files: deltas,
        })
    }

    /// Returns all modified `(file, before, after)` triples covered by this entry.
    pub fn all_files(&self) -> Vec<(&str, &str, &str)> {
        let mut out = Vec::with_capacity(1 + self.additional_files.len());
        out.push((
            self.file.as_str(),
            self.before.as_str(),
            self.after.as_str(),
        ));
        for extra in &self.additional_files {
            out.push((
                extra.file.as_str(),
                extra.before.as_str(),
                extra.after.as_str(),
            ));
        }
        out
    }

    /// Returns all file deltas (including file creation/deletion flags) covered by this entry.
    pub fn all_deltas(&self) -> Vec<FileTextDelta> {
        let mut out = Vec::with_capacity(1 + self.additional_files.len());
        out.push(FileTextDelta {
            file: self.file.clone(),
            before: self.before.clone(),
            after: self.after.clone(),
            existed_before: self.existed_before,
            exists_after: self.exists_after,
        });
        out.extend(self.additional_files.iter().cloned());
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

use serde::{Deserialize, Serialize};
use std::fmt;

/// SysML v2 element identifier using its canonical Qualified Name
/// (e.g. `RoverSystem::Rover::powertrain`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ElementId(pub String);

impl ElementId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the short local name after the final `::`.
    pub fn short_name(&self) -> &str {
        self.0.rsplit("::").next().unwrap_or(&self.0)
    }

    /// Joins a child segment onto this qualified name.
    pub fn child(&self, segment: &str) -> Self {
        if self.0.is_empty() {
            Self(segment.to_string())
        } else {
            Self(format!("{}::{}", self.0, segment))
        }
    }
}

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Contextual occurrence path identifying a specific instance in an expanded
/// system hierarchy (e.g. `[Rover, powertrain, motor]`), so multiple usages of
/// the same definition remain independent.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InstancePath(pub Vec<ElementId>);

impl InstancePath {
    pub fn root(id: ElementId) -> Self {
        Self(vec![id])
    }

    pub fn push(&self, segment: ElementId) -> Self {
        let mut next = self.0.clone();
        next.push(segment);
        Self(next)
    }

    pub fn leaf(&self) -> Option<&ElementId> {
        self.0.last()
    }

    pub fn parent(&self) -> Option<Self> {
        if self.0.len() <= 1 {
            None
        } else {
            Some(Self(self.0[..self.0.len() - 1].to_vec()))
        }
    }

    pub fn canonical_key(&self) -> String {
        self.0
            .iter()
            .map(ElementId::as_str)
            .collect::<Vec<_>>()
            .join("/")
    }
}

impl fmt::Display for InstancePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let display = self
            .0
            .iter()
            .map(ElementId::short_name)
            .collect::<Vec<_>>()
            .join(".");
        f.write_str(&display)
    }
}

/// Source location used for diagnostics and canonical AST-span layout sorting.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Span {
    pub file: String,
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(file: impl Into<String>, start: usize, end: usize) -> Self {
        Self {
            file: file.into(),
            start,
            end,
        }
    }
}

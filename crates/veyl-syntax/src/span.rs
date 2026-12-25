//! Span and source location utilities.

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// A byte offset in a source file.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct ByteIndex(pub usize);

impl ByteIndex {
    pub fn new(index: usize) -> Self {
        Self(index)
    }
}

impl From<usize> for ByteIndex {
    fn from(v: usize) -> Self {
        Self(v)
    }
}

impl From<ByteIndex> for usize {
    fn from(v: ByteIndex) -> Self {
        v.0
    }
}

/// A line/column position (1-indexed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

impl Location {
    pub fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }

    pub fn start() -> Self {
        Self { line: 1, column: 1 }
    }
}

/// A source span with line/column information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Span {
    pub start: ByteIndex,
    pub end: ByteIndex,
    pub start_loc: Location,
    pub end_loc: Location,
}

impl Span {
    pub fn new(start: ByteIndex, end: ByteIndex, start_loc: Location, end_loc: Location) -> Self {
        Self {
            start,
            end,
            start_loc,
            end_loc,
        }
    }

    pub fn single(pos: ByteIndex, loc: Location) -> Self {
        Self {
            start: pos,
            end: pos,
            start_loc: loc,
            end_loc: loc,
        }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
            start_loc: if self.start <= other.start {
                self.start_loc
            } else {
                other.start_loc
            },
            end_loc: if self.end >= other.end {
                self.end_loc
            } else {
                other.end_loc
            },
        }
    }

    pub fn to_range(self) -> Range<usize> {
        self.start.0..self.end.0
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// A file in the source map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceFile {
    pub id: FileId,
    pub name: String,
    pub source: String,
    pub line_starts: Vec<ByteIndex>,
}

impl SourceFile {
    pub fn new(id: FileId, name: String, source: String) -> Self {
        let mut line_starts = vec![ByteIndex(0)];
        for (i, c) in source.char_indices() {
            if c == '\n' {
                line_starts.push(ByteIndex(i + 1));
            }
        }
        Self {
            id,
            name,
            source,
            line_starts,
        }
    }

    pub fn location(&self, index: ByteIndex) -> Location {
        let line = match self.line_starts.binary_search(&index) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line].0;
        let column = index.0.saturating_sub(line_start) + 1;
        Location::new(line + 1, column)
    }

    pub fn span(&self, start: ByteIndex, end: ByteIndex) -> Span {
        let start_loc = self.location(start);
        let end_loc = self.location(end);
        Span::new(start, end, start_loc, end_loc)
    }

    pub fn line_text(&self, line: usize) -> Option<&str> {
        let line_idx = line - 1;
        if line_idx >= self.line_starts.len() {
            return None;
        }
        let start = self.line_starts[line_idx].0;
        let end = if line_idx + 1 < self.line_starts.len() {
            self.line_starts[line_idx + 1].0.saturating_sub(1)
        } else {
            self.source.len()
        };
        Some(&self.source[start..end])
    }
}

/// File identifier for multi-file parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FileId(pub usize);

impl FileId {
    pub fn new(id: usize) -> Self {
        Self(id)
    }
}

/// Multi-file source map tracking loaded `.vyl` files.
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    files: std::collections::BTreeMap<FileId, SourceFile>,
    next_id: usize,
}

impl SourceMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_file(&mut self, name: impl Into<String>, source: String) -> FileId {
        let id = FileId::new(self.next_id);
        self.next_id += 1;
        let sf = SourceFile::new(id, name.into(), source);
        self.files.insert(id, sf);
        id
    }

    pub fn get(&self, id: FileId) -> Option<&SourceFile> {
        self.files.get(&id)
    }

    pub fn file_name(&self, id: FileId) -> Option<&str> {
        self.files.get(&id).map(|f| f.name.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&FileId, &SourceFile)> {
        self.files.iter()
    }
}

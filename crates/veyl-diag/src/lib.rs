//! veyl-diag — Structured compiler & constraint violation diagnostics.

pub mod a11y;
pub mod codespan;
pub mod render;

use serde::{Deserialize, Serialize};
use std::fmt;
use veyl_syntax::span::{FileId, Span};

/// Diagnostic severity levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Note,
    Help,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => write!(f, "error"),
            Severity::Warning => write!(f, "warning"),
            Severity::Note => write!(f, "note"),
            Severity::Help => write!(f, "help"),
        }
    }
}

/// A diagnostic message with source location information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Option<String>,
    pub message: String,
    #[serde(default = "default_file_id")]
    pub file_id: FileId,
    pub span: Span,
    pub labels: Vec<Label>,
    pub notes: Vec<String>,
}

fn default_file_id() -> FileId {
    FileId(0)
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Error,
            code: None,
            message: message.into(),
            file_id: FileId(0),
            span,
            labels: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn warning(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Warning,
            code: None,
            message: message.into(),
            file_id: FileId(0),
            span,
            labels: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn note(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Note,
            code: None,
            message: message.into(),
            file_id: FileId(0),
            span,
            labels: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn with_file(mut self, file_id: FileId) -> Self {
        self.file_id = file_id;
        self
    }

    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn with_label(mut self, label: Label) -> Self {
        self.labels.push(label);
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }
}

/// A labeled span for diagnostic rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Label {
    pub span: Span,
    pub message: String,
    pub style: LabelStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelStyle {
    Primary,
    Secondary,
}

impl Label {
    pub fn primary(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            style: LabelStyle::Primary,
        }
    }

    pub fn secondary(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            style: LabelStyle::Secondary,
        }
    }
}

/// Collection of diagnostics with rendering capabilities.
#[derive(Debug, Default)]
pub struct DiagnosticEmitter {
    diagnostics: Vec<Diagnostic>,
    files: std::collections::BTreeMap<FileId, String>,
    file_names: std::collections::BTreeMap<FileId, String>,
}

impl DiagnosticEmitter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_file(&mut self, file_id: FileId, source: String) {
        self.file_names
            .entry(file_id)
            .or_insert_with(|| format!("file_{}.vyl", file_id.0));
        self.files.insert(file_id, source);
    }

    pub fn add_named_file(&mut self, file_id: FileId, name: impl Into<String>, source: String) {
        self.file_names.insert(file_id, name.into());
        self.files.insert(file_id, source);
    }

    pub fn emit(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn render(&self, writer: &mut dyn std::io::Write, color: bool) -> std::io::Result<()> {
        render::render_diagnostics_with_names(
            writer,
            &self.diagnostics,
            &self.files,
            &self.file_names,
            color,
        )
    }

    pub fn render_json(&self) -> serde_json::Value {
        serde_json::json!({
            "diagnostics": self.diagnostics,
        })
    }
}

/// Geometric markers for constraint/timeline status (accessibility).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMarker {
    Satisfied, // ●
    Branched,  // ▲
    Violated,  // ✕
    Converged, // ◐
    Pruned,    // ▼
}

impl StatusMarker {
    pub fn as_char(&self) -> char {
        match self {
            StatusMarker::Satisfied => '●',
            StatusMarker::Branched | StatusMarker::Converged => '▲',
            StatusMarker::Violated | StatusMarker::Pruned => '✕',
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            StatusMarker::Satisfied => "●",
            StatusMarker::Branched | StatusMarker::Converged => "▲",
            StatusMarker::Violated | StatusMarker::Pruned => "✕",
        }
    }

    pub fn color(&self, dark: bool) -> &'static str {
        match self {
            StatusMarker::Satisfied => {
                if dark {
                    "#34D399"
                } else {
                    "#0F8A5F"
                }
            } // Verified Mint
            StatusMarker::Branched => {
                if dark {
                    "#E5A93C"
                } else {
                    "#B57812"
                }
            } // Constraint Amber
            StatusMarker::Violated => {
                if dark {
                    "#F45B69"
                } else {
                    "#CC2936"
                }
            } // Violation Coral
            StatusMarker::Converged => {
                if dark {
                    "#2CC7D0"
                } else {
                    "#0D8A94"
                }
            } // Phase Cyan
            StatusMarker::Pruned => {
                if dark {
                    "#F45B69"
                } else {
                    "#CC2936"
                }
            } // Violation Coral
        }
    }
}

/// Constraint-specific diagnostic codes.
pub mod codes {
    pub const UNRESOLVED_STATE: &str = "E001";
    pub const TYPE_MISMATCH: &str = "E002";
    pub const CONSTRAINT_VIOLATION: &str = "E003";
    pub const BRANCH_PRUNED: &str = "E004";
    pub const TEMPORAL_INDEX_ERROR: &str = "E005";
    pub const DUPLICATE_DECLARATION: &str = "E006";
    pub const UNDEFINED_VARIABLE: &str = "E007";
    pub const INVALID_TRANSITION: &str = "E008";
    pub const REPLAY_HASH_MISMATCH: &str = "E009";
    pub const MODULE_NOT_FOUND: &str = "E010";
    pub const PATTERN_MATCH_ERROR: &str = "E011";
    pub const LOOP_BOUND_EXCEEDED: &str = "E012";
}

/// Return a detailed explanation and example for a diagnostic error code.
pub fn explain_code(code: &str) -> Option<&'static str> {
    let normalized = code.trim().to_ascii_uppercase();
    match normalized.as_str() {
        "E001" => Some(
            "E001 — Unresolved State\n\n\
             A temporal state was referenced without a matching `state Name(t) : Type = ...` declaration.\n\n\
             Example:\n  state Balance(t) : Int = 1000\n  constraint NonNeg { forall t: Balance(t) >= 0 }",
        ),
        "E002" => Some(
            "E002 — Type Mismatch\n\n\
             An expression, transition, or constraint produced a type incompatible with its declared type.\n\
             Verify that `state` initializers, `branch` transitions, and `constraint` bodies (which must be `Bool`) match.",
        ),
        "E003" => Some(
            "E003 — Temporal Constraint Violation\n\n\
             A branch trajectory violated a `constraint` or `invariant` at a specific tick `t`.\n\
             In Veyll, invalid trajectories are deterministically pruned at the exact violating tick rather than patched at runtime.\n\n\
             Use `veyl trace <file.vyl>` to inspect state diffs leading up to the pruned tick.",
        ),
        "E004" => Some(
            "E004 — Branch Pruned\n\n\
             All candidate timelines from a branch failed to satisfy active constraints or `assert` statements.",
        ),
        "E005" => Some(
            "E005 — Temporal Index Error\n\n\
             A temporal state access `State(idx)` referenced a tick outside the valid timeline history.",
        ),
        "E006" => Some(
            "E006 — Duplicate Declaration\n\n\
             Two top-level items (state, const, struct, enum, constraint, branch, or fn) share the same name.",
        ),
        "E007" => Some(
            "E007 — Undefined Variable\n\n\
             An identifier was referenced that is not in scope as a local binding, parameter, constant, or function.",
        ),
        "E008" => Some(
            "E008 — Invalid Transition\n\n\
             The left-hand side of a `commit ~>` or `revert ~>` transition must be a temporal state access such as `Balance(t + 1)`.",
        ),
        "E009" => Some(
            "E009 — Replay Hash Mismatch\n\n\
             The requested `--replay=<hash>` did not match any state snapshot or failed BLAKE3 integrity verification.",
        ),
        "E010" => Some(
            "E010 — Module Not Found\n\n\
             A `mod name` or `use path::module` declaration could not be resolved on disk or in `std/`.\n\
             Ensure `<name>.vyl` or `<name>/mod.vyl` exists relative to the declaring file, or set `VEYLL_STD_PATH`.",
        ),
        "E011" => Some(
            "E011 — Non-Exhaustive Pattern Match\n\n\
             A `match` expression had no arm matching the runtime scrutinee value. Add a matching arm or wildcard `_ => ...`.",
        ),
        "E012" => Some(
            "E012 — Loop Bound Exceeded\n\n\
             A `while` loop exceeded the deterministic safety bound (10,000 iterations). Use bounded `for i in a..b` or tighten loop conditions.",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_syntax::span::{ByteIndex, Location};

    #[test]
    fn test_diagnostic_render_and_markers() {
        assert_eq!(StatusMarker::Satisfied.as_str(), "●");
        assert_eq!(StatusMarker::Branched.as_str(), "▲");
        assert_eq!(StatusMarker::Converged.as_str(), "▲");
        assert_eq!(StatusMarker::Violated.as_str(), "✕");
        assert_eq!(StatusMarker::Pruned.as_str(), "✕");

        let mut emitter = DiagnosticEmitter::new();
        let fid = FileId::new(0);
        emitter.add_named_file(
            fid,
            "examples/ledger.vyl",
            "state Balance(t) : Int = 1000\n".to_string(),
        );
        let span = Span::new(
            ByteIndex(6),
            ByteIndex(13),
            Location::new(1, 7),
            Location::new(1, 14),
        );
        emitter.emit(
            Diagnostic::error("constraint violated", span)
                .with_file(fid)
                .with_code(codes::CONSTRAINT_VIOLATION),
        );

        let mut buf = Vec::new();
        emitter.render(&mut buf, false).unwrap();
        let rendered = String::from_utf8(buf).unwrap();
        assert!(rendered.contains("error[E003]: constraint violated"));
        assert!(rendered.contains("examples/ledger.vyl:1:7"));
        assert!(rendered.contains("^^^^^^^"));

        let json = emitter.render_json();
        assert_eq!(json["diagnostics"].as_array().unwrap().len(), 1);
    }
}

//! Codespan integration for rich diagnostic rendering.

use crate::{Diagnostic, Severity};
use codespan_reporting::diagnostic::{
    Diagnostic as CsDiagnostic, Label as CsLabel, LabelStyle as CsLabelStyle,
    Severity as CsSeverity,
};
use codespan_reporting::files::SimpleFiles;
use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};
use codespan_reporting::term::{self, Config};
use veyl_syntax::span::FileId;

/// Convert veyl diagnostics to codespan diagnostics and render.
pub fn render_with_codespan(
    diagnostics: &[Diagnostic],
    files: &std::collections::BTreeMap<FileId, String>,
    color: bool,
) -> std::io::Result<()> {
    let mut cs_files = SimpleFiles::new();
    let mut file_ids = std::collections::BTreeMap::new();

    // Add files to codespan
    for (fid, source) in files {
        let id = cs_files.add(format!("file_{}", fid.0), source.clone());
        file_ids.insert(*fid, id);
    }

    let mut stdout = StandardStream::stdout(if color {
        ColorChoice::Always
    } else {
        ColorChoice::Never
    });
    let config = Config::default();

    for diag in diagnostics {
        let cs_diag = convert_diagnostic(diag, &file_ids);
        term::emit(&mut stdout, &config, &cs_files, &cs_diag)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
    }

    Ok(())
}

fn convert_diagnostic(
    diag: &Diagnostic,
    file_ids: &std::collections::BTreeMap<FileId, usize>,
) -> CsDiagnostic<usize> {
    let severity = match diag.severity {
        Severity::Error => CsSeverity::Error,
        Severity::Warning => CsSeverity::Warning,
        Severity::Note => CsSeverity::Note,
        Severity::Help => CsSeverity::Help,
    };

    let file_id = file_ids
        .get(&diag.file_id)
        .copied()
        .unwrap_or_else(|| *file_ids.values().next().unwrap());

    let mut cs_diag = CsDiagnostic::new(severity)
        .with_message(diag.message.clone())
        .with_labels(vec![CsLabel::primary(
            file_id,
            diag.span.start.0..diag.span.end.0,
        )
        .with_message("here")]);

    if let Some(code) = &diag.code {
        cs_diag = cs_diag.with_code(code.clone());
    }

    for note in &diag.notes {
        cs_diag = cs_diag.with_notes(vec![note.clone()]);
    }

    for label in &diag.labels {
        let label_style = match label.style {
            crate::LabelStyle::Primary => CsLabelStyle::Primary,
            crate::LabelStyle::Secondary => CsLabelStyle::Secondary,
        };
        cs_diag = cs_diag.with_labels(vec![CsLabel::new(
            label_style,
            file_id,
            label.span.start.0..label.span.end.0,
        )
        .with_message(label.message.clone())]);
    }

    cs_diag
}

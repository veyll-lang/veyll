//! Diagnostic rendering with ANSI colors and geometric markers.

use crate::{Diagnostic, StatusMarker};
use std::collections::BTreeMap;
use std::io::{self, Write};
use termcolor::{Color, ColorSpec, StandardStream, WriteColor};
use veyl_syntax::span::FileId;

/// Render diagnostics to a writer.
pub fn render_diagnostics(
    writer: &mut dyn Write,
    diagnostics: &[Diagnostic],
    files: &BTreeMap<FileId, String>,
    color: bool,
) -> io::Result<()> {
    let names = BTreeMap::new();
    render_diagnostics_with_names(writer, diagnostics, files, &names, color)
}

/// Render diagnostics to a writer with explicit file names.
pub fn render_diagnostics_with_names(
    writer: &mut dyn Write,
    diagnostics: &[Diagnostic],
    files: &BTreeMap<FileId, String>,
    file_names: &BTreeMap<FileId, String>,
    _color: bool,
) -> io::Result<()> {
    for diag in diagnostics {
        render_diagnostic_to_writer(writer, diag, files, file_names)?;
    }
    Ok(())
}

/// Render a single diagnostic to a writer.
fn render_diagnostic_to_writer(
    writer: &mut dyn Write,
    diag: &Diagnostic,
    files: &BTreeMap<FileId, String>,
    file_names: &BTreeMap<FileId, String>,
) -> io::Result<()> {
    write!(writer, "{}", diag.severity)?;
    if let Some(code) = &diag.code {
        write!(writer, "[{}]", code)?;
    }
    writeln!(writer, ": {}", diag.message)?;

    let file_name = file_names
        .get(&diag.file_id)
        .map(String::as_str)
        .unwrap_or("input.vyl");
    if diag.span.start_loc.line > 0 {
        writeln!(
            writer,
            "  --> {}:{}:{}",
            file_name, diag.span.start_loc.line, diag.span.start_loc.column
        )?;
    }

    if let Some(source) = files.get(&diag.file_id) {
        render_source_context_to_writer(writer, diag, source)?;
    }

    for label in &diag.labels {
        writeln!(writer, "   {} {}", label.style.as_char(), label.message)?;
    }

    for note in &diag.notes {
        writeln!(writer, "   = note: {}", note)?;
    }

    Ok(())
}

/// Render source context with caret underline around a diagnostic span.
fn render_source_context_to_writer(
    writer: &mut dyn Write,
    diag: &Diagnostic,
    source: &str,
) -> io::Result<()> {
    if diag.span.start_loc.line == 0 {
        return Ok(());
    }
    let lines: Vec<&str> = source.lines().collect();
    let start_line = diag.span.start_loc.line.saturating_sub(1);
    let end_line = diag.span.end_loc.line.min(lines.len());

    for (line_idx, line_str) in lines.iter().enumerate().take(end_line).skip(start_line) {
        let line_num = line_idx + 1;
        writeln!(writer, " {:4} | {}", line_num, line_str)?;

        if line_num == diag.span.start_loc.line {
            let col = diag.span.start_loc.column.saturating_sub(1);
            let width = if diag.span.end_loc.line == diag.span.start_loc.line {
                diag.span
                    .end_loc
                    .column
                    .saturating_sub(diag.span.start_loc.column)
                    .max(1)
            } else {
                line_str.len().saturating_sub(col).max(1)
            };
            writeln!(writer, "      | {}{}", " ".repeat(col), "^".repeat(width))?;
        }
    }
    Ok(())
}

impl crate::LabelStyle {
    fn as_char(&self) -> char {
        match self {
            crate::LabelStyle::Primary => '▶',
            crate::LabelStyle::Secondary => '·',
        }
    }
}

fn set_color(stdout: &mut StandardStream, color: Color, bold: bool) -> io::Result<()> {
    let mut spec = ColorSpec::new();
    spec.set_fg(Some(color));
    spec.set_bold(bold);
    stdout.set_color(&spec)
}

fn reset_color(stdout: &mut StandardStream) -> io::Result<()> {
    stdout.reset()
}

/// Render a timeline status line (for veyl check output).
#[allow(clippy::too_many_arguments)]
pub fn render_timeline_status(
    stdout: &mut StandardStream,
    timeline_id: u64,
    start_tick: i64,
    end_tick: i64,
    marker: StatusMarker,
    status_label: &str,
    detail: &str,
    dark: bool,
    is_last: bool,
) -> io::Result<()> {
    let branch_char = if is_last { "└─" } else { "├─" };
    set_color(stdout, Color::White, false)?;
    write!(
        stdout,
        "  {} timeline #{:02}  [t={} → t={:02}]   ",
        branch_char, timeline_id, start_tick, end_tick
    )?;
    reset_color(stdout)?;

    let marker_color = parse_hex_color(marker.color(dark));
    set_color(stdout, marker_color, true)?;
    write!(stdout, "{} {:<9}", marker.as_str(), status_label)?;
    reset_color(stdout)?;

    write!(stdout, "  {}", detail)?;
    writeln!(stdout)?;
    Ok(())
}

fn parse_hex_color(hex: &str) -> Color {
    match hex {
        "#34D399" | "#0F8A5F" => Color::Green,
        "#E5A93C" | "#B57812" | "#F59E0B" | "#B4690E" => Color::Yellow,
        "#F45B69" | "#CC2936" => Color::Red,
        "#2CC7D0" | "#0D8A94" => Color::Cyan,
        "#5B6BF8" | "#3E4CE0" => Color::Magenta,
        _ => Color::White,
    }
}

/// Render the final summary line.
pub fn render_summary(
    stdout: &mut StandardStream,
    valid_count: usize,
    pruned_count: usize,
    file_hint: &str,
) -> io::Result<()> {
    set_color(stdout, Color::White, true)?;
    write!(stdout, "\n  Result: ")?;
    reset_color(stdout)?;

    set_color(stdout, Color::Green, true)?;
    write!(stdout, "{} valid trajectories", valid_count)?;
    reset_color(stdout)?;

    write!(stdout, " · ")?;

    set_color(stdout, Color::Red, true)?;
    write!(stdout, "{} pruned", pruned_count)?;
    reset_color(stdout)?;

    writeln!(
        stdout,
        " · deterministic replay ready (veyl trace {})",
        file_hint
    )?;
    Ok(())
}

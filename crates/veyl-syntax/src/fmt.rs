//! Lossless, comment-preserving, idempotent formatter for `.vyl` v0.5.

use crate::parse_file;
use crate::span::FileId;
use crate::Diagnostic;

/// Format a `.vyl` source string without losing `///`, `//`, or `/* */` comments.
pub fn format_vyl_lossless(source: &str) -> Result<String, Vec<Diagnostic>> {
    let parsed = parse_file(FileId::new(0), source);
    if !parsed.errors.is_empty() {
        return Err(parsed.errors);
    }

    let mut out = String::with_capacity(source.len());
    let mut indent: usize = 0;
    let mut prev_blank = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !out.is_empty() && !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        let line_indent = indent.saturating_sub(leading_closes);
        for _ in 0..line_indent {
            out.push_str("  ");
        }
        out.push_str(trimmed);
        out.push('\n');

        let (opens, closes) = count_braces_outside_strings(trimmed);
        indent = indent.saturating_add(opens).saturating_sub(closes);
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

fn count_braces_outside_strings(line: &str) -> (usize, usize) {
    let mut in_str = false;
    let mut escape = false;
    let mut opens = 0usize;
    let mut closes = 0usize;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if !in_str && c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if c == '\\' && in_str {
            escape = true;
        } else if c == '"' {
            in_str = !in_str;
        } else if !in_str {
            if c == '{' {
                opens += 1;
            } else if c == '}' {
                closes += 1;
            }
        }
        i += 1;
    }
    (opens, closes)
}

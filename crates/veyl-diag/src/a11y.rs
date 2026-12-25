//! WCAG 2.1 AA contrast & non-color marker accessibility verifier for Veyll diagnostics.

use crate::{explain_code, StatusMarker};
use serde::{Deserialize, Serialize};

/// Result of a single foreground/background contrast ratio check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastCheck {
    pub name: String,
    pub fg_hex: String,
    pub bg_hex: String,
    pub ratio: f64,
    pub min_ratio: f64,
    pub passed: bool,
}

/// Complete WCAG 2.1 AA audit report for Veyll CLI diagnostics and tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WcagAuditReport {
    pub standard: String,
    pub contrast_checks: Vec<ContrastCheck>,
    pub markers_distinct: bool,
    pub explain_codes_complete: bool,
    pub passed: bool,
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.strip_prefix('#').unwrap_or(hex);
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

fn srgb_to_linear(c: u8) -> f64 {
    let s = (c as f64) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Compute W3C WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(hex: &str) -> f64 {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((0, 0, 0));
    0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
}

/// Compute W3C WCAG 2.1 contrast ratio `(L1 + 0.05) / (L2 + 0.05)` in `[1.0, 21.0]`.
pub fn contrast_ratio(fg_hex: &str, bg_hex: &str) -> f64 {
    let l1 = relative_luminance(fg_hex);
    let l2 = relative_luminance(bg_hex);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Run the WCAG 2.1 AA audit over Veyll semantic palette tokens, geometric markers, and error codes.
pub fn run_wcag_audit() -> WcagAuditReport {
    // (label, fg, bg, min_ratio: 4.5 for normal text, 3.0 for graphical/large indicators)
    let pairs: &[(&str, &str, &str, f64)] = &[
        ("Primary Text / Obsidian", "#E6EAF2", "#0A0C10", 4.5),
        ("Primary Text / Deep Slate", "#E6EAF2", "#0F1219", 4.5),
        ("Primary Text / Mineral Surface", "#E6EAF2", "#151923", 4.5),
        ("Temporal Indigo / Obsidian", "#5B6BF8", "#0A0C10", 4.5),
        (
            "Temporal Indigo / Mineral Surface (UI)",
            "#5B6BF8",
            "#151923",
            3.0,
        ),
        ("Phase Cyan / Obsidian", "#2CC7D0", "#0A0C10", 4.5),
        ("Phase Cyan / Mineral Surface", "#2CC7D0", "#151923", 4.5),
        ("Constraint Amber / Obsidian", "#E5A93C", "#0A0C10", 4.5),
        (
            "Constraint Amber / Mineral Surface",
            "#E5A93C",
            "#151923",
            4.5,
        ),
        ("Verified Mint / Obsidian", "#34D399", "#0A0C10", 4.5),
        ("Verified Mint / Mineral Surface", "#34D399", "#151923", 4.5),
        ("Violation Coral / Obsidian", "#F45B69", "#0A0C10", 4.5),
        (
            "Violation Coral / Mineral Surface",
            "#F45B69",
            "#151923",
            4.5,
        ),
        ("Light Primary Text / White", "#0A0C10", "#FFFFFF", 4.5),
        ("Light Temporal Indigo / White", "#3E4CE0", "#FFFFFF", 4.5),
        ("Light Phase Cyan / White (UI)", "#0D8A94", "#FFFFFF", 3.0),
        (
            "Light Constraint Amber / White (UI)",
            "#B57812",
            "#FFFFFF",
            3.0,
        ),
    ];

    let mut contrast_checks = Vec::with_capacity(pairs.len());
    let mut all_contrast_ok = true;
    for (name, fg, bg, min_ratio) in pairs {
        let ratio = contrast_ratio(fg, bg);
        let passed = ratio >= *min_ratio;
        if !passed {
            all_contrast_ok = false;
        }
        contrast_checks.push(ContrastCheck {
            name: (*name).to_string(),
            fg_hex: (*fg).to_string(),
            bg_hex: (*bg).to_string(),
            ratio: (ratio * 100.0).round() / 100.0,
            min_ratio: *min_ratio,
            passed,
        });
    }

    let markers = [
        StatusMarker::Satisfied.as_str(),
        StatusMarker::Branched.as_str(),
        StatusMarker::Violated.as_str(),
    ];
    let markers_distinct = markers.iter().all(|m| !m.is_empty())
        && markers[0] != markers[1]
        && markers[1] != markers[2]
        && markers[0] != markers[2];

    let explain_codes_complete = (1..=12).all(|n| {
        let code = format!("E{:03}", n);
        explain_code(&code)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });

    let passed = all_contrast_ok && markers_distinct && explain_codes_complete;
    WcagAuditReport {
        standard: "WCAG 2.1 AA".to_string(),
        contrast_checks,
        markers_distinct,
        explain_codes_complete,
        passed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wcag_21_aa_audit_passes() {
        let report = run_wcag_audit();
        assert!(report.markers_distinct);
        assert!(report.explain_codes_complete);
        for c in &report.contrast_checks {
            assert!(
                c.passed,
                "WCAG check '{}' failed: {} on {} = {:.2}:1 (min {:.2}:1)",
                c.name, c.fg_hex, c.bg_hex, c.ratio, c.min_ratio
            );
        }
        assert!(report.passed);
    }
}

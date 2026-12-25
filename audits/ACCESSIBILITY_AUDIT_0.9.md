# Veyll v0.9.0 Accessibility (WCAG 2.1 AA) Audit Report

**Scope:** CLI diagnostics (`veyl-diag`), timeline trace markers, `veyl explain` documentation, and Veyll semantic design tokens.  
**Date:** 2026-12-26  
**Standard:** W3C WCAG 2.1 Level AA (`>= 4.5:1` normal text, `>= 3.0:1` graphical/UI indicators)  
**Result:** **PASS** (`●`)

---

## 1. Non-Color Encoding (Geometric Markers)
Veyll never encodes constraint or timeline status by color alone. Every diagnostic and trace line pairs color with a distinct geometric symbol:
- `●` (`StatusMarker::Satisfied` / `Verified`)
- `▲` (`StatusMarker::Branched` / `Converged`)
- `✕` (`StatusMarker::Violated` / `Pruned`)

## 2. Semantic Palette Contrast Verification
Verified programmatically via `veyl_diag::a11y::run_wcag_audit()` and `veyl audit --a11y`:
- Dark-first surfaces (`#0A0C10`, `#0F1219`, `#151923`) paired with `#E6EAF2`, `#5B6BF8`, `#2CC7D0`, `#E5A93C`, `#34D399`, and `#F45B69` meet WCAG 2.1 AA (`>= 4.5:1` text, `>= 3.0:1` UI indicators).
- Light-mode surface (`#FFFFFF`) paired with `#0A0C10`, `#3E4CE0`, `#0D8A94`, and `#B57812` meets WCAG 2.1 AA.

## 3. Diagnostic Explainability
All 12 structured diagnostic codes (`E001`–`E012`) provide plain-text explanations via `veyl explain <CODE>` with zero ANSI escape sequences required for comprehension.

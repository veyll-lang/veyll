# Accessibility Statement & Standards (`WCAG 2.1 AA`)

Veyll (`veyl`, `veylc`, `veyl-diag`) is designed to meet **W3C WCAG 2.1 Level AA** across all CLI diagnostics, timeline visualizations, and generated documentation.

---

## 1. Non-Color Status Encoding

Veyll never encodes constraint, timeline, or toolchain status by color alone. Every status indicator pairs color with a distinct geometric symbol and an explicit text label:

| Marker | Meaning |
| :---: | :--- |
| `●` | Satisfied / Verified / Healthy |
| `▲` | Branched / Converged / Update or Warning |
| `✕` | Violated / Pruned / Failed |

---

## 2. Color Contrast Verification (`veyl audit --a11y`)

All Veyll semantic palette foreground/background pairs are verified programmatically against W3C WCAG 2.1 relative luminance thresholds ($\ge 4.5:1$ for normal text, $\ge 3.0:1$ for graphical UI indicators) in [`crates/veyl-diag/src/a11y.rs`](crates/veyl-diag/src/a11y.rs):

- **Dark-first surfaces** (`#0A0C10` Obsidian, `#0F1219` Deep Slate, `#151923` Mineral Surface) paired with `#E6EAF2`, `#5B6BF8`, `#2CC7D0`, `#E5A93C`, `#34D399`, and `#F45B69`.
- **Light-mode surface** (`#FFFFFF`) paired with `#0A0C10`, `#3E4CE0`, `#0D8A94`, and `#B57812`.

Run the automated audit locally or in CI at any time:

```sh
veyl audit --a11y
```

---

## 3. Screen-Reader, Plain-Text & Reduced-Motion Ergonomics

- **Structured Machine-Readable Output:** `veyl check --json`, `veyl audit --json`, and `veyl doctor --json` emit clean JSON without ANSI escape codes.
- **Plain-Text Error Explanations:** Every diagnostic code (`E001`–`E012`) includes a plain-text explanation via `veyl explain <CODE>`.
- **Reduced Motion:** All web/HTML outputs respect `prefers-reduced-motion: reduce`.

---

## 4. Reporting Accessibility Issues

If you encounter any barrier with Veyll diagnostics, CLI output, or documentation, please open an issue at [https://github.com/veyll-lang/veyll/issues](https://github.com/veyll-lang/veyll/issues).

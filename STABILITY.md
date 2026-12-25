# Veyll Stability & Long-Term Support Policy

> **Effective:** Veyll `1.0.0` (2026-12-26)  
> **1.0 LTS Support Window:** 18 months (`2026-12-26` through `2028-06-26`)

---

## 1. Semantic Versioning Guarantee

Veyll `1.0.0` adheres strictly to [Semantic Versioning 2.0.0](https://semver.org/):
- **Patch releases (`1.0.x`):** Bug fixes, security patches, solver performance improvements, and additive diagnostics that do not break valid `1.0` programs.
- **Minor releases (`1.x.0`):** Backward-compatible language ergonomics, new `std/` modules, and opt-in compiler flags.
- **Major releases (`2.0.0`+):** Reserved for breaking syntax/semantic changes, always gated behind `edition` in `veyl.toml` and automated `veyl migrate`.

## 2. Frozen Surface in `1.0.0`

The following surfaces are frozen for the `1.x` series:
1. **Core `.vyl` Grammar & Semantics** ([spec/VeyllSpec.md](spec/VeyllSpec.md))
2. **`.vyltrace` Wire Format (`schema_version = "1.0.0"`)** ([spec/VylTraceSpec.md](spec/VylTraceSpec.md))
3. **`.vylc` Bytecode Envelope (`magic = "VYL0"`, `version = "1.0.0"`)**
4. **CLI Exit Codes & JSON Schemas** (`veyl check --json`, `veyl audit --json`, `veyl migrate --json`)

## 3. Tier-1 Supported Platforms

- `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`
- `x86_64-apple-darwin`, `aarch64-apple-darwin`
- `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`

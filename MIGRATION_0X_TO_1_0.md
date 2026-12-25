# Migrating from Veyll `0.x` to `1.0.0`

Veyll `1.0.0` is largely source-compatible with `0.8.x` and `0.9.0`. Use `veyl migrate` to automate project and trace upgrades.

---

## 1. Automated Migration (`veyl migrate`)

```bash
# Dry-run check in CI or locally (exits non-zero if changes are needed)
veyl migrate --check .

# Apply upgrades in place
veyl migrate .
```

`veyl migrate` performs three deterministic upgrades:
1. **`veyl.toml`:** Adds `edition = "2026"` under `[package]` if missing.
2. **`.vyltrace` bundles:** Upgrades legacy `schema_version` (`"0.3"`, `"0.3.0"`) to `"1.0.0"` after verifying BLAKE3 Merkle integrity.
3. **`.vyl` / `.vyltest` files:** Rewrites legacy `#[no_prelude]` attributes to `#![no_prelude]`.

## 2. Manual Checklist

- **Qualified Enum Constructors:** In `#![no_prelude]` modules, always write `Result::Ok(...)`, `Result::Err(...)`, `Option::Some(...)`, and `Option::None`.
- **Decimal Tolerances:** Replace any scientific notation float literals (such as `1e-9`) with explicit decimal literals (`0.000000001`).
- **Deterministic Collections:** Ensure `veyl audit` passes with zero `HashMap`/`HashSet` usage in custom solver extensions.

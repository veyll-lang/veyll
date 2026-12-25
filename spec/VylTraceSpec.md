# `.vyltrace` Wire Format Specification (v1.0.0)

> **Status:** Frozen — Veyll 1.0.0 General Availability  
> **Schema Version:** `"1.0.0"`  
> **Canonical Float Mode:** `"ieee754-canonical"`

---

## 1. Top-Level JSON Schema

```json
{
  "schema_version": "1.0.0",
  "source_file": "examples/ledger.vyl",
  "canonical_float_mode": "ieee754-canonical",
  "timelines": [
    {
      "id": 1,
      "max_tick": 2,
      "final_hash": "0x...",
      "ticks": [
        {
          "tick": 0,
          "root_hash": "0x...",
          "values": { "Balance": { "Int": 1000 } },
          "branch_event": null
        }
      ]
    }
  ],
  "pruned": [
    {
      "timeline_id": 2,
      "constraint_name": "NonNeg",
      "violation_tick": 2,
      "violation_value": "Balance=-50"
    }
  ],
  "converged": []
}
```

## 2. Canonicalization & Cryptographic Integrity

1. **Key Ordering:** All `values` maps MUST be serialized in deterministic lexicographical key order (`BTreeMap`).
2. **IEEE-754 Canonical Floats:** `-0.0` normalizes to `+0.0` (`0x0000_0000_0000_0000`), and any NaN normalizes to `0x7ff8_0000_0000_0000`.
3. **Merkle Tick Verification:** For every tick $t$, `root_hash` MUST equal the BLAKE3 Merkle root of `tick.values`, and `timeline.final_hash` MUST equal the `root_hash` of the final tick.
4. **Backward Compatibility:** Readers accepting `1.0.0` also accept legacy `0.3.0` / `0.3` traces and can upgrade them deterministically via `veyl migrate`.
5. **Bytecode Envelope (`.vylc`):** Frozen header `magic = "VYL0"` and `version = "1.0.0"`.

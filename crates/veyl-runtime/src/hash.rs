//! Deterministic state hashing and canonical IEEE-754 normalization for Veyll.

use crate::store::{StateHash, StateValue};
use blake3;
use std::collections::BTreeMap;

/// Normalize IEEE-754 floats deterministically:
/// - All NaN values map to canonical quiet NaN `0x7ff8_0000_0000_0000`
/// - `+0.0` and `-0.0` both map to `0.0f64.to_bits()`
pub fn canonical_f64_bits(f: f64) -> u64 {
    if f.is_nan() {
        0x7ff8_0000_0000_0000
    } else if f == 0.0 {
        0.0f64.to_bits()
    } else {
        f.to_bits()
    }
}

/// Hash a single `StateValue` deterministically using BLAKE3.
pub fn hash_state_value(value: &StateValue) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hash_value(&mut hasher, value);
    *hasher.finalize().as_bytes()
}

/// Compute a deterministic BLAKE3 hash of all state values at a tick.
pub fn compute_state_hash(values: &BTreeMap<String, StateValue>) -> StateHash {
    let mut hasher = blake3::Hasher::new();

    // BTreeMap ensures deterministic key ordering
    for (name, value) in values {
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(b":");
        hash_value(&mut hasher, value);
        hasher.update(b";");
    }

    let hash = hasher.finalize();
    StateHash(*hash.as_bytes())
}

fn hash_value(hasher: &mut blake3::Hasher, value: &StateValue) {
    match value {
        StateValue::Int(i) => {
            hasher.update(&[0u8]);
            hasher.update(&i.to_le_bytes());
        }
        StateValue::Float(f) => {
            hasher.update(&[1u8]);
            hasher.update(&canonical_f64_bits(*f).to_le_bytes());
        }
        StateValue::Bool(b) => {
            hasher.update(&[2u8, if *b { 1u8 } else { 0u8 }]);
        }
        StateValue::String(s) => {
            hasher.update(&[3u8]);
            hasher.update(&(s.len() as u64).to_le_bytes());
            hasher.update(s.as_bytes());
        }
        StateValue::Unit => {
            hasher.update(&[4u8]);
        }
        StateValue::List(elems) => {
            hasher.update(&[5u8]);
            hasher.update(&(elems.len() as u64).to_le_bytes());
            for e in elems {
                hash_value(hasher, e);
            }
        }
        StateValue::Tuple(elems) => {
            hasher.update(&[6u8]);
            hasher.update(&(elems.len() as u64).to_le_bytes());
            for e in elems {
                hash_value(hasher, e);
            }
        }
        StateValue::Map(map) => {
            hasher.update(&[7u8]);
            hasher.update(&(map.len() as u64).to_le_bytes());
            for (k, v) in map {
                hasher.update(&(k.len() as u64).to_le_bytes());
                hasher.update(k.as_bytes());
                hash_value(hasher, v);
            }
        }
        StateValue::Struct { name, fields } => {
            hasher.update(&[8u8]);
            hasher.update(&(name.len() as u64).to_le_bytes());
            hasher.update(name.as_bytes());
            hasher.update(&(fields.len() as u64).to_le_bytes());
            for (k, v) in fields {
                hasher.update(&(k.len() as u64).to_le_bytes());
                hasher.update(k.as_bytes());
                hash_value(hasher, v);
            }
        }
        StateValue::Enum {
            enum_name,
            variant,
            payload,
        } => {
            hasher.update(&[9u8]);
            hasher.update(&(enum_name.len() as u64).to_le_bytes());
            hasher.update(enum_name.as_bytes());
            hasher.update(&(variant.len() as u64).to_le_bytes());
            hasher.update(variant.as_bytes());
            hasher.update(&(payload.len() as u64).to_le_bytes());
            for p in payload {
                hash_value(hasher, p);
            }
        }
        StateValue::Closure { id, arity } => {
            hasher.update(&[10u8]);
            hasher.update(&id.to_le_bytes());
            hasher.update(&(*arity as u64).to_le_bytes());
        }
    }
}

/// Compute a hash for a timeline identifier and tick.
pub fn compute_timeline_hash(timeline_id: u64, tick: i64, state_hash: StateHash) -> StateHash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&timeline_id.to_le_bytes());
    hasher.update(&tick.to_le_bytes());
    hasher.update(state_hash.as_bytes());
    let hash = hasher.finalize();
    StateHash(*hash.as_bytes())
}

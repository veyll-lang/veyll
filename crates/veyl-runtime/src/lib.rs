//! veyl-runtime — Persistent Merkle state store, timeline VM, `.vyltrace` format, and deterministic hash replay.

pub mod dap;
pub mod hash;
pub mod merkle;
pub mod store;
pub mod trace_format;
pub mod vm;

pub use dap::{Breakpoint, CmpOp, DebugSession, TraceStreamEvent};

pub use hash::{canonical_f64_bits, compute_state_hash, hash_state_value};
pub use merkle::{MerkleProof, MerkleTree};
pub use store::{StateHash, StateStore, StateValue};
pub use trace_format::{VylTrace, VYLTRACE_SCHEMA_VERSION};
pub use vm::{BranchEvent, StepResult, Timeline, TimelineId, TimelineVM};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn test_deterministic_hash_and_reversible_stepping() {
        let mut store = StateStore::new();
        store.set_state("Balance", 0, StateValue::Int(1000));
        let h0 = store.compute_hash(0);

        store.step_forward(0, 1);
        store.set_state("Balance", 1, StateValue::Int(600));
        let h1 = store.compute_hash(1);

        assert_ne!(h0, h1);
        assert!(h1.short().starts_with("0x"));
        assert!(h1.short().contains(".."));
        assert!(h1.matches_query(&h1.short()));
        assert!(h1.matches_query(&h1.to_string()));

        let diffs = store.diff(0, 1);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].0, "Balance");
        assert_eq!(diffs[0].1, Some(StateValue::Int(1000)));
        assert_eq!(diffs[0].2, Some(StateValue::Int(600)));

        let back = store.step_backward(0);
        assert_eq!(back.get("Balance"), Some(&StateValue::Int(1000)));

        let mut timelines = BTreeMap::new();
        timelines.insert(
            TimelineId::new(1),
            Timeline {
                id: TimelineId::new(1),
                store,
                current_tick: 0,
                branch_history: Vec::new(),
            },
        );
        let mut vm = TimelineVM::from_timelines(timelines);
        assert!(matches!(
            vm.step_forward(TimelineId::new(1)),
            StepResult::Success
        ));
        assert_eq!(vm.get_timeline(TimelineId::new(1)).unwrap().current_tick, 1);
        assert!(matches!(
            vm.step_backward(TimelineId::new(1)),
            StepResult::Success
        ));
        assert_eq!(vm.get_timeline(TimelineId::new(1)).unwrap().current_tick, 0);

        let (replayed, tick) = vm
            .replay_by_query(&h0.short())
            .expect("replay should succeed");
        assert_eq!(tick, 0);
        assert_eq!(replayed.store.max_tick(), 0);
        assert!(vm.replay_by_query("0xdead..beef").is_err());
    }

    #[test]
    fn test_merkle_proof_canonical_floats_and_vyltrace() {
        // Canonical IEEE-754 float hashing: -0.0 == +0.0 and NaN == NaN
        assert_eq!(canonical_f64_bits(-0.0), canonical_f64_bits(0.0));
        assert_eq!(canonical_f64_bits(f64::NAN), canonical_f64_bits(-f64::NAN));

        let mut store = StateStore::new();
        store.set_state("Balance", 0, StateValue::Int(1000));
        store.set_state("Votes", 0, StateValue::Int(3));
        store.set_state("Angle", 0, StateValue::Float(-0.0));
        let root = store.get_hash(0);

        let proof = store.prove_state("Votes", 0).expect("proof must exist");
        assert!(proof.verify(root, "Votes", &StateValue::Int(3)));
        assert!(!proof.verify(root, "Votes", &StateValue::Int(999)));

        // .vyltrace round-trip & tamper detection
        let mut trace = VylTrace {
            schema_version: VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: "test.vyl".to_string(),
            canonical_float_mode: "ieee754-canonical".to_string(),
            timelines: vec![trace_format::TraceTimeline {
                id: 1,
                max_tick: 0,
                final_hash: root.to_string(),
                ticks: vec![trace_format::TraceTick {
                    tick: 0,
                    root_hash: root.to_string(),
                    values: store.get_all_at_tick(0),
                    branch_event: None,
                }],
            }],
            pruned: vec![],
            converged: vec![],
        };
        let json = trace.to_json().unwrap();
        let parsed = VylTrace::from_json(&json).unwrap();
        assert_eq!(parsed.verify_integrity().unwrap(), 1);

        // Tamper with a value
        trace.timelines[0].ticks[0]
            .values
            .insert("Balance".to_string(), StateValue::Int(99999));
        assert!(trace.verify_integrity().is_err());
    }
}

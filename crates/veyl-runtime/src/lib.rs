//! veyl-runtime — Reversible state store, timeline VM, and deterministic hash replay.

pub mod store;
pub mod vm;
pub mod hash;

/// Re-export core types.
pub use store::{StateStore, StateValue, StateHash};
pub use vm::{Timeline, TimelineId, TimelineVM, StepResult, BranchEvent};
pub use hash::compute_state_hash;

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

        // Diff check
        let diffs = store.diff(0, 1);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].0, "Balance");
        assert_eq!(diffs[0].1, Some(StateValue::Int(1000)));
        assert_eq!(diffs[0].2, Some(StateValue::Int(600)));

        // Reversible backward lookup
        let back = store.step_backward(0);
        assert_eq!(back.get("Balance"), Some(&StateValue::Int(1000)));

        // VM forward/backward and replay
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
        assert!(matches!(vm.step_forward(TimelineId::new(1)), StepResult::Success));
        assert_eq!(vm.get_timeline(TimelineId::new(1)).unwrap().current_tick, 1);
        assert!(matches!(vm.step_backward(TimelineId::new(1)), StepResult::Success));
        assert_eq!(vm.get_timeline(TimelineId::new(1)).unwrap().current_tick, 0);

        let (replayed, tick) = vm.replay_by_query(&h0.short()).expect("replay should succeed");
        assert_eq!(tick, 0);
        assert_eq!(replayed.store.max_tick(), 0);
        assert!(vm.replay_by_query("0xdead..beef").is_err());
    }
}
//! Timeline VM for stepping and replaying Veyll timelines.

use crate::merkle::MerkleTree;
use crate::store::{StateHash, StateStore};
use std::collections::BTreeMap;
use std::fmt;
use veyl_hir::BranchKind;

/// A single execution timeline.
#[derive(Debug, Clone)]
pub struct Timeline {
    pub id: TimelineId,
    pub store: StateStore,
    pub current_tick: i64,
    pub branch_history: Vec<BranchEvent>,
}

/// Unique identifier for a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimelineId(pub u64);

impl TimelineId {
    pub fn new(id: u64) -> Self {
        Self(id)
    }
}

impl fmt::Display for TimelineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02}", self.0)
    }
}

/// Branch event for history tracking.
#[derive(Debug, Clone)]
pub struct BranchEvent {
    pub branch_name: String,
    pub arm_kind: BranchKind,
    pub tick: i64,
    pub state_hash: StateHash,
}

/// Result of a VM step.
#[derive(Debug, Clone)]
pub enum StepResult {
    Success,
    ConstraintViolation {
        constraint: String,
        tick: i64,
        value: String,
    },
    Converged {
        into: TimelineId,
        at_tick: i64,
    },
    EndOfTimeline,
}

/// Timeline VM for stepping and replaying verified Veyll timelines.
pub struct TimelineVM {
    timelines: BTreeMap<TimelineId, Timeline>,
}

impl TimelineVM {
    pub fn new() -> Self {
        Self {
            timelines: BTreeMap::new(),
        }
    }

    pub fn from_timelines(timelines: BTreeMap<TimelineId, Timeline>) -> Self {
        Self { timelines }
    }

    /// Replay a timeline up to the tick matching `query` (full hash, 0x prefix, or 0xaaaa..bbbb),
    /// truncating any future ticks and verifying the BLAKE3 hash at that tick.
    pub fn replay_by_query(&self, query: &str) -> Result<(Timeline, i64), String> {
        for timeline in self.timelines.values() {
            for tick in timeline.store.all_ticks() {
                let hash = timeline.store.get_hash(tick);
                if hash.matches_query(query) {
                    let mut replayed = timeline.clone();
                    replayed.store.truncate_after(tick);
                    replayed.current_tick = tick;
                    replayed.branch_history.retain(|ev| ev.tick <= tick);

                    // Re-verify deterministic Merkle root hash integrity
                    let values = replayed.store.get_all_at_tick(tick);
                    let mut tree = MerkleTree::new();
                    for (k, v) in values {
                        tree = tree.insert(&k, v);
                    }
                    let recomputed = tree.root_hash();
                    if recomputed != hash {
                        return Err(format!(
                            "Replay hash mismatch at timeline {} t={}: expected {}, computed {}",
                            timeline.id, tick, hash, recomputed
                        ));
                    }
                    return Ok((replayed, tick));
                }
            }
        }
        Err(format!("No timeline state matches replay hash '{}'", query))
    }

    /// Step forward in a timeline.
    pub fn step_forward(&mut self, timeline_id: TimelineId) -> StepResult {
        if let Some(timeline) = self.timelines.get_mut(&timeline_id) {
            let next_tick = timeline.current_tick + 1;
            if timeline.store.has_tick(next_tick) {
                timeline.current_tick = next_tick;
                StepResult::Success
            } else {
                StepResult::EndOfTimeline
            }
        } else {
            StepResult::EndOfTimeline
        }
    }

    /// Step backward in a timeline (zero-cost reversible lookup).
    pub fn step_backward(&mut self, timeline_id: TimelineId) -> StepResult {
        if let Some(timeline) = self.timelines.get_mut(&timeline_id) {
            if timeline.current_tick > 0 {
                timeline.current_tick -= 1;
                StepResult::Success
            } else {
                StepResult::EndOfTimeline
            }
        } else {
            StepResult::EndOfTimeline
        }
    }

    /// Get a timeline by ID.
    pub fn get_timeline(&self, id: TimelineId) -> Option<&Timeline> {
        self.timelines.get(&id)
    }

    /// Get all timelines.
    pub fn all_timelines(&self) -> Vec<&Timeline> {
        self.timelines.values().collect()
    }
}

impl Default for TimelineVM {
    fn default() -> Self {
        Self::new()
    }
}

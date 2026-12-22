//! Portable `.vyltrace` replay bundle format (v0.3.0).

use crate::merkle::MerkleTree;
use crate::store::StateValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Portable deterministic trace bundle (`.vyltrace`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VylTrace {
    pub schema_version: String,
    pub source_file: String,
    pub canonical_float_mode: String,
    pub timelines: Vec<TraceTimeline>,
    pub pruned: Vec<TracePruned>,
    pub converged: Vec<TraceConverged>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceTimeline {
    pub id: u64,
    pub max_tick: i64,
    pub final_hash: String,
    pub ticks: Vec<TraceTick>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceTick {
    pub tick: i64,
    pub root_hash: String,
    pub values: BTreeMap<String, StateValue>,
    pub branch_event: Option<TraceBranchEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceBranchEvent {
    pub branch_name: String,
    pub arm_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracePruned {
    pub timeline_id: u64,
    pub constraint_name: String,
    pub violation_tick: i64,
    pub violation_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceConverged {
    pub from: u64,
    pub into: u64,
    pub at_tick: i64,
    pub state_hash: String,
}

impl VylTrace {
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Failed to serialize .vyltrace: {}", e))
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("Failed to parse .vyltrace: {}", e))
    }

    /// Recompute the BLAKE3 Merkle root for every tick in every timeline and verify integrity.
    /// Returns the total number of verified ticks on success.
    pub fn verify_integrity(&self) -> Result<usize, String> {
        let mut verified_ticks = 0usize;
        for tl in &self.timelines {
            for tick in &tl.ticks {
                let mut tree = MerkleTree::new();
                for (k, v) in &tick.values {
                    tree = tree.insert(k, v.clone());
                }
                let recomputed = tree.root_hash().to_string();
                if recomputed != tick.root_hash {
                    return Err(format!(
                        "Integrity failure in timeline #{:02} at t={:02}: expected root {}, computed {}",
                        tl.id, tick.tick, tick.root_hash, recomputed
                    ));
                }
                verified_ticks += 1;
            }
            if let Some(last) = tl.ticks.last() {
                if last.root_hash != tl.final_hash {
                    return Err(format!(
                        "Final hash mismatch in timeline #{:02}: expected {}, got {}",
                        tl.id, tl.final_hash, last.root_hash
                    ));
                }
            }
        }
        Ok(verified_ticks)
    }
}

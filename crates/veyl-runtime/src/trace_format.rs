//! Portable `.vyltrace` replay bundle format (v1.0.0).

use crate::merkle::MerkleTree;
use crate::store::StateValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Frozen `.vyltrace` v1.0 wire format schema version.
pub const VYLTRACE_SCHEMA_VERSION: &str = "1.0.0";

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
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize .vyltrace: {}", e))
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("Failed to parse .vyltrace: {}", e))
    }

    /// Validate that `schema_version` is `1.0.0` or a supported `0.3` legacy schema.
    pub fn validate_schema(&self) -> Result<(), String> {
        match self.schema_version.as_str() {
            VYLTRACE_SCHEMA_VERSION | "0.3.0" | "0.3" => Ok(()),
            other => Err(format!(
                "Unsupported .vyltrace schema_version '{}' (expected '{}')",
                other, VYLTRACE_SCHEMA_VERSION
            )),
        }
    }

    /// Upgrade a legacy `0.3` / `0.3.0` `.vyltrace` bundle to `1.0.0` in place.
    /// Returns `true` if `schema_version` was modified.
    pub fn migrate_to_v1(&mut self) -> bool {
        if matches!(self.schema_version.as_str(), "0.3.0" | "0.3") {
            self.schema_version = VYLTRACE_SCHEMA_VERSION.to_string();
            true
        } else {
            false
        }
    }

    /// Recompute the BLAKE3 Merkle root for every tick in every timeline and verify integrity.
    /// Returns the total number of verified ticks on success.
    pub fn verify_integrity(&self) -> Result<usize, String> {
        self.validate_schema()?;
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

    /// Compare two `.vyltrace` bundles and locate the first diverging timeline and tick.
    pub fn diff(&self, other: &VylTrace) -> TraceDiff {
        let max_tl = self.timelines.len().max(other.timelines.len());
        for idx in 0..max_tl {
            match (self.timelines.get(idx), other.timelines.get(idx)) {
                (Some(l), Some(r)) => {
                    if l.id != r.id {
                        return TraceDiff {
                            identical: false,
                            first_diverging_timeline: Some(l.id.min(r.id)),
                            first_diverging_tick: Some(0),
                            left_hash: l.final_hash.clone(),
                            right_hash: r.final_hash.clone(),
                        };
                    }
                    let max_t = l.ticks.len().max(r.ticks.len());
                    for t_idx in 0..max_t {
                        match (l.ticks.get(t_idx), r.ticks.get(t_idx)) {
                            (Some(lt), Some(rt)) => {
                                if lt.root_hash != rt.root_hash || lt.tick != rt.tick {
                                    return TraceDiff {
                                        identical: false,
                                        first_diverging_timeline: Some(l.id),
                                        first_diverging_tick: Some(lt.tick),
                                        left_hash: lt.root_hash.clone(),
                                        right_hash: rt.root_hash.clone(),
                                    };
                                }
                            }
                            (Some(lt), None) => {
                                return TraceDiff {
                                    identical: false,
                                    first_diverging_timeline: Some(l.id),
                                    first_diverging_tick: Some(lt.tick),
                                    left_hash: lt.root_hash.clone(),
                                    right_hash: "<missing>".to_string(),
                                };
                            }
                            (None, Some(rt)) => {
                                return TraceDiff {
                                    identical: false,
                                    first_diverging_timeline: Some(r.id),
                                    first_diverging_tick: Some(rt.tick),
                                    left_hash: "<missing>".to_string(),
                                    right_hash: rt.root_hash.clone(),
                                };
                            }
                            (None, None) => {}
                        }
                    }
                }
                (Some(l), None) => {
                    return TraceDiff {
                        identical: false,
                        first_diverging_timeline: Some(l.id),
                        first_diverging_tick: Some(0),
                        left_hash: l.final_hash.clone(),
                        right_hash: "<missing>".to_string(),
                    };
                }
                (None, Some(r)) => {
                    return TraceDiff {
                        identical: false,
                        first_diverging_timeline: Some(r.id),
                        first_diverging_tick: Some(0),
                        left_hash: "<missing>".to_string(),
                        right_hash: r.final_hash.clone(),
                    };
                }
                (None, None) => {}
            }
        }
        TraceDiff {
            identical: true,
            first_diverging_timeline: None,
            first_diverging_tick: None,
            left_hash: self
                .timelines
                .first()
                .map(|t| t.final_hash.clone())
                .unwrap_or_default(),
            right_hash: other
                .timelines
                .first()
                .map(|t| t.final_hash.clone())
                .unwrap_or_default(),
        }
    }
}

/// Result of diffing two `.vyltrace` bundles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceDiff {
    pub identical: bool,
    pub first_diverging_timeline: Option<u64>,
    pub first_diverging_tick: Option<i64>,
    pub left_hash: String,
    pub right_hash: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vyltrace_diff_identical_and_diverging() {
        let mut t1 = VylTrace {
            schema_version: "0.3".to_string(),
            source_file: "a.vyl".to_string(),
            canonical_float_mode: "ieee754-canonical".to_string(),
            timelines: vec![TraceTimeline {
                id: 1,
                max_tick: 1,
                final_hash: "0xbb".to_string(),
                ticks: vec![
                    TraceTick {
                        tick: 0,
                        root_hash: "0xaa".to_string(),
                        values: BTreeMap::new(),
                        branch_event: None,
                    },
                    TraceTick {
                        tick: 1,
                        root_hash: "0xbb".to_string(),
                        values: BTreeMap::new(),
                        branch_event: None,
                    },
                ],
            }],
            pruned: vec![],
            converged: vec![],
        };
        assert!(t1.diff(&t1).identical);

        let mut t2 = t1.clone();
        t2.timelines[0].ticks[1].root_hash = "0xcc".to_string();
        let d = t1.diff(&t2);
        assert!(!d.identical);
        assert_eq!(d.first_diverging_timeline, Some(1));
        assert_eq!(d.first_diverging_tick, Some(1));
        assert_eq!(d.left_hash, "0xbb");
        assert_eq!(d.right_hash, "0xcc");

        assert!(t1.validate_schema().is_ok());
        assert!(t1.migrate_to_v1());
        assert_eq!(t1.schema_version, VYLTRACE_SCHEMA_VERSION);
        assert!(!t1.migrate_to_v1());
        t2.schema_version = "99.0.0".to_string();
        assert!(t2.validate_schema().is_err());
    }
}

//! Reversible state store with immutable snapshots indexed by (timeline_id, tick).

use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use crate::hash::compute_state_hash;

/// A deterministic cryptographic hash of a timeline's state at a given tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StateHash(pub [u8; 32]);

impl StateHash {
    pub fn new(hash: [u8; 32]) -> Self {
        Self(hash)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn short(&self) -> String {
        format!("0x{}..{}", hex::encode(&self.0[..2]), hex::encode(&self.0[30..]))
    }

    /// Match a user-supplied hash query (full hex, 0x-prefixed, prefix >= 4 chars, or 0xaaaa..bbbb).
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        let q = q.strip_prefix("0x").unwrap_or(&q);
        if q.is_empty() {
            return false;
        }
        let full = hex::encode(self.0);
        if let Some((prefix, suffix)) = q.split_once("..") {
            return !prefix.is_empty()
                && !suffix.is_empty()
                && full.starts_with(prefix)
                && full.ends_with(suffix);
        }
        if q.len() == 64 {
            full == q
        } else if q.len() >= 4 {
            full.starts_with(q)
        } else {
            false
        }
    }
}

impl std::fmt::Display for StateHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x{}", hex::encode(self.0))
    }
}

/// Values stored in the state store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StateValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Unit,
    List(Vec<StateValue>),
    Tuple(Vec<StateValue>),
    Map(BTreeMap<String, StateValue>),
    Struct {
        name: String,
        fields: BTreeMap<String, StateValue>,
    },
    Enum {
        enum_name: String,
        variant: String,
        payload: Vec<StateValue>,
    },
}

impl StateValue {
    pub fn is_truthy(&self) -> bool {
        match self {
            StateValue::Bool(b) => *b,
            StateValue::Int(i) => *i != 0,
            StateValue::Float(fl) => *fl != 0.0,
            StateValue::String(s) => !s.is_empty(),
            StateValue::Unit => false,
            StateValue::List(v) | StateValue::Tuple(v) => !v.is_empty(),
            StateValue::Map(m) => !m.is_empty(),
            StateValue::Struct { .. } | StateValue::Enum { .. } => true,
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            StateValue::Int(i) => i.to_string(),
            StateValue::Float(f) => f.to_string(),
            StateValue::Bool(b) => b.to_string(),
            StateValue::String(s) => s.clone(),
            StateValue::Unit => "()".to_string(),
            StateValue::List(elems) => {
                let s: Vec<String> = elems.iter().map(|e| e.display_string()).collect();
                format!("[{}]", s.join(", "))
            }
            StateValue::Tuple(elems) => {
                let s: Vec<String> = elems.iter().map(|e| e.display_string()).collect();
                format!("({})", s.join(", "))
            }
            StateValue::Map(m) => {
                let s: Vec<String> = m
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.display_string()))
                    .collect();
                format!("Map{{{}}}", s.join(", "))
            }
            StateValue::Struct { name, fields } => {
                let s: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.display_string()))
                    .collect();
                format!("{} {{ {} }}", name, s.join(", "))
            }
            StateValue::Enum {
                enum_name,
                variant,
                payload,
            } => {
                if payload.is_empty() {
                    format!("{}::{}", enum_name, variant)
                } else {
                    let s: Vec<String> = payload.iter().map(|p| p.display_string()).collect();
                    format!("{}::{}({})", enum_name, variant, s.join(", "))
                }
            }
        }
    }
}

impl std::fmt::Display for StateValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display_string())
    }
}

/// State snapshot at a specific tick.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub tick: i64,
    pub values: BTreeMap<String, StateValue>,
    pub hash: StateHash,
}

/// Immutable state store indexed by (state_name, tick).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateStore {
    /// States indexed by name, then by tick
    states: BTreeMap<String, BTreeMap<i64, StateValue>>,
    /// Computed hashes for each tick
    hashes: BTreeMap<i64, StateHash>,
}

impl StateStore {
    pub fn new() -> Self {
        Self {
            states: BTreeMap::new(),
            hashes: BTreeMap::new(),
        }
    }

    /// Set a state value at a specific tick.
    pub fn set_state(&mut self, name: &str, tick: i64, value: StateValue) {
        self.states.entry(name.to_string()).or_default().insert(tick, value);
        // Invalidate hash for this tick
        self.hashes.remove(&tick);
    }

    /// Get a state value at a specific tick.
    pub fn get_state(&self, name: &str, tick: i64) -> Option<StateValue> {
        self.states.get(name)?.get(&tick).cloned()
    }

    /// Get all state values at a specific tick.
    pub fn get_all_at_tick(&self, tick: i64) -> BTreeMap<String, StateValue> {
        let mut result = BTreeMap::new();
        for (name, ticks) in &self.states {
            if let Some(value) = ticks.get(&tick) {
                result.insert(name.clone(), value.clone());
            }
        }
        result
    }

    /// Get the maximum tick that has any state.
    pub fn max_tick(&self) -> i64 {
        self.states.values()
            .flat_map(|ticks| ticks.keys())
            .max()
            .copied()
            .unwrap_or(0)
    }

    /// Get all ticks that have state values.
    pub fn all_ticks(&self) -> Vec<i64> {
        let mut ticks: Vec<i64> = self.states.values()
            .flat_map(|ticks| ticks.keys())
            .cloned()
            .collect();
        ticks.sort();
        ticks.dedup();
        ticks
    }

    /// Compute the deterministic hash for a specific tick.
    pub fn compute_hash(&mut self, tick: i64) -> StateHash {
        if let Some(hash) = self.hashes.get(&tick) {
            return *hash;
        }

        let values = self.get_all_at_tick(tick);
        let hash = compute_state_hash(&values);
        self.hashes.insert(tick, hash);
        hash
    }

    /// Get the hash for a specific tick.
    pub fn get_hash(&self, tick: i64) -> StateHash {
        self.hashes.get(&tick).copied().unwrap_or_else(|| StateHash([0; 32]))
    }

    /// Get a snapshot at a specific tick.
    pub fn snapshot(&mut self, tick: i64) -> StateSnapshot {
        let values = self.get_all_at_tick(tick);
        let hash = self.compute_hash(tick);
        StateSnapshot { tick, values, hash }
    }

    /// Step forward: create a new tick with copied values from previous tick.
    pub fn step_forward(&mut self, from_tick: i64, to_tick: i64) {
        let prev_values = self.get_all_at_tick(from_tick);
        for (name, value) in prev_values {
            self.set_state(&name, to_tick, value);
        }
    }

    /// Step backward: get values from a previous tick (reversible).
    pub fn step_backward(&self, tick: i64) -> BTreeMap<String, StateValue> {
        self.get_all_at_tick(tick)
    }

    /// Compute state diff between two ticks.
    pub fn diff(&self, from_tick: i64, to_tick: i64) -> Vec<(String, Option<StateValue>, Option<StateValue>)> {
        let from_vals = self.get_all_at_tick(from_tick);
        let to_vals = self.get_all_at_tick(to_tick);
        let mut names = std::collections::BTreeSet::new();
        for k in from_vals.keys() { names.insert(k.clone()); }
        for k in to_vals.keys() { names.insert(k.clone()); }

        let mut diffs = Vec::new();
        for name in names {
            let old_v = from_vals.get(&name).cloned();
            let new_v = to_vals.get(&name).cloned();
            if old_v != new_v {
                diffs.push((name, old_v, new_v));
            }
        }
        diffs
    }

    /// Truncate all state and hash history strictly after `tick`.
    pub fn truncate_after(&mut self, tick: i64) {
        for ticks in self.states.values_mut() {
            ticks.retain(|&t, _| t <= tick);
        }
        self.hashes.retain(|&t, _| t <= tick);
    }

    /// Check if a tick exists.
    pub fn has_tick(&self, tick: i64) -> bool {
        self.states.values().any(|ticks| ticks.contains_key(&tick))
    }

    /// Get the number of states.
    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    /// Get all state names.
    pub fn state_names(&self) -> Vec<String> {
        self.states.keys().cloned().collect()
    }
}

impl Default for StateStore {
    fn default() -> Self {
        Self::new()
    }
}
//! DAP / Trace Streaming API for Veyll v0.6.0.
//!
//! Provides programmatic forward/backward stepping (`t <-> t - 1`), conditional
//! constraint and state breakpoints, timeline switching, and deterministic
//! NDJSON trace event streaming for debuggers (`trace`, VS Code DAP).

use crate::store::StateValue;
use crate::trace_format::{TraceConverged, TracePruned, TraceTick, TraceTimeline, VylTrace};
use crate::vm::{Timeline, TimelineId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Comparison operator for conditional state breakpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Breakpoint specification for a Veyll debug session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Breakpoint {
    /// Pause when entering tick `t`.
    AtTick(i64),
    /// Pause whenever the named state variable changes compared to the previous tick.
    OnStateChange(String),
    /// Pause when a named constraint is violated/pruned.
    OnConstraintViolation(String),
    /// Pause when `state <op> value` evaluates to `true`.
    OnStateCondition {
        state: String,
        op: CmpOp,
        value: StateValue,
    },
}

/// A single state difference between two ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateDelta {
    pub state: String,
    pub before: Option<StateValue>,
    pub after: Option<StateValue>,
}

/// Structured trace streaming event (JSON/NDJSON serializable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event")]
pub enum TraceStreamEvent {
    SessionStarted {
        timeline_id: u64,
        max_tick: i64,
        valid_timelines: usize,
        pruned_timelines: usize,
    },
    TickEntered {
        timeline_id: u64,
        tick: i64,
        state_hash: String,
        states: BTreeMap<String, StateValue>,
    },
    StepDiff {
        timeline_id: u64,
        from_tick: i64,
        to_tick: i64,
        direction: String,
        changes: Vec<StateDelta>,
    },
    BreakpointHit {
        timeline_id: u64,
        tick: i64,
        reason: String,
    },
    ConstraintPruned {
        timeline_id: u64,
        tick: i64,
        constraint_name: String,
        value: String,
    },
    TimelineConverged {
        from_timeline: u64,
        into_timeline: u64,
        at_tick: i64,
        state_hash: String,
    },
}

/// Interactive, reversible debug session over a `VylTrace`.
#[derive(Debug, Clone)]
pub struct DebugSession {
    timelines: BTreeMap<u64, TraceTimeline>,
    pruned: Vec<TracePruned>,
    converged: Vec<TraceConverged>,
    active_timeline: u64,
    cursor_idx: usize,
    breakpoints: Vec<Breakpoint>,
}

impl DebugSession {
    /// Create a `DebugSession` from a portable `VylTrace` bundle.
    pub fn from_vyl_trace(trace: VylTrace) -> Result<Self, String> {
        let mut timelines = BTreeMap::new();
        for tl in trace.timelines {
            timelines.insert(tl.id, tl);
        }
        let first_id =
            timelines.keys().next().copied().ok_or_else(|| {
                "Cannot start DebugSession: no valid timelines in trace".to_string()
            })?;
        Ok(Self {
            timelines,
            pruned: trace.pruned,
            converged: trace.converged,
            active_timeline: first_id,
            cursor_idx: 0,
            breakpoints: Vec::new(),
        })
    }

    /// Create a `DebugSession` directly from solved `Timeline`s.
    pub fn from_timelines(
        source_file: &str,
        timelines: &BTreeMap<TimelineId, Timeline>,
        pruned: Vec<TracePruned>,
        converged: Vec<TraceConverged>,
    ) -> Result<Self, String> {
        let mut trace_tls = Vec::with_capacity(timelines.len());
        for (id, tl) in timelines {
            let max_t = tl.store.max_tick();
            let mut store = tl.store.clone();
            let mut ticks = Vec::new();
            for t in 0..=max_t {
                let snap = store.snapshot(t);
                ticks.push(TraceTick {
                    tick: t,
                    root_hash: snap.hash.to_string(),
                    values: snap.values.clone(),
                    branch_event: None,
                });
            }
            let final_hash = ticks
                .last()
                .map(|tk| tk.root_hash.clone())
                .unwrap_or_default();
            trace_tls.push(TraceTimeline {
                id: id.0,
                max_tick: max_t,
                final_hash,
                ticks,
            });
        }
        let trace = VylTrace {
            schema_version: crate::trace_format::VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: source_file.to_string(),
            canonical_float_mode: "ieee754-canonical".to_string(),
            timelines: trace_tls,
            pruned,
            converged,
        };
        Self::from_vyl_trace(trace)
    }

    /// Emit the initial `SessionStarted` event.
    pub fn start_event(&self) -> TraceStreamEvent {
        let max_tick = self.active_trace().map(|tl| tl.max_tick).unwrap_or(0);
        TraceStreamEvent::SessionStarted {
            timeline_id: self.active_timeline,
            max_tick,
            valid_timelines: self.timelines.len(),
            pruned_timelines: self.pruned.len(),
        }
    }

    /// Add a breakpoint to the session.
    pub fn add_breakpoint(&mut self, bp: Breakpoint) {
        self.breakpoints.push(bp);
    }

    /// Remove all breakpoints.
    pub fn clear_breakpoints(&mut self) {
        self.breakpoints.clear();
    }

    /// Return the active timeline ID.
    pub fn current_timeline(&self) -> u64 {
        self.active_timeline
    }

    /// Return the current logical tick `t`.
    pub fn current_tick(&self) -> i64 {
        self.current_tick_entry().map(|tk| tk.tick).unwrap_or(0)
    }

    /// Return the state map at the current `(timeline_id, t)`.
    pub fn current_states(&self) -> Option<&BTreeMap<String, StateValue>> {
        self.current_tick_entry().map(|tk| &tk.values)
    }

    /// Return the Merkle state hash at the current `(timeline_id, t)`.
    pub fn current_hash(&self) -> Option<&str> {
        self.current_tick_entry().map(|tk| tk.root_hash.as_str())
    }

    /// Switch the active timeline ID (resets cursor to `t=0`).
    pub fn switch_timeline(&mut self, id: u64) -> Result<TraceStreamEvent, String> {
        if !self.timelines.contains_key(&id) {
            return Err(format!("Timeline #{:02} not found", id));
        }
        self.active_timeline = id;
        self.cursor_idx = 0;
        let tk = self.current_tick_entry().ok_or("Empty timeline")?;
        Ok(TraceStreamEvent::TickEntered {
            timeline_id: id,
            tick: tk.tick,
            state_hash: tk.root_hash.clone(),
            states: tk.values.clone(),
        })
    }

    /// Step forward (`t -> t + 1`) on the active timeline.
    pub fn step_forward(&mut self) -> Option<Vec<TraceStreamEvent>> {
        let tl = self.timelines.get(&self.active_timeline)?.clone();
        if self.cursor_idx + 1 >= tl.ticks.len() {
            return None;
        }
        let prev = &tl.ticks[self.cursor_idx];
        self.cursor_idx += 1;
        let next = &tl.ticks[self.cursor_idx];
        Some(self.build_step_events(prev, next, "forward"))
    }

    /// Step backward (`t -> t - 1`) on the active timeline (zero-cost reversible step).
    pub fn step_backward(&mut self) -> Option<Vec<TraceStreamEvent>> {
        let tl = self.timelines.get(&self.active_timeline)?.clone();
        if self.cursor_idx == 0 {
            return None;
        }
        let prev = &tl.ticks[self.cursor_idx];
        self.cursor_idx -= 1;
        let next = &tl.ticks[self.cursor_idx];
        Some(self.build_step_events(prev, next, "backward"))
    }

    /// Jump directly to tick `t` on the active timeline.
    pub fn jump_to_tick(&mut self, tick: i64) -> Result<Vec<TraceStreamEvent>, String> {
        let tl = self
            .timelines
            .get(&self.active_timeline)
            .ok_or_else(|| format!("Timeline #{:02} not found", self.active_timeline))?
            .clone();
        let idx = tl
            .ticks
            .iter()
            .position(|tk| tk.tick == tick)
            .ok_or_else(|| format!("Tick t={} not found in timeline #{:02}", tick, tl.id))?;
        let prev = &tl.ticks[self.cursor_idx];
        let dir = if idx >= self.cursor_idx {
            "forward"
        } else {
            "backward"
        };
        self.cursor_idx = idx;
        let next = &tl.ticks[self.cursor_idx];
        Ok(self.build_step_events(prev, next, dir))
    }

    /// Continue stepping forward until a breakpoint hits or the timeline ends.
    pub fn continue_forward(&mut self) -> Vec<TraceStreamEvent> {
        let mut events = Vec::new();
        while let Some(step_evts) = self.step_forward() {
            let hit = step_evts
                .iter()
                .any(|e| matches!(e, TraceStreamEvent::BreakpointHit { .. }));
            events.extend(step_evts);
            if hit {
                break;
            }
        }
        events
    }

    /// Continue stepping backward until a breakpoint hits or `t=0` is reached.
    pub fn reverse_continue(&mut self) -> Vec<TraceStreamEvent> {
        let mut events = Vec::new();
        while let Some(step_evts) = self.step_backward() {
            let hit = step_evts
                .iter()
                .any(|e| matches!(e, TraceStreamEvent::BreakpointHit { .. }));
            events.extend(step_evts);
            if hit {
                break;
            }
        }
        events
    }

    /// Stream the full trace (timelines, diffs, pruned branches, convergences) as deterministic NDJSON.
    pub fn stream_all_ndjson(&self) -> String {
        let mut lines = Vec::new();
        if let Ok(s) = serde_json::to_string(&self.start_event()) {
            lines.push(s);
        }
        for tl in self.timelines.values() {
            for (i, tk) in tl.ticks.iter().enumerate() {
                let entered = TraceStreamEvent::TickEntered {
                    timeline_id: tl.id,
                    tick: tk.tick,
                    state_hash: tk.root_hash.clone(),
                    states: tk.values.clone(),
                };
                if let Ok(s) = serde_json::to_string(&entered) {
                    lines.push(s);
                }
                if i > 0 {
                    let prev = &tl.ticks[i - 1];
                    let diff = TraceStreamEvent::StepDiff {
                        timeline_id: tl.id,
                        from_tick: prev.tick,
                        to_tick: tk.tick,
                        direction: "forward".to_string(),
                        changes: compute_deltas(&prev.values, &tk.values),
                    };
                    if let Ok(s) = serde_json::to_string(&diff) {
                        lines.push(s);
                    }
                    if let Some(reason) = self.check_breakpoints(prev, tk) {
                        let bp_evt = TraceStreamEvent::BreakpointHit {
                            timeline_id: tl.id,
                            tick: tk.tick,
                            reason,
                        };
                        if let Ok(s) = serde_json::to_string(&bp_evt) {
                            lines.push(s);
                        }
                    }
                }
            }
        }
        for p in &self.pruned {
            let evt = TraceStreamEvent::ConstraintPruned {
                timeline_id: p.timeline_id,
                tick: p.violation_tick,
                constraint_name: p.constraint_name.clone(),
                value: p.violation_value.clone(),
            };
            if let Ok(s) = serde_json::to_string(&evt) {
                lines.push(s);
            }
        }
        for c in &self.converged {
            let evt = TraceStreamEvent::TimelineConverged {
                from_timeline: c.from,
                into_timeline: c.into,
                at_tick: c.at_tick,
                state_hash: c.state_hash.clone(),
            };
            if let Ok(s) = serde_json::to_string(&evt) {
                lines.push(s);
            }
        }
        lines.join("\n")
    }

    fn active_trace(&self) -> Option<&TraceTimeline> {
        self.timelines.get(&self.active_timeline)
    }

    fn current_tick_entry(&self) -> Option<&TraceTick> {
        self.active_trace()?.ticks.get(self.cursor_idx)
    }

    fn build_step_events(
        &self,
        prev: &TraceTick,
        next: &TraceTick,
        direction: &str,
    ) -> Vec<TraceStreamEvent> {
        let mut out = vec![
            TraceStreamEvent::TickEntered {
                timeline_id: self.active_timeline,
                tick: next.tick,
                state_hash: next.root_hash.clone(),
                states: next.values.clone(),
            },
            TraceStreamEvent::StepDiff {
                timeline_id: self.active_timeline,
                from_tick: prev.tick,
                to_tick: next.tick,
                direction: direction.to_string(),
                changes: compute_deltas(&prev.values, &next.values),
            },
        ];
        if let Some(reason) = self.check_breakpoints(prev, next) {
            out.push(TraceStreamEvent::BreakpointHit {
                timeline_id: self.active_timeline,
                tick: next.tick,
                reason,
            });
        }
        out
    }

    fn check_breakpoints(&self, prev: &TraceTick, next: &TraceTick) -> Option<String> {
        for bp in &self.breakpoints {
            match bp {
                Breakpoint::AtTick(t) if next.tick == *t => {
                    return Some(format!("AtTick(t={})", t));
                }
                Breakpoint::OnStateChange(name) => {
                    if prev.values.get(name) != next.values.get(name) {
                        return Some(format!("OnStateChange({})", name));
                    }
                }
                Breakpoint::OnConstraintViolation(cname) => {
                    if self.pruned.iter().any(|p| {
                        p.timeline_id == self.active_timeline
                            && p.violation_tick == next.tick
                            && p.constraint_name == *cname
                    }) {
                        return Some(format!("OnConstraintViolation({})", cname));
                    }
                }
                Breakpoint::OnStateCondition { state, op, value } => {
                    if let Some(actual) = next.values.get(state) {
                        if eval_cmp(*op, actual, value) {
                            return Some(format!("OnStateCondition({} {:?} {})", state, op, value));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
}

fn compute_deltas(
    before: &BTreeMap<String, StateValue>,
    after: &BTreeMap<String, StateValue>,
) -> Vec<StateDelta> {
    let mut keys = std::collections::BTreeSet::new();
    for k in before.keys() {
        keys.insert(k.clone());
    }
    for k in after.keys() {
        keys.insert(k.clone());
    }
    let mut deltas = Vec::new();
    for k in keys {
        let b = before.get(&k);
        let a = after.get(&k);
        if b != a {
            deltas.push(StateDelta {
                state: k,
                before: b.cloned(),
                after: a.cloned(),
            });
        }
    }
    deltas
}

fn eval_cmp(op: CmpOp, actual: &StateValue, target: &StateValue) -> bool {
    match (actual, target) {
        (StateValue::Int(a), StateValue::Int(b)) => match op {
            CmpOp::Eq => a == b,
            CmpOp::Ne => a != b,
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
        },
        (StateValue::Float(a), StateValue::Float(b)) => match op {
            CmpOp::Eq => (a - b).abs() < 1e-12,
            CmpOp::Ne => (a - b).abs() >= 1e-12,
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
        },
        _ => match op {
            CmpOp::Eq => actual == target,
            CmpOp::Ne => actual != target,
            _ => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merkle::MerkleTree;

    fn sample_trace() -> VylTrace {
        let mut ticks = Vec::new();
        for (t, bal) in [(0, 1000), (1, 600), (2, 200)] {
            let mut vals = BTreeMap::new();
            vals.insert("Balance".to_string(), StateValue::Int(bal));
            let tree = MerkleTree::new().insert("Balance", StateValue::Int(bal));
            ticks.push(TraceTick {
                tick: t,
                root_hash: tree.root_hash().to_string(),
                values: vals,
                branch_event: None,
            });
        }
        let final_hash = ticks.last().unwrap().root_hash.clone();
        VylTrace {
            schema_version: crate::trace_format::VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: "ledger.vyl".to_string(),
            canonical_float_mode: "ieee754-canonical".to_string(),
            timelines: vec![TraceTimeline {
                id: 1,
                max_tick: 2,
                final_hash,
                ticks,
            }],
            pruned: vec![TracePruned {
                timeline_id: 2,
                constraint_name: "NonNeg".to_string(),
                violation_tick: 2,
                violation_value: "Balance=-50".to_string(),
            }],
            converged: Vec::new(),
        }
    }

    #[test]
    fn test_dap_reversible_stepping_breakpoints_and_ndjson() {
        let mut session = DebugSession::from_vyl_trace(sample_trace()).unwrap();
        assert_eq!(session.current_tick(), 0);
        assert_eq!(
            session.current_states().unwrap().get("Balance"),
            Some(&StateValue::Int(1000))
        );

        session.add_breakpoint(Breakpoint::OnStateCondition {
            state: "Balance".to_string(),
            op: CmpOp::Lt,
            value: StateValue::Int(500),
        });

        let fwd = session.continue_forward();
        assert_eq!(session.current_tick(), 2);
        assert!(fwd
            .iter()
            .any(|e| matches!(e, TraceStreamEvent::BreakpointHit { tick: 2, .. })));

        // Reversible backward step (t=2 -> t=1)
        let back = session.step_backward().unwrap();
        assert_eq!(session.current_tick(), 1);
        assert!(back.iter().any(|e| matches!(
            e,
            TraceStreamEvent::StepDiff {
                from_tick: 2,
                to_tick: 1,
                direction,
                ..
            } if direction == "backward"
        )));

        // NDJSON streaming includes SessionStarted, TickEntered, BreakpointHit, ConstraintPruned
        let ndjson = session.stream_all_ndjson();
        assert!(ndjson.contains("\"event\":\"SessionStarted\""));
        assert!(ndjson.contains("\"event\":\"TickEntered\""));
        assert!(ndjson.contains("\"event\":\"BreakpointHit\""));
        assert!(ndjson.contains("\"event\":\"ConstraintPruned\""));
    }
}

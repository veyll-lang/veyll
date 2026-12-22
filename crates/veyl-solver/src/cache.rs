//! Incremental constraint verification cache keyed by BLAKE3 module fingerprint.

use crate::smt::VerificationReport;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use veyl_hir::HirModule;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SolverCache {
    pub entries: BTreeMap<String, VerificationReport>,
}

/// Compute a deterministic BLAKE3 fingerprint of an HIR module.
pub fn module_fingerprint(module: &HirModule) -> String {
    let bytes = serde_json::to_vec(module).unwrap_or_default();
    let hash = blake3::hash(&bytes);
    format!("0x{}", hex::encode(hash.as_bytes()))
}

impl SolverCache {
    pub fn default_path() -> PathBuf {
        PathBuf::from(".veyll-cache").join("solver-cache.json")
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(cache) = serde_json::from_str(&raw) {
                return cache;
            }
        }
        Self::default()
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn get(&self, key: &str) -> Option<&VerificationReport> {
        self.entries.get(key)
    }

    pub fn insert(&mut self, key: String, report: VerificationReport) {
        self.entries.insert(key, report);
    }
}

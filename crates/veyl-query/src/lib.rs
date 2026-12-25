//! veyl-query — Deterministic incremental query engine with AST/HIR/MIR memoization and early-cutoff.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use veyl_diag::Diagnostic;
use veyl_hir::{lower_module, HirModule};
use veyl_mir::{lower_hir_to_mir, optimize_mir, MirModule, MirOptimizationStats};
use veyl_solver::smt::{verify_module, SmtBackendKind};
use veyl_syntax::ast::Module as AstModule;
use veyl_syntax::parse_file;
use veyl_syntax::span::FileId;

/// Monotonic revision counter bumped whenever any tracked input changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Revision(pub u64);

/// Query cache hit/miss and early-cutoff telemetry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryStats {
    pub ast_hits: usize,
    pub ast_misses: usize,
    pub hir_hits: usize,
    pub hir_misses: usize,
    pub mir_hits: usize,
    pub mir_misses: usize,
    pub early_cutoffs: usize,
}

#[derive(Debug, Clone)]
struct InputEntry {
    file_id: FileId,
    source: Arc<String>,
    content_hash: String,
}

#[derive(Debug, Clone)]
struct AstMemo {
    content_hash: String,
    ast_hash: String,
    module: Arc<AstModule>,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone)]
struct HirMemo {
    ast_hash: String,
    module: Arc<HirModule>,
}

#[derive(Debug, Clone)]
struct MirMemo {
    ast_hash: String,
    mir_hash: String,
    module: Arc<MirModule>,
    opt_stats: MirOptimizationStats,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedQueryCache {
    pub revision: Revision,
    pub stats: QueryStats,
    pub file_hashes: BTreeMap<String, String>,
    pub ast_hashes: BTreeMap<String, String>,
    pub mir_hashes: BTreeMap<String, String>,
}

/// Deterministic Salsa-style incremental query database using `BTreeMap` storage.
#[derive(Debug, Default)]
pub struct QueryDatabase {
    revision: Revision,
    next_file_id: usize,
    inputs: BTreeMap<String, InputEntry>,
    ast_cache: BTreeMap<String, AstMemo>,
    hir_cache: BTreeMap<String, HirMemo>,
    mir_cache: BTreeMap<(String, bool), MirMemo>,
    persisted_ast_hashes: BTreeMap<String, String>,
    persisted_mir_hashes: BTreeMap<String, String>,
    pub stats: QueryStats,
}

impl QueryDatabase {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn stats(&self) -> &QueryStats {
        &self.stats
    }

    pub fn tracked_files(&self) -> Vec<String> {
        self.inputs.keys().cloned().collect()
    }

    fn normalize_key(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    /// Set or update file contents in the database; returns `true` if the BLAKE3 hash changed.
    pub fn set_file_content(&mut self, path: impl AsRef<Path>, source: impl Into<String>) -> bool {
        let key = Self::normalize_key(path.as_ref());
        let src = source.into();
        let content_hash = blake3::hash(src.as_bytes()).to_hex().to_string();
        if let Some(existing) = self.inputs.get(&key) {
            if existing.content_hash == content_hash {
                return false;
            }
        }
        self.revision.0 += 1;
        let file_id = self
            .inputs
            .get(&key)
            .map(|e| e.file_id)
            .unwrap_or_else(|| {
                let id = FileId::new(self.next_file_id);
                self.next_file_id += 1;
                id
            });
        self.inputs.insert(
            key,
            InputEntry {
                file_id,
                source: Arc::new(src),
                content_hash,
            },
        );
        true
    }

    /// Load a `.vyl` file from disk into the query database.
    pub fn load_file_from_disk(&mut self, path: &Path) -> Result<bool, Diagnostic> {
        let src = std::fs::read_to_string(path).map_err(|e| {
            Diagnostic::error(
                format!("Failed to read '{}': {}", path.display(), e),
                veyl_syntax::span::Span::default(),
            )
        })?;
        Ok(self.set_file_content(path, src))
    }

    /// Parse query memoized by file content hash, returning `(AstModule, diagnostics, ast_hash)`.
    pub fn parse_query(
        &mut self,
        path: &Path,
    ) -> Result<(Arc<AstModule>, Vec<Diagnostic>, String), Vec<Diagnostic>> {
        let key = Self::normalize_key(path);
        let input = self.inputs.get(&key).cloned().ok_or_else(|| {
            vec![Diagnostic::error(
                format!("File '{}' not loaded in QueryDatabase", path.display()),
                veyl_syntax::span::Span::default(),
            )]
        })?;

        if let Some(memo) = self.ast_cache.get(&key) {
            if memo.content_hash == input.content_hash {
                self.stats.ast_hits += 1;
                return Ok((
                    Arc::clone(&memo.module),
                    memo.diagnostics.clone(),
                    memo.ast_hash.clone(),
                ));
            }
        }

        self.stats.ast_misses += 1;
        let parsed = parse_file(input.file_id, &input.source);
        let ast_hash = canonical_ast_hash(&parsed.module);
        let module = Arc::new(parsed.module);
        let diagnostics: Vec<Diagnostic> = parsed
            .errors
            .into_iter()
            .map(|d| Diagnostic::error(d.message, d.span).with_file(input.file_id))
            .collect();

        self.persisted_ast_hashes
            .insert(key.clone(), ast_hash.clone());
        self.ast_cache.insert(
            key,
            AstMemo {
                content_hash: input.content_hash,
                ast_hash: ast_hash.clone(),
                module: Arc::clone(&module),
                diagnostics: diagnostics.clone(),
            },
        );

        Ok((module, diagnostics, ast_hash))
    }

    /// HIR lowering query with early-cutoff: if `ast_hash` is unchanged across a comment/whitespace
    /// edit, the cached `HirModule` is reused without re-lowering.
    pub fn hir_query(&mut self, path: &Path) -> Result<Arc<HirModule>, Vec<Diagnostic>> {
        let key = Self::normalize_key(path);
        let (ast, parse_diags, ast_hash) = self.parse_query(path)?;
        if !parse_diags.is_empty() {
            return Err(parse_diags);
        }

        if let Some(memo) = self.hir_cache.get(&key) {
            if memo.ast_hash == ast_hash {
                self.stats.hir_hits += 1;
                self.stats.early_cutoffs += 1;
                return Ok(Arc::clone(&memo.module));
            }
        }

        self.stats.hir_misses += 1;
        let lowered = lower_module((*ast).clone())?;
        let hir = Arc::new(lowered);
        self.hir_cache.insert(
            key,
            HirMemo {
                ast_hash,
                module: Arc::clone(&hir),
            },
        );
        Ok(hir)
    }

    /// MIR lowering (+ optional optimization) query memoized by `(path, ast_hash, optimize)`.
    pub fn mir_query(
        &mut self,
        path: &Path,
        optimize: bool,
    ) -> Result<(Arc<MirModule>, MirOptimizationStats, String), Vec<Diagnostic>> {
        let key = Self::normalize_key(path);
        let (_, parse_diags, ast_hash) = self.parse_query(path)?;
        if !parse_diags.is_empty() {
            return Err(parse_diags);
        }

        if let Some(memo) = self.mir_cache.get(&(key.clone(), optimize)) {
            if memo.ast_hash == ast_hash {
                self.stats.mir_hits += 1;
                return Ok((
                    Arc::clone(&memo.module),
                    memo.opt_stats.clone(),
                    memo.mir_hash.clone(),
                ));
            }
        }

        self.stats.mir_misses += 1;
        let hir = self.hir_query(path)?;
        let mut mir = lower_hir_to_mir(&hir);
        let opt_stats = if optimize {
            let rep = verify_module(&hir, SmtBackendKind::Auto, true).ok();
            optimize_mir(&mut mir, rep.as_ref())
        } else {
            MirOptimizationStats::default()
        };
        let mir_json = serde_json::to_string(&mir).unwrap_or_default();
        let mir_hash = blake3::hash(mir_json.as_bytes()).to_hex().to_string();
        let mir_arc = Arc::new(mir);

        self.persisted_mir_hashes
            .insert(key.clone(), mir_hash.clone());
        self.mir_cache.insert(
            (key, optimize),
            MirMemo {
                ast_hash,
                mir_hash: mir_hash.clone(),
                module: Arc::clone(&mir_arc),
                opt_stats: opt_stats.clone(),
            },
        );

        Ok((mir_arc, opt_stats, mir_hash))
    }

    /// Persist query fingerprints and telemetry to `<cache_dir>/query-db.json`.
    pub fn save_disk_cache(&self, cache_dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(cache_dir)?;
        let file_hashes: BTreeMap<String, String> = self
            .inputs
            .iter()
            .map(|(k, v)| (k.clone(), v.content_hash.clone()))
            .collect();
        let persisted = PersistedQueryCache {
            revision: self.revision,
            stats: self.stats.clone(),
            file_hashes,
            ast_hashes: self.persisted_ast_hashes.clone(),
            mir_hashes: self.persisted_mir_hashes.clone(),
        };
        let out_path = cache_dir.join("query-db.json");
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(&out_path, json)?;
        Ok(out_path)
    }

    /// Load persisted query fingerprints from `<cache_dir>/query-db.json` if present.
    pub fn load_disk_cache(cache_dir: &Path) -> std::io::Result<Option<PersistedQueryCache>> {
        let path = cache_dir.join("query-db.json");
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&path)?;
        let parsed: PersistedQueryCache = serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(Some(parsed))
    }
}

/// Compute a span-normalized BLAKE3 hash of an `AstModule` so comments and whitespace
/// edits do not perturb `ast_hash` (enabling HIR/MIR early-cutoff).
fn canonical_ast_hash(module: &AstModule) -> String {
    fn strip_spans(val: &mut serde_json::Value) {
        match val {
            serde_json::Value::Object(map) => {
                map.remove("span");
                for v in map.values_mut() {
                    strip_spans(v);
                }
            }
            serde_json::Value::Array(arr) => {
                for v in arr.iter_mut() {
                    strip_spans(v);
                }
            }
            _ => {}
        }
    }
    let mut val = serde_json::to_value(module).unwrap_or(serde_json::Value::Null);
    strip_spans(&mut val);
    let canonical = serde_json::to_string(&val).unwrap_or_default();
    blake3::hash(canonical.as_bytes()).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_incremental_cache_hits_and_invalidation() {
        let mut db = QueryDatabase::new();
        let path = Path::new("src/main.vyl");
        let src1 = "state X(t) : Int = 10\nconstraint Pos { forall t: X(t) >= 0 }\n";
        assert!(db.set_file_content(path, src1));
        assert!(!db.set_file_content(path, src1)); // unchanged hash -> no revision bump
        assert_eq!(db.revision(), Revision(1));

        let (_, _, h1) = db.mir_query(path, false).unwrap();
        assert_eq!(db.stats().ast_misses, 1);
        assert_eq!(db.stats().hir_misses, 1);
        assert_eq!(db.stats().mir_misses, 1);

        // Second query hits all caches
        let (_, _, h2) = db.mir_query(path, false).unwrap();
        assert_eq!(h1, h2);
        assert_eq!(db.stats().mir_hits, 1);

        // Semantic change invalidates AST, HIR, and MIR
        let src2 = "state X(t) : Int = 20\nconstraint Pos { forall t: X(t) >= 0 }\n";
        assert!(db.set_file_content(path, src2));
        let (_, _, h3) = db.mir_query(path, false).unwrap();
        assert_ne!(h1, h3);
        assert_eq!(db.stats().ast_misses, 2);
        assert_eq!(db.stats().hir_misses, 2);
        assert_eq!(db.stats().mir_misses, 2);
    }

    #[test]
    fn test_early_cutoff_on_comment_edit() {
        let mut db = QueryDatabase::new();
        let path = Path::new("src/ledger.vyl");
        let src1 = "state Balance(t) : Int = 100\nconstraint NonNeg { forall t: Balance(t) >= 0 }\n";
        db.set_file_content(path, src1);
        let hir1 = db.hir_query(path).unwrap();
        assert_eq!(db.stats().hir_misses, 1);

        // Add leading comment and whitespace — content hash changes, but AST hash is identical!
        let src2 = "// Added documentation comment\n\nstate Balance(t) : Int = 100\nconstraint NonNeg { forall t: Balance(t) >= 0 }\n";
        assert!(db.set_file_content(path, src2));
        let hir2 = db.hir_query(path).unwrap();
        assert!(Arc::ptr_eq(&hir1, &hir2));
        assert_eq!(db.stats().ast_misses, 2);
        assert_eq!(db.stats().hir_misses, 1); // no re-lowering!
        assert_eq!(db.stats().hir_hits, 1);
        assert_eq!(db.stats().early_cutoffs, 1);
    }

    #[test]
    fn test_disk_cache_persistence() {
        let tmp = std::env::temp_dir().join("veyll_query_disk_cache_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let mut db = QueryDatabase::new();
        let p = Path::new("examples/ledger.vyl");
        db.set_file_content(p, "state S(t) : Int = 5\n");
        let _ = db.mir_query(p, true).unwrap();
        let saved = db.save_disk_cache(&tmp).unwrap();
        assert!(saved.exists());

        let loaded = QueryDatabase::load_disk_cache(&tmp).unwrap().unwrap();
        assert_eq!(loaded.revision, Revision(1));
        assert!(loaded.ast_hashes.contains_key("examples/ledger.vyl"));
        assert!(loaded.mir_hashes.contains_key("examples/ledger.vyl"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

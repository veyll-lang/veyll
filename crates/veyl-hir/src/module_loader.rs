//! Multi-file module & `std::*` loader for Veyll v0.2.

use crate::{lower_module, HirModule};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use veyl_diag::{codes, Diagnostic, Label, Severity};
use veyl_syntax::ast::{Item, Module};
use veyl_syntax::parse_file;
use veyl_syntax::span::{FileId, SourceMap, Span};

/// Load a `.vyl` entry file and recursively resolve `mod` and `use` imports.
pub fn load_project_module(entry_path: &Path) -> Result<(HirModule, SourceMap), Vec<Diagnostic>> {
    load_project_module_with_override(entry_path, None)
}

/// Load a `.vyl` entry file using an in-memory `entry_source` buffer (for LSP live editing)
/// while still resolving `std::*`, `mod`, and relative `use` imports from `entry_path`.
pub fn load_project_module_from_source(
    entry_path: &Path,
    entry_source: &str,
) -> Result<(HirModule, SourceMap), Vec<Diagnostic>> {
    load_project_module_with_override(entry_path, Some(entry_source))
}

fn load_project_module_with_override(
    entry_path: &Path,
    entry_override: Option<&str>,
) -> Result<(HirModule, SourceMap), Vec<Diagnostic>> {
    let mut source_map = SourceMap::new();
    let mut visited = BTreeSet::new();
    let mut collected_items = Vec::new();

    let canonical_entry =
        std::fs::canonicalize(entry_path).unwrap_or_else(|_| entry_path.to_path_buf());
    if entry_override.is_none() && !canonical_entry.exists() {
        return Err(vec![Diagnostic::error(
            format!("Failed to locate '{}'", entry_path.display()),
            Span::default(),
        )
        .with_code(codes::MODULE_NOT_FOUND)]);
    }

    load_recursive(
        &canonical_entry,
        &canonical_entry,
        true,
        entry_override,
        &mut source_map,
        &mut visited,
        &mut collected_items,
    )?;

    let merged = Module {
        file_id: FileId::new(0),
        no_prelude: false,
        doc: Vec::new(),
        items: collected_items,
        span: Span::default(),
    };

    let hir = lower_module(merged)?;
    Ok((hir, source_map))
}

fn load_recursive(
    file_path: &Path,
    entry_path: &Path,
    is_entry: bool,
    entry_override: Option<&str>,
    source_map: &mut SourceMap,
    visited: &mut BTreeSet<PathBuf>,
    out_items: &mut Vec<Item>,
) -> Result<(), Vec<Diagnostic>> {
    let canonical = std::fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }

    let source = if is_entry {
        if let Some(buf) = entry_override {
            buf.to_string()
        } else {
            std::fs::read_to_string(&canonical).map_err(|e| {
                vec![Diagnostic::error(
                    format!("Failed to read module '{}': {}", canonical.display(), e),
                    Span::default(),
                )
                .with_code(codes::MODULE_NOT_FOUND)]
            })?
        }
    } else {
        std::fs::read_to_string(&canonical).map_err(|e| {
            vec![Diagnostic::error(
                format!("Failed to read module '{}': {}", canonical.display(), e),
                Span::default(),
            )
            .with_code(codes::MODULE_NOT_FOUND)]
        })?
    };

    let file_id = source_map.add_file(canonical.display().to_string(), source.clone());
    let parsed = parse_file(file_id, &source);
    if !parsed.errors.is_empty() {
        return Err(parsed
            .errors
            .into_iter()
            .map(|d| Diagnostic {
                severity: match d.severity {
                    veyl_syntax::Severity::Error => Severity::Error,
                    veyl_syntax::Severity::Warning => Severity::Warning,
                    veyl_syntax::Severity::Note => Severity::Note,
                },
                code: None,
                message: d.message,
                file_id,
                span: d.span,
                labels: d
                    .labels
                    .into_iter()
                    .map(|l| Label::primary(l.span, l.message))
                    .collect(),
                notes: d.notes,
            })
            .collect());
    }

    if is_entry && !parsed.module.no_prelude {
        if let Some(prelude_path) = resolve_prelude_path(entry_path) {
            let canon_prelude =
                std::fs::canonicalize(&prelude_path).unwrap_or_else(|_| prelude_path.clone());
            if canon_prelude != canonical {
                load_recursive(
                    &canon_prelude,
                    entry_path,
                    false,
                    None,
                    source_map,
                    visited,
                    out_items,
                )?;
            }
        }
    }

    let parent_dir = canonical.parent().unwrap_or_else(|| Path::new("."));
    let mut local_items = Vec::new();

    for item in parsed.module.items {
        match item {
            Item::Mod(m) => {
                let target = resolve_local_mod(parent_dir, &m.name.0).ok_or_else(|| {
                    vec![Diagnostic::error(
                        format!(
                            "Module '{}' not found (looked for {}.vyl or {}/mod.vyl)",
                            m.name.0, m.name.0, m.name.0
                        ),
                        m.span,
                    )
                    .with_file(file_id)
                    .with_code(codes::MODULE_NOT_FOUND)]
                })?;
                load_recursive(
                    &target, entry_path, false, None, source_map, visited, out_items,
                )?;
            }
            Item::Use(u) => {
                if let Some(target) = resolve_use_path(parent_dir, entry_path, &u.path) {
                    load_recursive(
                        &target, entry_path, false, None, source_map, visited, out_items,
                    )?;
                } else {
                    let path_str: Vec<&str> = u.path.iter().map(|i| i.0.as_str()).collect();
                    return Err(vec![Diagnostic::error(
                        format!("Cannot resolve import '{}'", path_str.join("::")),
                        u.span,
                    )
                    .with_file(file_id)
                    .with_code(codes::MODULE_NOT_FOUND)]);
                }
            }
            Item::Test(_) if !is_entry => {
                // Skip unit tests inside imported modules when compiling an entry file
            }
            other => local_items.push(other),
        }
    }

    out_items.extend(local_items);
    Ok(())
}

fn resolve_std_file(entry_path: &Path, file_name: &str) -> Option<PathBuf> {
    if let Ok(std_env) = std::env::var("VEYLL_STD_PATH") {
        let candidate = PathBuf::from(std_env).join(file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let mut cursor = entry_path.parent();
    while let Some(c) = cursor {
        let candidate = c.join("std").join(file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
        cursor = c.parent();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let candidate = exe_dir.join("..").join("std").join(file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
            let sibling = exe_dir.join("std").join(file_name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let candidate = PathBuf::from(home)
            .join(".veyll")
            .join("std")
            .join(file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_prelude_path(entry_path: &Path) -> Option<PathBuf> {
    resolve_std_file(entry_path, "prelude.vyl")
}

fn resolve_local_mod(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(format!("{}.vyl", name));
    if direct.is_file() {
        return Some(direct);
    }
    let nested = dir.join(name).join("mod.vyl");
    if nested.is_file() {
        return Some(nested);
    }
    None
}

fn resolve_use_path(
    dir: &Path,
    entry_path: &Path,
    path: &[veyl_syntax::ast::Ident],
) -> Option<PathBuf> {
    if path.is_empty() {
        return None;
    }
    if path[0].0 == "std" && path.len() >= 2 {
        let file_name = format!("{}.vyl", path[1].0);
        return resolve_std_file(entry_path, &file_name);
    }

    // Relative module path: `use foo::bar` -> `<dir>/foo.vyl` or `<dir>/foo/bar.vyl`
    if path.len() == 1 {
        return resolve_local_mod(dir, &path[0].0);
    }
    let mut cur = dir.to_path_buf();
    for seg in &path[..path.len() - 1] {
        let as_file = cur.join(format!("{}.vyl", seg.0));
        if as_file.is_file() {
            return Some(as_file);
        }
        cur = cur.join(&seg.0);
    }
    resolve_local_mod(&cur, &path[path.len() - 1].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grouped_std_use_import_loads_module() {
        let temp_dir = std::env::temp_dir().join(format!("veyll_use_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let entry = temp_dir.join("main.vyl");
        std::fs::write(
            &entry,
            "use std::math::{clamp, Pi}\n\ntest grouped {\n  assert clamp(12, 0, 10) == 10\n}\n",
        )
        .unwrap();

        let std_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("std");
        std::env::set_var("VEYLL_STD_PATH", &std_dir);

        let (hir, _) = load_project_module(&entry).expect("grouped use should load std::math");
        assert!(hir.functions.iter().any(|f| f.name == "clamp"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_auto_prelude_and_no_prelude_directive() {
        let temp_dir =
            std::env::temp_dir().join(format!("veyll_prelude_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let std_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("std");
        std::env::set_var("VEYLL_STD_PATH", &std_dir);

        let with_prelude = temp_dir.join("with_prelude.vyl");
        std::fs::write(&with_prelude, "test p {\n  assert id_int(7) == 7\n}\n").unwrap();
        let (hir_with, _) = load_project_module(&with_prelude).expect("auto-prelude should load");
        assert!(hir_with.functions.iter().any(|f| f.name == "id_int"));

        let without_prelude = temp_dir.join("without_prelude.vyl");
        std::fs::write(
            &without_prelude,
            "#![no_prelude]\ntest np {\n  assert 1 == 1\n}\n",
        )
        .unwrap();
        let (hir_without, _) =
            load_project_module(&without_prelude).expect("no_prelude should load");
        assert!(!hir_without.functions.iter().any(|f| f.name == "id_int"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}

//! Manifest (`veyl.toml`) and deterministic lockfile (`veyl.lock`) resolver for Veyll v0.6.0.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Parsed `veyl.toml` project manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VeylManifest {
    pub package: PackageMeta,
    #[serde(default)]
    pub dependencies: BTreeMap<String, DependencySpec>,
    #[serde(default)]
    pub constraints: BTreeMap<String, String>,
    #[serde(default)]
    pub workspace: Option<WorkspaceSection>,
}

/// Optional `[workspace]` section in `veyl.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WorkspaceSection {
    #[serde(default)]
    pub members: Vec<String>,
}

/// Flexible manifest allowing workspace-only `veyl.toml` without `[package]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceOrPackageManifest {
    pub package: Option<PackageMeta>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, DependencySpec>,
    #[serde(default)]
    pub constraints: BTreeMap<String, String>,
    #[serde(default)]
    pub workspace: Option<WorkspaceSection>,
}

/// Package metadata section `[package]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageMeta {
    pub name: String,
    pub version: String,
    #[serde(default = "default_edition")]
    pub edition: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub class: Option<String>,
}

/// Load a `veyl.toml` that may define `[package]`, `[workspace]`, or both.
pub fn load_workspace_manifest(
    project_dir: &Path,
) -> Result<WorkspaceOrPackageManifest, Vec<String>> {
    let manifest_path = project_dir.join("veyl.toml");
    let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
        vec![format!(
            "Failed to read manifest '{}': {}",
            manifest_path.display(),
            e
        )]
    })?;
    toml::from_str::<WorkspaceOrPackageManifest>(&raw).map_err(|e| {
        vec![format!(
            "Invalid manifest '{}': {}",
            manifest_path.display(),
            e
        )]
    })
}

fn default_edition() -> String {
    "2026".to_string()
}

/// Dependency specification in `[dependencies]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum DependencySpec {
    Version(String),
    Detailed(DetailedDependency),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetailedDependency {
    #[serde(default = "default_version_req")]
    pub version: String,
    pub path: Option<String>,
    #[serde(default)]
    pub required_constraints: Vec<String>,
}

fn default_version_req() -> String {
    "0.1.0".to_string()
}

/// Deterministic `veyl.lock` lockfile format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VeylLockfile {
    pub version: u32,
    pub root_package: String,
    pub root_checksum: String,
    pub packages: BTreeMap<String, LockedPackage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub source: String,
    pub checksum: String,
    pub exported_constraints: Vec<String>,
    pub dependencies: Vec<String>,
}

/// Load and parse `veyl.toml` from `project_dir`.
pub fn load_manifest(project_dir: &Path) -> Result<VeylManifest, Vec<String>> {
    let manifest_path = project_dir.join("veyl.toml");
    let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
        vec![format!(
            "Failed to read manifest '{}': {}",
            manifest_path.display(),
            e
        )]
    })?;
    toml::from_str::<VeylManifest>(&raw).map_err(|e| {
        vec![format!(
            "Invalid TOML in '{}': {}",
            manifest_path.display(),
            e
        )]
    })
}

/// Resolve `veyl.toml` and all transitive dependencies into a deterministic `VylLockfile`.
pub fn resolve_manifest(project_dir: &Path) -> Result<VeylLockfile, Vec<String>> {
    let root_manifest = load_manifest(project_dir)?;
    let canon_root =
        std::fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    let root_checksum = compute_package_checksum(&canon_root)?;

    let mut packages = BTreeMap::new();
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    visiting.insert(canon_root.clone());

    for (dep_name, dep_spec) in &root_manifest.dependencies {
        resolve_dep(
            dep_name,
            dep_spec,
            &canon_root,
            &mut visiting,
            &mut visited,
            &mut packages,
        )?;
    }

    Ok(VeylLockfile {
        version: 1,
        root_package: format!(
            "{}@{}",
            root_manifest.package.name, root_manifest.package.version
        ),
        root_checksum,
        packages,
    })
}

fn resolve_dep(
    dep_name: &str,
    spec: &DependencySpec,
    parent_dir: &Path,
    visiting: &mut BTreeSet<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
    packages: &mut BTreeMap<String, LockedPackage>,
) -> Result<(), Vec<String>> {
    match spec {
        DependencySpec::Version(ver) => {
            packages.insert(
                dep_name.to_string(),
                LockedPackage {
                    name: dep_name.to_string(),
                    version: ver.clone(),
                    source: "registry+https://loom.veyll.org".to_string(),
                    checksum: blake3_hex(format!("{}@{}", dep_name, ver).as_bytes()),
                    exported_constraints: Vec::new(),
                    dependencies: Vec::new(),
                },
            );
            Ok(())
        }
        DependencySpec::Detailed(det) => {
            if let Some(rel_path) = &det.path {
                let dep_dir = parent_dir.join(rel_path);
                let canon_dep = std::fs::canonicalize(&dep_dir).map_err(|e| {
                    vec![format!(
                        "Dependency '{}' path '{}' not found: {}",
                        dep_name,
                        dep_dir.display(),
                        e
                    )]
                })?;

                if visiting.contains(&canon_dep) {
                    return Err(vec![format!(
                        "Dependency cycle detected involving '{}' ({})",
                        dep_name,
                        canon_dep.display()
                    )]);
                }
                if visited.contains(&canon_dep) {
                    return Ok(());
                }

                visiting.insert(canon_dep.clone());
                let dep_manifest = load_manifest(&canon_dep)?;
                let checksum = compute_package_checksum(&canon_dep)?;
                let mut exported = collect_declared_constraints(&canon_dep);
                for c in dep_manifest.constraints.keys() {
                    exported.insert(c.clone());
                }

                // Verify required_constraints compatibility
                for req in &det.required_constraints {
                    if !exported.contains(req) {
                        return Err(vec![format!(
                            "Constraint compatibility error: '{}' requires constraint '{}' which is not exported by '{}'",
                            dep_name, req, dep_manifest.package.name
                        )]);
                    }
                }

                let mut sub_deps = Vec::new();
                for (sub_name, sub_spec) in &dep_manifest.dependencies {
                    sub_deps.push(sub_name.clone());
                    resolve_dep(sub_name, sub_spec, &canon_dep, visiting, visited, packages)?;
                }

                visiting.remove(&canon_dep);
                visited.insert(canon_dep.clone());

                packages.insert(
                    dep_name.to_string(),
                    LockedPackage {
                        name: dep_manifest.package.name,
                        version: dep_manifest.package.version,
                        source: format!("path+{}", rel_path),
                        checksum,
                        exported_constraints: exported.into_iter().collect(),
                        dependencies: sub_deps,
                    },
                );
                Ok(())
            } else {
                packages.insert(
                    dep_name.to_string(),
                    LockedPackage {
                        name: dep_name.to_string(),
                        version: det.version.clone(),
                        source: "registry+https://loom.veyll.org".to_string(),
                        checksum: blake3_hex(format!("{}@{}", dep_name, det.version).as_bytes()),
                        exported_constraints: det.required_constraints.clone(),
                        dependencies: Vec::new(),
                    },
                );
                Ok(())
            }
        }
    }
}

/// Write a `VeylLockfile` to `lock_path` in deterministic TOML format.
pub fn write_lockfile(lock_path: &Path, lock: &VeylLockfile) -> Result<(), Vec<String>> {
    let header = "# This file is automatically @generated by veyl lock.\n# Deterministic BLAKE3 lockfile — do not edit by hand.\n\n";
    let body = toml::to_string_pretty(lock)
        .map_err(|e| vec![format!("Failed to serialize veyl.lock: {}", e)])?;
    std::fs::write(lock_path, format!("{}{}", header, body))
        .map_err(|e| vec![format!("Failed to write '{}': {}", lock_path.display(), e)])
}

/// Verify an existing `veyl.lock` against `veyl.toml` and current package sources.
pub fn verify_lockfile(project_dir: &Path) -> Result<VeylLockfile, Vec<String>> {
    let lock_path = project_dir.join("veyl.lock");
    let raw = std::fs::read_to_string(&lock_path).map_err(|e| {
        vec![format!(
            "Failed to read lockfile '{}': {} (run `veyl lock` first)",
            lock_path.display(),
            e
        )]
    })?;
    let existing: VeylLockfile = toml::from_str(&raw).map_err(|e| {
        vec![format!(
            "Invalid veyl.lock '{}': {}",
            lock_path.display(),
            e
        )]
    })?;
    let fresh = resolve_manifest(project_dir)?;
    if existing != fresh {
        return Err(vec![format!(
            "Lockfile drift detected in '{}': root or dependency checksums do not match `veyl.toml`",
            lock_path.display()
        )]);
    }
    Ok(existing)
}

fn compute_package_checksum(dir: &Path) -> Result<String, Vec<String>> {
    let mut files = BTreeSet::new();
    for entry in WalkDir::new(dir).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.is_file() {
            let is_vyl = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "vyl" | "vylspec" | "vyltest"));
            let is_manifest = p.file_name().and_then(|n| n.to_str()) == Some("veyl.toml");
            if is_vyl || is_manifest {
                if let Ok(rel) = p.strip_prefix(dir) {
                    files.insert(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut hasher = blake3::Hasher::new();
    for rel in files {
        let full = dir.join(&rel);
        let bytes = std::fs::read(&full)
            .map_err(|e| vec![format!("Failed to read '{}': {}", full.display(), e)])?;
        hasher.update(&(rel.len() as u64).to_le_bytes());
        hasher.update(rel.as_bytes());
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(format!("0x{}", hex::encode(hasher.finalize().as_bytes())))
}

fn collect_declared_constraints(dir: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for entry in WalkDir::new(dir).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("vyl") {
            if let Ok(src) = std::fs::read_to_string(p) {
                let parsed = veyl_syntax::parse_file(veyl_syntax::span::FileId::new(0), &src);
                for item in parsed.module.items {
                    if let veyl_syntax::ast::Item::Constraint(c) = item {
                        names.insert(c.name.0);
                    }
                }
            }
        }
    }
    names
}

fn blake3_hex(bytes: &[u8]) -> String {
    format!("0x{}", hex::encode(blake3::hash(bytes).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_resolution_constraints_and_tamper_detection() {
        let base = std::env::temp_dir().join(format!("veyll_manifest_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app_dir = base.join("app");
        let dep_dir = base.join("shared-ledger");
        std::fs::create_dir_all(app_dir.join("src")).unwrap();
        std::fs::create_dir_all(dep_dir.join("src")).unwrap();

        std::fs::write(
            dep_dir.join("veyl.toml"),
            "[package]\nname = \"shared-ledger\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dep_dir.join("src/lib.vyl"),
            "state Bal(t) : Int = 0\nconstraint NonNeg { forall t: Bal(t) >= 0 }\n",
        )
        .unwrap();

        std::fs::write(
            app_dir.join("veyl.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared-ledger = { version = \"0.1.0\", path = \"../shared-ledger\", required_constraints = [\"NonNeg\"] }\n",
        )
        .unwrap();
        std::fs::write(app_dir.join("src/main.vyl"), "state X(t) : Int = 1\n").unwrap();

        let lock = resolve_manifest(&app_dir).expect("manifest resolution should succeed");
        assert!(lock.packages.contains_key("shared-ledger"));
        assert!(lock.packages["shared-ledger"]
            .exported_constraints
            .contains(&"NonNeg".to_string()));

        let lock_path = app_dir.join("veyl.lock");
        write_lockfile(&lock_path, &lock).unwrap();
        assert!(verify_lockfile(&app_dir).is_ok());

        // Modify source and ensure verify_lockfile detects drift
        std::fs::write(app_dir.join("src/main.vyl"), "state X(t) : Int = 2\n").unwrap();
        assert!(verify_lockfile(&app_dir).is_err());

        // Missing required constraint fails compatibility check
        std::fs::write(
            app_dir.join("veyl.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared-ledger = { version = \"0.1.0\", path = \"../shared-ledger\", required_constraints = [\"MissingInv\"] }\n",
        )
        .unwrap();
        assert!(resolve_manifest(&app_dir).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}

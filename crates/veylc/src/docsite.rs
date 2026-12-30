//! Local, offline-first, interactive, scroll-animated HTML documentation generator (`veyl doc`).

use crate::check_file_with_options;
use crate::manifest::{load_workspace_manifest, DependencySpec, WorkspaceOrPackageManifest};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use veyl_hir::{
    lower_module, BranchKind, HirBinaryOp, HirExpr, HirLiteral, HirModule, HirTemporalIndex,
    HirUnaryOp, Quantifier,
};
use veyl_solver::SolverLimits;
use veyl_syntax::ast::{Item as AstItem, Module as AstModule};
use veyl_syntax::parse_file;
use veyl_syntax::span::FileId;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct DocSiteOptions {
    pub out_dir: PathBuf,
    pub workspace: bool,
    pub no_deps: bool,
    pub document_private_items: bool,
    pub check_links: bool,
    pub run_doc_tests: bool,
}

impl Default for DocSiteOptions {
    fn default() -> Self {
        Self {
            out_dir: PathBuf::from("target/doc"),
            workspace: false,
            no_deps: false,
            document_private_items: false,
            check_links: false,
            run_doc_tests: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DocSiteReport {
    pub out_dir: PathBuf,
    pub root_index: PathBuf,
    pub packages: Vec<String>,
    pub pages_generated: usize,
    pub items_documented: usize,
    pub broken_links: Vec<String>,
    pub doc_tests_passed: usize,
    pub doc_tests_failed: usize,
}

#[derive(Debug, Clone)]
struct PackageData {
    name: String,
    version: String,
    class_badge: String,
    description: String,
    modules: BTreeMap<String, ModuleData>,
}

#[derive(Debug, Clone)]
struct ModuleData {
    name: String,
    rel_source: String,
    source_text: String,
    doc: Vec<String>,
    items: Vec<DocItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    State,
    Const,
    Struct,
    Enum,
    Trait,
    Constraint,
    Invariant,
    Branch,
    Function,
}

impl ItemKind {
    fn filter_tag(self) -> &'static str {
        match self {
            ItemKind::State => "state",
            ItemKind::Const => "const",
            ItemKind::Struct | ItemKind::Enum | ItemKind::Trait => "type",
            ItemKind::Constraint => "constraint",
            ItemKind::Invariant => "invariant",
            ItemKind::Branch => "branch",
            ItemKind::Function => "fn",
        }
    }

    fn badge_label(self) -> &'static str {
        match self {
            ItemKind::State => "state",
            ItemKind::Const => "const",
            ItemKind::Struct => "struct",
            ItemKind::Enum => "enum",
            ItemKind::Trait => "trait",
            ItemKind::Constraint => "constraint",
            ItemKind::Invariant => "invariant",
            ItemKind::Branch => "branch",
            ItemKind::Function => "fn",
        }
    }
}

#[derive(Debug, Clone)]
struct ConstraintMeta {
    quantifier: String,
    temporal_param: String,
    formula: String,
    linked_states: Vec<String>,
    explanation: String,
}

#[derive(Debug, Clone)]
struct DocItem {
    name: String,
    kind: ItemKind,
    is_pub: bool,
    signature_plain: String,
    doc: Vec<String>,
    line: usize,
    constraint_meta: Option<ConstraintMeta>,
}

#[derive(Debug, Clone, Serialize)]
struct SearchEntry {
    name: String,
    kind: String,
    module: String,
    package: String,
    href: String,
    summary: String,
}

/// Build an offline, interactive, deterministic documentation site for a `.vyl` file, package, or workspace.
pub fn build_doc_site(entry_path: &Path, opts: &DocSiteOptions) -> Result<DocSiteReport, String> {
    let packages = collect_packages(entry_path, opts)?;
    if packages.is_empty() {
        return Err(format!(
            "No Veyll packages or .vyl modules found at '{}'",
            entry_path.display()
        ));
    }

    std::fs::create_dir_all(&opts.out_dir).map_err(|e| {
        format!(
            "Failed to create output dir '{}': {}",
            opts.out_dir.display(),
            e
        )
    })?;
    let assets_dir = opts.out_dir.join("assets");
    std::fs::create_dir_all(&assets_dir)
        .map_err(|e| format!("Failed to create assets dir: {}", e))?;

    std::fs::write(assets_dir.join("veyll-doc.css"), DOC_CSS)
        .map_err(|e| format!("Failed to write CSS: {}", e))?;
    std::fs::write(assets_dir.join("veyll-doc.js"), DOC_JS)
        .map_err(|e| format!("Failed to write JS: {}", e))?;

    // Deterministic symbol index for intra-doc links & signature type links
    let mut symbol_targets: BTreeMap<String, String> = BTreeMap::new();
    let mut search_entries: Vec<SearchEntry> = Vec::new();
    for pkg in packages.values() {
        for m in pkg.modules.values() {
            let mod_href = format!("{}/{}.html", pkg.name, sanitize_mod_filename(&m.name));
            symbol_targets
                .entry(m.name.clone())
                .or_insert_with(|| mod_href.clone());
            symbol_targets
                .entry(format!("{}::{}", pkg.name, m.name))
                .or_insert_with(|| mod_href.clone());

            let mod_summary = first_summary_line(&m.doc);
            search_entries.push(SearchEntry {
                name: m.name.clone(),
                kind: "mod".to_string(),
                module: m.name.clone(),
                package: pkg.name.clone(),
                href: mod_href.clone(),
                summary: mod_summary,
            });

            for item in &m.items {
                let anchor = format!("{}-{}", item.kind.badge_label(), item.name);
                let href = format!("{}#{}", mod_href, anchor);
                symbol_targets
                    .entry(item.name.clone())
                    .or_insert_with(|| href.clone());
                symbol_targets
                    .entry(format!("{}::{}", m.name, item.name))
                    .or_insert_with(|| href.clone());
                search_entries.push(SearchEntry {
                    name: item.name.clone(),
                    kind: item.kind.filter_tag().to_string(),
                    module: m.name.clone(),
                    package: pkg.name.clone(),
                    href,
                    summary: first_summary_line(&item.doc),
                });
            }
        }
    }
    search_entries.sort_by(|a, b| {
        a.package
            .cmp(&b.package)
            .then_with(|| a.module.cmp(&b.module))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.kind.cmp(&b.kind))
    });

    let search_json = serde_json::to_string_pretty(&search_entries)
        .map_err(|e| format!("Failed to serialize search index: {}", e))?;
    std::fs::write(opts.out_dir.join("search-index.json"), &search_json)
        .map_err(|e| format!("Failed to write search-index.json: {}", e))?;
    std::fs::write(
        opts.out_dir.join("search-index.js"),
        format!("window.__VEYLL_SEARCH_INDEX__ = {};\n", search_json),
    )
    .map_err(|e| format!("Failed to write search-index.js: {}", e))?;

    let mut broken_links_set: BTreeSet<String> = BTreeSet::new();
    let mut pages_generated = 0usize;
    let mut items_documented = 0usize;
    let mut doc_tests_passed = 0usize;
    let mut doc_tests_failed = 0usize;

    // Generate package pages, module pages, and line-numbered source pages
    for pkg in packages.values() {
        let pkg_dir = opts.out_dir.join(&pkg.name);
        let src_dir = opts.out_dir.join("src").join(&pkg.name);
        std::fs::create_dir_all(&pkg_dir)
            .map_err(|e| format!("Failed to create pkg doc dir: {}", e))?;
        std::fs::create_dir_all(&src_dir)
            .map_err(|e| format!("Failed to create src doc dir: {}", e))?;

        let pkg_html = render_package_index(
            pkg,
            &packages,
            &symbol_targets,
            &mut broken_links_set,
            opts.check_links,
        );
        std::fs::write(pkg_dir.join("index.html"), pkg_html)
            .map_err(|e| format!("Failed to write package index: {}", e))?;
        pages_generated += 1;

        for m in pkg.modules.values() {
            items_documented += m.items.len();

            if opts.run_doc_tests {
                let mut blocks = extract_vyl_doc_blocks(&m.doc);
                for it in &m.items {
                    blocks.extend(extract_vyl_doc_blocks(&it.doc));
                }
                for (idx, code) in blocks.into_iter().enumerate() {
                    if run_doc_code_example(&pkg.name, &m.name, idx, &code) {
                        doc_tests_passed += 1;
                    } else {
                        doc_tests_failed += 1;
                    }
                }
            }

            let src_filename = format!("{}.html", sanitize_mod_filename(&m.rel_source));
            let src_html = render_source_page(pkg, m);
            std::fs::write(src_dir.join(&src_filename), src_html)
                .map_err(|e| format!("Failed to write source page: {}", e))?;
            pages_generated += 1;

            let mod_html = render_module_page(
                pkg,
                m,
                &src_filename,
                &symbol_targets,
                &mut broken_links_set,
                opts.check_links,
            );
            let mod_filename = format!("{}.html", sanitize_mod_filename(&m.name));
            std::fs::write(pkg_dir.join(mod_filename), mod_html)
                .map_err(|e| format!("Failed to write module page: {}", e))?;
            pages_generated += 1;
        }
    }

    let root_index = if opts.workspace || packages.len() > 1 {
        let root_html = render_workspace_root_index(&packages);
        let p = opts.out_dir.join("index.html");
        std::fs::write(&p, root_html)
            .map_err(|e| format!("Failed to write root index.html: {}", e))?;
        pages_generated += 1;
        p
    } else {
        let first_pkg = packages.values().next().unwrap();
        let redirect_html = format!(
            "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0; url=./{}/index.html\"><title>{} — Veyll Docs</title></head><body><p>Redirecting to <a href=\"./{}/index.html\">{}</a>...</p></body></html>\n",
            escape_html(&first_pkg.name),
            escape_html(&first_pkg.name),
            escape_html(&first_pkg.name),
            escape_html(&first_pkg.name),
        );
        std::fs::write(opts.out_dir.join("index.html"), redirect_html)
            .map_err(|e| format!("Failed to write root redirect: {}", e))?;
        pages_generated += 1;
        opts.out_dir.join(&first_pkg.name).join("index.html")
    };

    Ok(DocSiteReport {
        out_dir: opts.out_dir.clone(),
        root_index,
        packages: packages.keys().cloned().collect(),
        pages_generated,
        items_documented,
        broken_links: broken_links_set.into_iter().collect(),
        doc_tests_passed,
        doc_tests_failed,
    })
}

fn collect_packages(
    entry_path: &Path,
    opts: &DocSiteOptions,
) -> Result<BTreeMap<String, PackageData>, String> {
    let mut packages = BTreeMap::new();

    if entry_path.is_file() {
        let pkg_name = entry_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("module")
            .to_string();
        let parent = entry_path.parent().unwrap_or_else(|| Path::new("."));
        let mod_data = load_single_file_module(entry_path, parent, opts.document_private_items)?;
        let mut modules = BTreeMap::new();
        modules.insert(mod_data.name.clone(), mod_data);
        packages.insert(
            pkg_name.clone(),
            PackageData {
                name: pkg_name,
                version: "1.0.0".to_string(),
                class_badge: "Knot".to_string(),
                description: "Single-module documentation".to_string(),
                modules,
            },
        );
        return Ok(packages);
    }

    let manifest_path = entry_path.join("veyl.toml");
    if manifest_path.exists() {
        let ws = load_workspace_manifest(entry_path).map_err(|e| e.join("\n"))?;
        if opts.workspace {
            if let Some(ref wsec) = ws.workspace {
                for member in &wsec.members {
                    let member_dir = entry_path.join(member);
                    if member_dir.join("veyl.toml").exists() {
                        load_package_tree(&member_dir, opts, &mut packages, true)?;
                    }
                }
            }
        }
        if ws.package.is_some() {
            load_package_tree(entry_path, opts, &mut packages, opts.workspace)?;
        }
        if packages.is_empty() && ws.workspace.is_some() {
            if let Some(ref wsec) = ws.workspace {
                for member in &wsec.members {
                    let member_dir = entry_path.join(member);
                    if member_dir.join("veyl.toml").exists() {
                        load_package_tree(&member_dir, opts, &mut packages, true)?;
                    }
                }
            }
        }
    } else {
        // Directory without veyl.toml (e.g. `std/` or `examples/`)
        let pkg_name = entry_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("veyll_pkg")
            .to_string();
        let modules = scan_directory_modules(entry_path, opts.document_private_items)?;
        packages.insert(
            pkg_name.clone(),
            PackageData {
                name: pkg_name,
                version: env!("CARGO_PKG_VERSION").to_string(),
                class_badge: "Strand".to_string(),
                description: format!("Local modules in `{}`", entry_path.display()),
                modules,
            },
        );
    }

    Ok(packages)
}

fn infer_class_badge(manifest: &WorkspaceOrPackageManifest, is_workspace: bool) -> String {
    if let Some(ref pkg) = manifest.package {
        if let Some(ref explicit) = pkg.class {
            return explicit.clone();
        }
    }
    if is_workspace || manifest.workspace.is_some() {
        "Weave".to_string()
    } else if !manifest.dependencies.is_empty() {
        "Strand".to_string()
    } else {
        "Knot".to_string()
    }
}

fn load_package_tree(
    pkg_dir: &Path,
    opts: &DocSiteOptions,
    out: &mut BTreeMap<String, PackageData>,
    is_workspace: bool,
) -> Result<(), String> {
    let manifest = load_workspace_manifest(pkg_dir).map_err(|e| e.join("\n"))?;
    let Some(ref pkg_meta) = manifest.package else {
        return Ok(());
    };
    if out.contains_key(&pkg_meta.name) {
        return Ok(());
    }

    let modules = scan_directory_modules(pkg_dir, opts.document_private_items)?;
    let class_badge = infer_class_badge(&manifest, is_workspace);
    out.insert(
        pkg_meta.name.clone(),
        PackageData {
            name: pkg_meta.name.clone(),
            version: pkg_meta.version.clone(),
            class_badge,
            description: pkg_meta.description.clone(),
            modules,
        },
    );

    if !opts.no_deps {
        for dep_spec in manifest.dependencies.values() {
            if let DependencySpec::Detailed(det) = dep_spec {
                if let Some(ref rel_path) = det.path {
                    let dep_dir = pkg_dir.join(rel_path);
                    if dep_dir.join("veyl.toml").exists() {
                        load_package_tree(&dep_dir, opts, out, is_workspace)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn scan_directory_modules(
    root: &Path,
    include_private: bool,
) -> Result<BTreeMap<String, ModuleData>, String> {
    let mut modules = BTreeMap::new();
    let src_root = if root.join("src").is_dir() {
        root.join("src")
    } else {
        root.to_path_buf()
    };

    for entry in WalkDir::new(&src_root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_str().unwrap_or("");
            name != "target" && name != ".git" && name != "tests"
        })
    {
        let entry = entry.map_err(|e| format!("Walk error: {}", e))?;
        if entry.file_type().is_file()
            && entry.path().extension().and_then(|e| e.to_str()) == Some("vyl")
        {
            let m = load_single_file_module(entry.path(), root, include_private)?;
            modules.insert(m.name.clone(), m);
        }
    }
    Ok(modules)
}

fn load_single_file_module(
    file_path: &Path,
    base_dir: &Path,
    include_private: bool,
) -> Result<ModuleData, String> {
    let source_text = std::fs::read_to_string(file_path)
        .map_err(|e| format!("Failed to read '{}': {}", file_path.display(), e))?;
    let rel = file_path
        .strip_prefix(base_dir)
        .unwrap_or(file_path)
        .display()
        .to_string()
        .replace('\\', "/");
    let mod_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module")
        .to_string();

    let parsed = parse_file(FileId::new(0), &source_text);
    let doc = parsed.module.doc.clone();

    let items = if let Ok(hir) = lower_module(parsed.module.clone()) {
        extract_items_from_hir(&hir, include_private)
    } else {
        extract_items_from_ast(&parsed.module, include_private)
    };

    Ok(ModuleData {
        name: mod_name,
        rel_source: rel,
        source_text,
        doc,
        items,
    })
}

fn extract_items_from_hir(hir: &HirModule, include_private: bool) -> Vec<DocItem> {
    let mut items = Vec::new();
    for s in &hir.states {
        if include_private || s.is_pub {
            items.push(DocItem {
                name: s.name.clone(),
                kind: ItemKind::State,
                is_pub: s.is_pub,
                signature_plain: format!("state {}({}) : {}", s.name, s.temporal_param, s.ty),
                doc: s.doc.clone(),
                line: s.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for c in &hir.consts {
        if include_private || c.is_pub {
            items.push(DocItem {
                name: c.name.clone(),
                kind: ItemKind::Const,
                is_pub: c.is_pub,
                signature_plain: format!("const {} : {}", c.name, c.ty),
                doc: c.doc.clone(),
                line: c.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for st in &hir.structs {
        if include_private || st.is_pub {
            let fields: Vec<String> = st
                .fields
                .iter()
                .map(|f| format!("{}: {}", f.name, f.ty))
                .collect();
            items.push(DocItem {
                name: st.name.clone(),
                kind: ItemKind::Struct,
                is_pub: st.is_pub,
                signature_plain: format!("struct {} {{ {} }}", st.name, fields.join(", ")),
                doc: st.doc.clone(),
                line: st.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for en in &hir.enums {
        if include_private || en.is_pub {
            let vars: Vec<String> = en.variants.iter().map(|v| v.name.clone()).collect();
            items.push(DocItem {
                name: en.name.clone(),
                kind: ItemKind::Enum,
                is_pub: en.is_pub,
                signature_plain: format!("enum {} {{ {} }}", en.name, vars.join(", ")),
                doc: en.doc.clone(),
                line: en.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for tr in &hir.traits {
        if include_private || tr.is_pub {
            items.push(DocItem {
                name: tr.name.clone(),
                kind: ItemKind::Trait,
                is_pub: tr.is_pub,
                signature_plain: format!("trait {}", tr.name),
                doc: tr.doc.clone(),
                line: tr.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for c in &hir.constraints {
        if include_private || c.is_pub {
            let kind = if c.is_invariant {
                ItemKind::Invariant
            } else {
                ItemKind::Constraint
            };
            let q = match c.quantifier {
                Quantifier::Forall => "forall",
                Quantifier::Exists => "exists",
            };
            let formula = format_hir_expr(&c.body);
            let mut linked_states = BTreeSet::new();
            collect_expr_states(&c.body, &mut linked_states);
            let states_vec: Vec<String> = linked_states.into_iter().collect();
            let explanation = format!(
                "Enforces `{}` across {} ticks `{}` referencing state(s): {}.",
                formula,
                if matches!(c.quantifier, Quantifier::Forall) {
                    "all"
                } else {
                    "at least one"
                },
                c.temporal_param,
                if states_vec.is_empty() {
                    "none".to_string()
                } else {
                    states_vec.join(", ")
                }
            );
            items.push(DocItem {
                name: c.name.clone(),
                kind,
                is_pub: c.is_pub,
                signature_plain: format!(
                    "{} {} {{ {} {}: {} }}",
                    kind.badge_label(),
                    c.name,
                    q,
                    c.temporal_param,
                    formula
                ),
                doc: c.doc.clone(),
                line: c.span.start_loc.line.max(1),
                constraint_meta: Some(ConstraintMeta {
                    quantifier: q.to_string(),
                    temporal_param: c.temporal_param.clone(),
                    formula,
                    linked_states: states_vec,
                    explanation,
                }),
            });
        }
    }
    for b in &hir.branches {
        if include_private || b.is_pub {
            let ps: Vec<String> = b
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            let arm_names: Vec<&str> = b
                .arms
                .iter()
                .map(|a| match a.kind {
                    BranchKind::Commit => "commit",
                    BranchKind::Revert => "revert",
                })
                .collect();
            items.push(DocItem {
                name: b.name.clone(),
                kind: ItemKind::Branch,
                is_pub: b.is_pub,
                signature_plain: format!(
                    "branch {}({}) {{ {} }}",
                    b.name,
                    ps.join(", "),
                    arm_names.join(" | ")
                ),
                doc: b.doc.clone(),
                line: b.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    for f in &hir.functions {
        if include_private || f.is_pub {
            let ps: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            let ret = f
                .return_type
                .as_ref()
                .map(|t| format!(" : {}", t))
                .unwrap_or_default();
            items.push(DocItem {
                name: f.name.clone(),
                kind: ItemKind::Function,
                is_pub: f.is_pub,
                signature_plain: format!("fn {}({}){}", f.name, ps.join(", "), ret),
                doc: f.doc.clone(),
                line: f.span.start_loc.line.max(1),
                constraint_meta: None,
            });
        }
    }
    items
}

fn extract_items_from_ast(ast: &AstModule, include_private: bool) -> Vec<DocItem> {
    let mut items = Vec::new();
    for item in &ast.items {
        match item {
            AstItem::State(s) if include_private || s.is_pub => {
                items.push(DocItem {
                    name: s.name.0.clone(),
                    kind: ItemKind::State,
                    is_pub: s.is_pub,
                    signature_plain: format!("state {}({})", s.name.0, s.temporal_param.0),
                    doc: s.doc.clone(),
                    line: s.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Const(c) if include_private || c.is_pub => {
                items.push(DocItem {
                    name: c.name.0.clone(),
                    kind: ItemKind::Const,
                    is_pub: c.is_pub,
                    signature_plain: format!("const {}", c.name.0),
                    doc: c.doc.clone(),
                    line: c.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Struct(st) if include_private || st.is_pub => {
                items.push(DocItem {
                    name: st.name.0.clone(),
                    kind: ItemKind::Struct,
                    is_pub: st.is_pub,
                    signature_plain: format!("struct {}", st.name.0),
                    doc: st.doc.clone(),
                    line: st.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Enum(en) if include_private || en.is_pub => {
                items.push(DocItem {
                    name: en.name.0.clone(),
                    kind: ItemKind::Enum,
                    is_pub: en.is_pub,
                    signature_plain: format!("enum {}", en.name.0),
                    doc: en.doc.clone(),
                    line: en.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Trait(tr) if include_private || tr.is_pub => {
                items.push(DocItem {
                    name: tr.name.0.clone(),
                    kind: ItemKind::Trait,
                    is_pub: tr.is_pub,
                    signature_plain: format!("trait {}", tr.name.0),
                    doc: tr.doc.clone(),
                    line: tr.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Constraint(c) => {
                let kind = if c.is_invariant {
                    ItemKind::Invariant
                } else {
                    ItemKind::Constraint
                };
                items.push(DocItem {
                    name: c.name.0.clone(),
                    kind,
                    is_pub: true,
                    signature_plain: format!("{} {}", kind.badge_label(), c.name.0),
                    doc: c.doc.clone(),
                    line: c.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Branch(b) if include_private || b.is_pub => {
                items.push(DocItem {
                    name: b.name.0.clone(),
                    kind: ItemKind::Branch,
                    is_pub: b.is_pub,
                    signature_plain: format!("branch {}", b.name.0),
                    doc: b.doc.clone(),
                    line: b.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            AstItem::Function(f) if include_private || f.is_pub => {
                let ps: Vec<String> = f.params.iter().map(|p| p.name.0.clone()).collect();
                items.push(DocItem {
                    name: f.name.0.clone(),
                    kind: ItemKind::Function,
                    is_pub: f.is_pub,
                    signature_plain: format!("fn {}({})", f.name.0, ps.join(", ")),
                    doc: f.doc.clone(),
                    line: f.span.start_loc.line.max(1),
                    constraint_meta: None,
                });
            }
            _ => {}
        }
    }
    items
}

fn collect_expr_states(expr: &HirExpr, out: &mut BTreeSet<String>) {
    match expr {
        HirExpr::TemporalAccess(ta) => {
            out.insert(ta.base.clone());
        }
        HirExpr::Binary(_, l, r) => {
            collect_expr_states(l, out);
            collect_expr_states(r, out);
        }
        HirExpr::Unary(_, e) => collect_expr_states(e, out),
        HirExpr::Call(_, args) | HirExpr::Tuple(args) | HirExpr::List(args) => {
            for a in args {
                collect_expr_states(a, out);
            }
        }
        HirExpr::FieldAccess { base, .. } => collect_expr_states(base, out),
        HirExpr::Index { base, index, .. } => {
            collect_expr_states(base, out);
            collect_expr_states(index, out);
        }
        _ => {}
    }
}

fn format_hir_expr(expr: &HirExpr) -> String {
    match expr {
        HirExpr::Literal(l) => match l {
            HirLiteral::Int(i) => i.to_string(),
            HirLiteral::Float(f) => f.to_string(),
            HirLiteral::Bool(b) => b.to_string(),
            HirLiteral::String(s) => format!("\"{}\"", s),
        },
        HirExpr::Var(v) => v.clone(),
        HirExpr::TemporalAccess(ta) => {
            format!("{}({})", ta.base, format_temporal_index(&ta.index))
        }
        HirExpr::Unary(op, e) => {
            let sym = match op {
                HirUnaryOp::Neg => "-",
                HirUnaryOp::Not => "!",
            };
            format!("{}{}", sym, format_hir_expr(e))
        }
        HirExpr::Binary(op, l, r) => {
            let sym = match op {
                HirBinaryOp::Add => "+",
                HirBinaryOp::Sub => "-",
                HirBinaryOp::Mul => "*",
                HirBinaryOp::Div => "/",
                HirBinaryOp::Mod => "%",
                HirBinaryOp::Eq => "==",
                HirBinaryOp::Ne => "!=",
                HirBinaryOp::Lt => "<",
                HirBinaryOp::Le => "<=",
                HirBinaryOp::Gt => ">",
                HirBinaryOp::Ge => ">=",
                HirBinaryOp::And => "&&",
                HirBinaryOp::Or => "||",
            };
            format!("{} {} {}", format_hir_expr(l), sym, format_hir_expr(r))
        }
        HirExpr::Call(name, args) => {
            let ps: Vec<String> = args.iter().map(format_hir_expr).collect();
            format!("{}({})", name, ps.join(", "))
        }
        HirExpr::FieldAccess { base, field, .. } => format!("{}.{}", format_hir_expr(base), field),
        HirExpr::Index { base, index, .. } => {
            format!("{}[{}]", format_hir_expr(base), format_hir_expr(index))
        }
        _ => "<expr>".to_string(),
    }
}

fn format_temporal_index(idx: &HirTemporalIndex) -> String {
    match idx {
        HirTemporalIndex::Var(p) => p.clone(),
        HirTemporalIndex::Literal(k) => k.to_string(),
        HirTemporalIndex::Add(l, r) => {
            format!(
                "{} + {}",
                format_temporal_index(l),
                format_temporal_index(r)
            )
        }
        HirTemporalIndex::Sub(l, r) => {
            format!(
                "{} - {}",
                format_temporal_index(l),
                format_temporal_index(r)
            )
        }
    }
}

fn sanitize_mod_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn first_summary_line(doc: &[String]) -> String {
    for line in doc {
        let t = line.trim();
        if !t.is_empty() && !t.starts_with('#') && !t.starts_with("```") {
            return t.to_string();
        }
    }
    String::new()
}

fn extract_vyl_doc_blocks(doc: &[String]) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut in_block = false;
    let mut capture = false;
    let mut buf = Vec::new();

    for line in doc {
        let t = line.trim();
        if !in_block && t.starts_with("```") {
            let lang = t.trim_start_matches('`').trim().to_ascii_lowercase();
            in_block = true;
            capture = lang.is_empty() || lang == "vyl" || lang == "veyll";
            buf.clear();
        } else if in_block && t.starts_with("```") {
            if capture && !buf.is_empty() {
                blocks.push(buf.join("\n"));
            }
            in_block = false;
            capture = false;
            buf.clear();
        } else if in_block && capture {
            buf.push(line.clone());
        }
    }
    blocks
}

fn run_doc_code_example(pkg: &str, mod_name: &str, idx: usize, code: &str) -> bool {
    let tmp = std::env::temp_dir().join(format!(
        "veyll_doctest_{}_{}_{}.vyl",
        sanitize_mod_filename(pkg),
        sanitize_mod_filename(mod_name),
        idx
    ));
    let _ = std::fs::write(&tmp, code);
    let res = check_file_with_options(&tmp, None, false, 1, SolverLimits::default());
    let _ = std::fs::remove_file(&tmp);
    res.is_ok()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn highlight_vyl_code(code: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "state",
        "const",
        "constraint",
        "invariant",
        "branch",
        "commit",
        "revert",
        "fn",
        "struct",
        "enum",
        "trait",
        "impl",
        "pub",
        "use",
        "mod",
        "let",
        "if",
        "else",
        "match",
        "for",
        "in",
        "while",
        "return",
        "assert",
        "assume",
        "requires",
        "ensures",
        "modifies",
        "forall",
        "exists",
        "true",
        "false",
        "test",
    ];
    const TYPES: &[&str] = &[
        "Int", "Float", "Bool", "String", "Option", "Result", "List", "Map",
    ];

    let mut out = String::new();
    for line in code.lines() {
        if let Some(idx) = line.find("//") {
            out.push_str(&highlight_vyl_segment(&line[..idx], KEYWORDS, TYPES));
            out.push_str(&format!(
                "<span class=\"tok-cmt\">{}</span>\n",
                escape_html(&line[idx..])
            ));
        } else {
            out.push_str(&highlight_vyl_segment(line, KEYWORDS, TYPES));
            out.push('\n');
        }
    }
    out
}

fn highlight_vyl_segment(seg: &str, keywords: &[&str], types: &[&str]) -> String {
    let mut out = String::new();
    let chars: Vec<char> = seg.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            let mut s = String::from("\"");
            i += 1;
            while i < chars.len() {
                s.push(chars[i]);
                if chars[i] == '"' && (i == 0 || chars[i - 1] != '\\') {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push_str(&format!(
                "<span class=\"tok-str\">{}</span>",
                escape_html(&s)
            ));
        } else if ch == '~' && i + 1 < chars.len() && chars[i + 1] == '>' {
            out.push_str("<span class=\"tok-op\">~&gt;</span>");
            i += 2;
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let mut ident = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                ident.push(chars[i]);
                i += 1;
            }
            if keywords.contains(&ident.as_str()) {
                out.push_str(&format!(
                    "<span class=\"tok-kw\">{}</span>",
                    escape_html(&ident)
                ));
            } else if types.contains(&ident.as_str()) {
                out.push_str(&format!(
                    "<span class=\"tok-ty\">{}</span>",
                    escape_html(&ident)
                ));
            } else {
                out.push_str(&escape_html(&ident));
            }
        } else if ch.is_ascii_digit() {
            let mut num = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '_')
            {
                num.push(chars[i]);
                i += 1;
            }
            out.push_str(&format!(
                "<span class=\"tok-num\">{}</span>",
                escape_html(&num)
            ));
        } else {
            out.push_str(&escape_html(&ch.to_string()));
            i += 1;
        }
    }
    out
}

fn render_inline_markdown(
    text: &str,
    rel_prefix: &str,
    symbol_targets: &BTreeMap<String, String>,
    broken_links: &mut BTreeSet<String>,
    check_links: bool,
) -> String {
    let mut out = String::new();
    let mut rest = text;

    while !rest.is_empty() {
        // Intra-doc link: [`Target`]
        if rest.starts_with("[`") {
            if let Some(end) = rest.find("`]") {
                let target = &rest[2..end];
                if let Some(href) = symbol_targets.get(target) {
                    out.push_str(&format!(
                        "<a class=\"intra-link\" href=\"{}{}\"><code>{}</code></a>",
                        rel_prefix,
                        escape_html(href),
                        escape_html(target)
                    ));
                } else {
                    if check_links {
                        broken_links.insert(target.to_string());
                    }
                    out.push_str(&format!(
                        "<code class=\"broken-link\" title=\"Unresolved link\">{}</code>",
                        escape_html(target)
                    ));
                }
                rest = &rest[end + 2..];
                continue;
            }
        }
        // Inline code: `code`
        if let Some(after_tick) = rest.strip_prefix('`') {
            if let Some(end) = after_tick.find('`') {
                let code = &after_tick[..end];
                out.push_str(&format!("<code>{}</code>", escape_html(code)));
                rest = &after_tick[end + 1..];
                continue;
            }
        }
        // Bold: **text**
        if let Some(after_bold) = rest.strip_prefix("**") {
            if let Some(end) = after_bold.find("**") {
                let inner = &after_bold[..end];
                out.push_str(&format!("<strong>{}</strong>", escape_html(inner)));
                rest = &after_bold[end + 2..];
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push_str(&escape_html(&ch.to_string()));
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn special_section_meta(heading: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match heading.trim().to_ascii_lowercase().as_str() {
        "examples" | "example" => Some(("section-examples", "●", "Examples")),
        "constraints" => Some(("section-constraints", "▲", "Constraints")),
        "invariants" => Some(("section-invariants", "▲", "Invariants")),
        "complexity" => Some(("section-complexity", "●", "Complexity")),
        "safety" => Some(("section-safety", "▲", "Safety")),
        "panics" | "errors" => Some((
            "section-errors",
            "✕",
            if heading.eq_ignore_ascii_case("panics") {
                "Panics"
            } else {
                "Errors"
            },
        )),
        _ => None,
    }
}

fn render_doc_markdown(
    lines: &[String],
    rel_prefix: &str,
    symbol_targets: &BTreeMap<String, String>,
    broken_links: &mut BTreeSet<String>,
    check_links: bool,
) -> String {
    if lines.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    let mut i = 0;
    let mut in_special_card = false;

    while i < lines.len() {
        let line = &lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if trimmed.starts_with("```") {
            let lang = trimmed.trim_start_matches('`').trim();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i].clone());
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let raw_code = code_lines.join("\n");
            let highlighted = if lang.is_empty() || lang == "vyl" || lang == "veyll" {
                highlight_vyl_code(&raw_code)
            } else {
                escape_html(&raw_code)
            };
            out.push_str("<div class=\"code-block reveal-card\">");
            out.push_str("<div class=\"code-toolbar\">");
            out.push_str(&format!(
                "<span class=\"code-lang\">{}</span>",
                if lang.is_empty() { "vyl" } else { lang }
            ));
            out.push_str("<button class=\"copy-btn\" type=\"button\" data-copy>Copy</button>");
            out.push_str("</div>");
            out.push_str(&format!("<pre><code>{}</code></pre>", highlighted));
            out.push_str("</div>");
            continue;
        }

        // Heading
        if trimmed.starts_with('#') {
            if in_special_card {
                out.push_str("</div></details>");
                in_special_card = false;
            }
            let level = trimmed.chars().take_while(|&c| c == '#').count().min(4);
            let title = trimmed[level..].trim();
            if let Some((cls, marker, label)) = special_section_meta(title) {
                out.push_str(&format!(
                    "<details class=\"special-card {} reveal-card\" open><summary><span class=\"marker\">{}</span> {}</summary><div class=\"special-body\">",
                    cls, marker, escape_html(label)
                ));
                in_special_card = true;
            } else {
                out.push_str(&format!(
                    "<h{0}>{1}</h{0}>",
                    level.max(3),
                    render_inline_markdown(
                        title,
                        rel_prefix,
                        symbol_targets,
                        broken_links,
                        check_links
                    )
                ));
            }
            i += 1;
            continue;
        }

        // Blockquote
        if trimmed.starts_with('>') {
            let mut bq = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('>') {
                bq.push(lines[i].trim().trim_start_matches('>').trim().to_string());
                i += 1;
            }
            out.push_str(&format!(
                "<blockquote>{}</blockquote>",
                render_inline_markdown(
                    &bq.join(" "),
                    rel_prefix,
                    symbol_targets,
                    broken_links,
                    check_links
                )
            ));
            continue;
        }

        // Markdown table
        if trimmed.starts_with('|') {
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('|') {
                rows.push(lines[i].trim().to_string());
                i += 1;
            }
            out.push_str("<div class=\"table-wrap\"><table>");
            for (r_idx, row) in rows.iter().enumerate() {
                let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
                if r_idx == 1
                    && cells
                        .iter()
                        .all(|c| c.chars().all(|ch| ch == '-' || ch == ':'))
                {
                    continue;
                }
                let tag = if r_idx == 0 { "th" } else { "td" };
                out.push_str("<tr>");
                for cell in cells {
                    out.push_str(&format!(
                        "<{0}>{1}</{0}>",
                        tag,
                        render_inline_markdown(
                            cell,
                            rel_prefix,
                            symbol_targets,
                            broken_links,
                            check_links
                        )
                    ));
                }
                out.push_str("</tr>");
            }
            out.push_str("</table></div>");
            continue;
        }

        // Bullet list
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push_str("<ul>");
            while i < lines.len()
                && (lines[i].trim().starts_with("- ") || lines[i].trim().starts_with("* "))
            {
                let item_txt = lines[i].trim()[2..].trim();
                out.push_str(&format!(
                    "<li>{}</li>",
                    render_inline_markdown(
                        item_txt,
                        rel_prefix,
                        symbol_targets,
                        broken_links,
                        check_links
                    )
                ));
                i += 1;
            }
            out.push_str("</ul>");
            continue;
        }

        // Paragraph
        let mut para = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with('#')
                || t.starts_with("```")
                || t.starts_with('>')
                || t.starts_with('|')
                || t.starts_with("- ")
                || t.starts_with("* ")
            {
                break;
            }
            para.push(t.to_string());
            i += 1;
        }
        out.push_str(&format!(
            "<p>{}</p>",
            render_inline_markdown(
                &para.join(" "),
                rel_prefix,
                symbol_targets,
                broken_links,
                check_links
            )
        ));
    }

    if in_special_card {
        out.push_str("</div></details>");
    }
    out
}

fn linkify_signature(
    sig: &str,
    rel_prefix: &str,
    symbol_targets: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    let chars: Vec<char> = sig.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_alphabetic() || ch == '_' {
            let mut ident = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                ident.push(chars[i]);
                i += 1;
            }
            if let Some(href) = symbol_targets.get(&ident) {
                out.push_str(&format!(
                    "<a class=\"sig-link\" href=\"{}{}\">{}</a>",
                    rel_prefix,
                    escape_html(href),
                    escape_html(&ident)
                ));
            } else if matches!(
                ident.as_str(),
                "state"
                    | "const"
                    | "struct"
                    | "enum"
                    | "trait"
                    | "constraint"
                    | "invariant"
                    | "branch"
                    | "fn"
                    | "forall"
                    | "exists"
            ) {
                out.push_str(&format!(
                    "<span class=\"tok-kw\">{}</span>",
                    escape_html(&ident)
                ));
            } else if matches!(
                ident.as_str(),
                "Int" | "Float" | "Bool" | "String" | "Option" | "Result" | "List" | "Map"
            ) {
                out.push_str(&format!(
                    "<span class=\"tok-ty\">{}</span>",
                    escape_html(&ident)
                ));
            } else {
                out.push_str(&escape_html(&ident));
            }
        } else {
            out.push_str(&escape_html(&ch.to_string()));
            i += 1;
        }
    }
    out
}

fn render_topbar(pkg_name: &str, version: &str, class_badge: &str, rel_prefix: &str) -> String {
    format!(
        r##"<div class="progress-rail" aria-hidden="true"><div class="progress-fill" id="progress-fill"></div></div>
<header class="topbar">
  <div class="topbar-left">
    <button class="icon-btn mobile-only" id="drawer-toggle" type="button" aria-label="Toggle navigation">&#9776;</button>
    <a class="brand" href="{rel}index.html">
      <svg width="20" height="20" viewBox="0 0 64 64" fill="none" aria-hidden="true">
        <polygon points="10,12 24,12 36,36 22,36" fill="currentColor"/>
        <polygon points="40,12 54,12 42,36 28,36" fill="currentColor" opacity="0.85"/>
        <rect x="8" y="38" width="48" height="4" fill="#5B6BF8"/>
        <polygon points="24,44 40,44 32,58" fill="#34D399"/>
      </svg>
      <span class="brand-name">{pkg}</span>
    </a>
    <span class="pill version-pill">v{ver}</span>
    <span class="pill class-pill">{cls}</span>
  </div>
  <div class="topbar-right">
    <button class="search-trigger" id="search-open" type="button" aria-label="Search documentation">
      <span>Search docs...</span>
      <kbd>/</kbd>
    </button>
    <button class="icon-btn" id="theme-toggle" type="button" aria-label="Toggle dark or light theme">&#9680;</button>
  </div>
</header>"##,
        rel = rel_prefix,
        pkg = escape_html(pkg_name),
        ver = escape_html(version),
        cls = escape_html(class_badge),
    )
}

fn render_search_modal(rel_prefix: &str) -> String {
    format!(
        r#"<div class="search-modal" id="search-modal" hidden>
  <div class="search-backdrop" id="search-backdrop"></div>
  <div class="search-dialog" role="dialog" aria-modal="true" aria-label="Search documentation">
    <div class="search-head">
      <input id="search-input" type="search" placeholder="Search symbols (try fn:, state:, constraint:, branch:, mod:)..." autocomplete="off" />
      <button class="icon-btn" id="search-close" type="button" aria-label="Close search">Esc</button>
    </div>
    <div class="search-chips" id="search-chips">
      <button class="chip active" data-filter="all" type="button">All</button>
      <button class="chip" data-filter="fn" type="button">fn:</button>
      <button class="chip" data-filter="state" type="button">state:</button>
      <button class="chip" data-filter="constraint" type="button">constraint:</button>
      <button class="chip" data-filter="invariant" type="button">invariant:</button>
      <button class="chip" data-filter="branch" type="button">branch:</button>
      <button class="chip" data-filter="type" type="button">type:</button>
      <button class="chip" data-filter="mod" type="button">mod:</button>
    </div>
    <ul class="search-results" id="search-results" data-rel-prefix="{rel}"></ul>
  </div>
</div>
<script src="{rel}search-index.js"></script>
<script src="{rel}assets/veyll-doc.js"></script>"#,
        rel = rel_prefix
    )
}

fn render_workspace_root_index(packages: &BTreeMap<String, PackageData>) -> String {
    let mut cards = String::new();
    for pkg in packages.values() {
        let total_items: usize = pkg.modules.values().map(|m| m.items.len()).sum();
        cards.push_str(&format!(
            "<a class=\"pkg-card reveal-card\" href=\"./{0}/index.html\">\
              <div class=\"pkg-card-head\"><strong>{0}</strong><span class=\"pill version-pill\">v{1}</span><span class=\"pill class-pill\">{2}</span></div>\
              <p>{3}</p>\
              <div class=\"pkg-card-meta\"><span>● {4} modules</span><span>▲ {5} items</span></div>\
            </a>",
            escape_html(&pkg.name),
            escape_html(&pkg.version),
            escape_html(&pkg.class_badge),
            if pkg.description.is_empty() {
                "Veyll temporal package".to_string()
            } else {
                escape_html(&pkg.description)
            },
            pkg.modules.len(),
            total_items,
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Veyll Workspace Documentation</title>
  <link rel="stylesheet" href="./assets/veyll-doc.css" />
</head>
<body>
  {topbar}
  <main class="root-main">
    <section class="hero reveal-card">
      <h1>Workspace Documentation</h1>
      <p>Deterministic, offline-first temporal constraint reference across {count} package(s).</p>
    </section>
    <div class="pkg-grid">{cards}</div>
  </main>
  {modal}
</body>
</html>
"#,
        topbar = render_topbar("veyll workspace", env!("CARGO_PKG_VERSION"), "Weave", "./"),
        count = packages.len(),
        cards = cards,
        modal = render_search_modal("./"),
    )
}

fn render_package_index(
    pkg: &PackageData,
    all_packages: &BTreeMap<String, PackageData>,
    _symbol_targets: &BTreeMap<String, String>,
    _broken_links: &mut BTreeSet<String>,
    _check_links: bool,
) -> String {
    let mut mod_nav = String::new();
    let mut mod_cards = String::new();
    for m in pkg.modules.values() {
        let mod_file = format!("{}.html", sanitize_mod_filename(&m.name));
        mod_nav.push_str(&format!(
            "<li><a href=\"./{}\">{}</a></li>",
            escape_html(&mod_file),
            escape_html(&m.name)
        ));
        let summary = first_summary_line(&m.doc);
        mod_cards.push_str(&format!(
            "<a class=\"mod-card reveal-card\" href=\"./{0}\">\
              <div class=\"mod-card-head\"><strong>mod {1}</strong><span class=\"pill\">{2} items</span></div>\
              <p>{3}</p>\
            </a>",
            escape_html(&mod_file),
            escape_html(&m.name),
            m.items.len(),
            if summary.is_empty() {
                escape_html(&m.rel_source)
            } else {
                escape_html(&summary)
            }
        ));
    }

    let mut pkg_switcher = String::new();
    for p in all_packages.keys() {
        pkg_switcher.push_str(&format!(
            "<li><a class=\"{}\" href=\"../{}/index.html\">{}</a></li>",
            if p == &pkg.name { "active" } else { "" },
            escape_html(p),
            escape_html(p)
        ));
    }

    format!(
        r##"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{pkg} — Veyll Docs</title>
  <link rel="stylesheet" href="../assets/veyll-doc.css" />
</head>
<body>
  {topbar}
  <div class="doc-shell">
    <aside class="left-rail" id="left-rail">
      <div class="rail-section">
        <div class="rail-title">Packages</div>
        <ul>{pkg_switcher}</ul>
      </div>
      <div class="rail-section">
        <div class="rail-title">Modules</div>
        <ul>{mod_nav}</ul>
      </div>
    </aside>
    <main class="reading-pane">
      <nav class="breadcrumbs"><a href="../index.html">Workspace</a> <span>/</span> <span>{pkg}</span></nav>
      <section class="hero reveal-card">
        <h1>{pkg} <span class="pill version-pill">v{ver}</span> <span class="pill class-pill">{cls}</span></h1>
        <p>{desc}</p>
      </section>
      <div class="mod-grid">{mod_cards}</div>
    </main>
    <aside class="right-rail">
      <div class="rail-title">On This Page</div>
      <ul><li><a href="#top">Overview</a></li></ul>
    </aside>
  </div>
  {modal}
</body>
</html>
"##,
        pkg = escape_html(&pkg.name),
        ver = escape_html(&pkg.version),
        cls = escape_html(&pkg.class_badge),
        desc = escape_html(&pkg.description),
        topbar = render_topbar(&pkg.name, &pkg.version, &pkg.class_badge, "../"),
        pkg_switcher = pkg_switcher,
        mod_nav = mod_nav,
        mod_cards = mod_cards,
        modal = render_search_modal("../"),
    )
}

fn render_module_page(
    pkg: &PackageData,
    m: &ModuleData,
    src_filename: &str,
    symbol_targets: &BTreeMap<String, String>,
    broken_links: &mut BTreeSet<String>,
    check_links: bool,
) -> String {
    let mut mod_nav = String::new();
    for other in pkg.modules.values() {
        let f = format!("{}.html", sanitize_mod_filename(&other.name));
        mod_nav.push_str(&format!(
            "<li><a class=\"{}\" href=\"./{}\">{}</a></li>",
            if other.name == m.name { "active" } else { "" },
            escape_html(&f),
            escape_html(&other.name)
        ));
    }

    let mod_doc_html =
        render_doc_markdown(&m.doc, "../", symbol_targets, broken_links, check_links);
    let mut items_html = String::new();
    let mut toc_html = String::new();

    for item in &m.items {
        let anchor = format!("{}-{}", item.kind.badge_label(), item.name);
        toc_html.push_str(&format!(
            "<li><a class=\"toc-link\" href=\"#{}\"><span class=\"toc-kind\">{}</span> {}</a></li>",
            escape_html(&anchor),
            item.kind.badge_label(),
            escape_html(&item.name)
        ));

        let sig_html = linkify_signature(&item.signature_plain, "../", symbol_targets);
        let doc_html =
            render_doc_markdown(&item.doc, "../", symbol_targets, broken_links, check_links);
        let src_href = format!(
            "../src/{}/{}#L{}",
            escape_html(&pkg.name),
            escape_html(src_filename),
            item.line
        );

        let explorer_html = if let Some(ref cm) = item.constraint_meta {
            let state_pills: String = cm
                .linked_states
                .iter()
                .map(|st| {
                    if let Some(href) = symbol_targets.get(st) {
                        format!(
                            "<a class=\"state-pill\" href=\"../{}\"><code>{}</code></a>",
                            escape_html(href),
                            escape_html(st)
                        )
                    } else {
                        format!(
                            "<span class=\"state-pill\"><code>{}</code></span>",
                            escape_html(st)
                        )
                    }
                })
                .collect();
            format!(
                "<details class=\"constraint-explorer\">\
                  <summary><span class=\"marker\">▲</span> Live Constraint Explorer ({quant} {tp})</summary>\
                  <div class=\"explorer-body\">\
                    <div class=\"explorer-row\"><strong>Normalized Formula:</strong> <code>{formula}</code></div>\
                    <div class=\"explorer-row\"><strong>Linked States:</strong> {states}</div>\
                    <p>{expl}</p>\
                  </div>\
                </details>",
                quant = escape_html(&cm.quantifier),
                tp = escape_html(&cm.temporal_param),
                formula = escape_html(&cm.formula),
                states = if state_pills.is_empty() {
                    "<span>none</span>".to_string()
                } else {
                    state_pills
                },
                expl = escape_html(&cm.explanation),
            )
        } else {
            String::new()
        };

        items_html.push_str(&format!(
            "<article class=\"item-card kind-{kind} reveal-card\" id=\"{anchor}\">\
              <div class=\"timeline-node\" aria-hidden=\"true\"></div>\
              <div class=\"item-head\">\
                <div><span class=\"kind-badge\">{badge}</span>{priv_badge}</div>\
                <a class=\"src-link\" href=\"{src}\">[src]</a>\
              </div>\
              <div class=\"sig-line\"><code>{sig}</code></div>\
              {explorer}\
              <div class=\"item-doc\">{doc}</div>\
            </article>",
            kind = item.kind.filter_tag(),
            anchor = escape_html(&anchor),
            badge = item.kind.badge_label(),
            priv_badge = if item.is_pub {
                ""
            } else {
                " <span class=\"pill\">private</span>"
            },
            src = src_href,
            sig = sig_html,
            explorer = explorer_html,
            doc = doc_html,
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{pkg}::{mod_name} — Veyll Docs</title>
  <link rel="stylesheet" href="../assets/veyll-doc.css" />
</head>
<body>
  {topbar}
  <div class="doc-shell">
    <aside class="left-rail" id="left-rail">
      <div class="rail-section">
        <div class="rail-title">Package</div>
        <ul><li><a href="./index.html">{pkg}</a></li></ul>
      </div>
      <div class="rail-section">
        <div class="rail-title">Modules</div>
        <ul>{mod_nav}</ul>
      </div>
    </aside>
    <main class="reading-pane">
      <nav class="breadcrumbs"><a href="../index.html">Workspace</a> <span>/</span> <a href="./index.html">{pkg}</a> <span>/</span> <span>{mod_name}</span></nav>
      <section class="hero reveal-card">
        <div class="hero-top">
          <h1>mod {mod_name}</h1>
          <a class="src-link" href="../src/{pkg}/{src_file}#L1">[src]</a>
        </div>
        <div class="item-doc">{mod_doc}</div>
      </section>
      <section class="timeline-stream">
        {items_html}
      </section>
    </main>
    <aside class="right-rail">
      <div class="rail-title">On This Page</div>
      <ul>{toc_html}</ul>
    </aside>
  </div>
  {modal}
</body>
</html>
"#,
        pkg = escape_html(&pkg.name),
        mod_name = escape_html(&m.name),
        src_file = escape_html(src_filename),
        topbar = render_topbar(&pkg.name, &pkg.version, &pkg.class_badge, "../"),
        mod_nav = mod_nav,
        mod_doc = mod_doc_html,
        items_html = items_html,
        toc_html = toc_html,
        modal = render_search_modal("../"),
    )
}

fn render_source_page(pkg: &PackageData, m: &ModuleData) -> String {
    let mut rows = String::new();
    for (idx, line) in m.source_text.lines().enumerate() {
        let ln = idx + 1;
        let highlighted = highlight_vyl_code(line);
        rows.push_str(&format!(
            "<tr id=\"L{0}\"><td class=\"ln\"><a href=\"#L{0}\">{0}</a></td><td class=\"lc\"><code>{1}</code></td></tr>",
            ln,
            highlighted.trim_end_matches('\n')
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{rel} — Source</title>
  <link rel="stylesheet" href="../../assets/veyll-doc.css" />
</head>
<body>
  {topbar}
  <main class="source-main">
    <nav class="breadcrumbs"><a href="../../index.html">Workspace</a> <span>/</span> <a href="../../{pkg}/index.html">{pkg}</a> <span>/</span> <a href="../../{pkg}/{mod_file}.html">{mod_name}</a> <span>/</span> <span>{rel}</span></nav>
    <div class="source-card"><table class="source-table">{rows}</table></div>
  </main>
  {modal}
</body>
</html>
"#,
        rel = escape_html(&m.rel_source),
        pkg = escape_html(&pkg.name),
        mod_file = escape_html(&sanitize_mod_filename(&m.name)),
        mod_name = escape_html(&m.name),
        topbar = render_topbar(&pkg.name, &pkg.version, &pkg.class_badge, "../../"),
        rows = rows,
        modal = render_search_modal("../../"),
    )
}

const DOC_CSS: &str = r#":root, [data-theme="dark"] {
  --bg: #07090D;
  --surface: rgba(21, 25, 35, 0.78);
  --surface-solid: #151923;
  --elevated: #1C2230;
  --text: #F1F3F7;
  --text-muted: #9BA3B5;
  --border: #232A3B;
  --indigo: #5B6BF8;
  --mint: #34D399;
  --amber: #E5A93C;
  --coral: #F45B69;
  --cyan: #2CC7D0;
  --scroll-track: #0A0C10;
  --scroll-thumb: #2A3246;
  --scroll-thumb-hover: #5B6BF8;
  --scroll-thumb-active: #34D399;
  --ease-swiss: cubic-bezier(0.2, 0, 0, 1);
}

[data-theme="light"] {
  --bg: #EEF2F7;
  --surface: rgba(255, 255, 255, 0.85);
  --surface-solid: #FFFFFF;
  --elevated: #E3E8F0;
  --text: #0E1117;
  --text-muted: #4A5264;
  --border: #CED6E3;
  --indigo: #3E4CE0;
  --mint: #0F8A5F;
  --amber: #B57812;
  --coral: #CC2936;
  --cyan: #0D8A94;
  --scroll-track: #E3E8F0;
  --scroll-thumb: #B6C1D4;
  --scroll-thumb-hover: #3E4CE0;
  --scroll-thumb-active: #0F8A5F;
}

* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; background: var(--bg); color: var(--text); font-family: 'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; line-height: 1.6; }
h1, h2, h3, .brand-name { font-family: 'Space Grotesk', 'Inter', sans-serif; letter-spacing: -0.025em; }
code, pre, kbd { font-family: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.9em; }
a { color: var(--indigo); text-decoration: none; }
a:hover { text-decoration: underline; }

html, .left-rail, .right-rail, .search-results, .sig-line, .code-block pre, .source-card, .table-wrap {
  scrollbar-width: thin;
  scrollbar-color: var(--scroll-thumb) var(--scroll-track);
}

::-webkit-scrollbar { width: 8px; height: 8px; }
::-webkit-scrollbar-track { background: var(--scroll-track); }
::-webkit-scrollbar-thumb {
  background: var(--scroll-thumb);
  border-radius: 999px;
  border: 2px solid var(--scroll-track);
}
::-webkit-scrollbar-thumb:hover { background: var(--scroll-thumb-hover); }
::-webkit-scrollbar-thumb:active { background: var(--scroll-thumb-active); }
::-webkit-scrollbar-corner { background: var(--scroll-track); }

.left-rail::-webkit-scrollbar,
.right-rail::-webkit-scrollbar,
.search-results::-webkit-scrollbar,
.sig-line::-webkit-scrollbar,
.code-block pre::-webkit-scrollbar,
.source-card::-webkit-scrollbar,
.table-wrap::-webkit-scrollbar { width: 6px; height: 6px; }
.left-rail::-webkit-scrollbar-thumb,
.right-rail::-webkit-scrollbar-thumb,
.search-results::-webkit-scrollbar-thumb,
.sig-line::-webkit-scrollbar-thumb,
.code-block pre::-webkit-scrollbar-thumb,
.source-card::-webkit-scrollbar-thumb,
.table-wrap::-webkit-scrollbar-thumb { border-width: 1px; }

.progress-rail { position: fixed; top: 0; left: 0; right: 0; height: 2px; z-index: 60; background: transparent; }
.progress-fill { height: 100%; width: 100%; transform-origin: left center; transform: scaleX(0); background: linear-gradient(90deg, var(--indigo), var(--mint)); transition: transform 80ms linear; }

.topbar { position: sticky; top: 0; z-index: 50; display: flex; align-items: center; justify-content: space-between; padding: 0.65rem 1.25rem; background: var(--surface); backdrop-filter: blur(12px); border-bottom: 1px solid var(--border); }
.topbar-left, .topbar-right { display: flex; align-items: center; gap: 0.65rem; }
.brand { display: inline-flex; align-items: center; gap: 0.5rem; color: var(--text); font-weight: 600; }
.pill { display: inline-flex; align-items: center; padding: 0.15rem 0.55rem; border: 1px solid var(--border); border-radius: 999px; font-size: 0.75rem; color: var(--text-muted); }
.version-pill { color: var(--mint); border-color: rgba(52, 211, 153, 0.35); }
.class-pill { color: var(--amber); border-color: rgba(229, 169, 60, 0.35); }

.search-trigger { display: inline-flex; align-items: center; gap: 0.75rem; min-height: 36px; padding: 0.35rem 0.75rem; background: var(--elevated); color: var(--text-muted); border: 1px solid var(--border); border-radius: 8px; cursor: pointer; }
.search-trigger kbd { padding: 0.05rem 0.35rem; border: 1px solid var(--border); border-radius: 4px; font-size: 0.75rem; }
.icon-btn { min-width: 36px; min-height: 36px; padding: 0.25rem 0.55rem; background: var(--elevated); color: var(--text); border: 1px solid var(--border); border-radius: 8px; cursor: pointer; }

.doc-shell { display: grid; grid-template-columns: 240px minmax(0, 1fr) 220px; gap: 1.5rem; max-width: 1400px; margin: 0 auto; padding: 1.5rem 1.25rem; }
.left-rail, .right-rail { position: sticky; top: 4.5rem; align-self: start; max-height: calc(100vh - 5.5rem); overflow-y: auto; }
.rail-title { font-size: 0.75rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--text-muted); margin-bottom: 0.5rem; }
.left-rail ul, .right-rail ul { list-style: none; padding: 0; margin: 0 0 1.25rem 0; }
.left-rail a, .right-rail a { display: block; padding: 0.3rem 0.5rem; border-radius: 6px; color: var(--text-muted); font-size: 0.9rem; }
.left-rail a.active, .right-rail a.active-toc { color: var(--text); background: var(--elevated); border-left: 2px solid var(--indigo); }

.breadcrumbs { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: var(--text-muted); margin-bottom: 1rem; }
.hero { padding: 1.25rem 1.5rem; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; margin-bottom: 1.5rem; }
.hero-top { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
.hero h1 { margin: 0 0 0.5rem 0; font-size: 1.65rem; }

.timeline-stream { position: relative; padding-left: 1.25rem; border-left: 1px solid var(--border); display: flex; flex-direction: column; gap: 1.25rem; }
.item-card { position: relative; padding: 1.15rem 1.35rem; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; transition: border-color 180ms var(--ease-swiss), transform 260ms var(--ease-swiss), opacity 260ms var(--ease-swiss); }
.item-card.is-visible { opacity: 1; transform: translateY(0); }
.item-card.spine-lit { border-color: var(--indigo); }
.timeline-node { position: absolute; left: -1.62rem; top: 1.35rem; width: 10px; height: 10px; border-radius: 50%; background: var(--bg); border: 2px solid var(--indigo); }
.item-card.spine-lit .timeline-node { background: var(--mint); border-color: var(--mint); }

.item-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.65rem; }
.kind-badge { font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.06em; padding: 0.12rem 0.5rem; border-radius: 999px; background: var(--elevated); color: var(--cyan); border: 1px solid var(--border); }
.src-link { font-size: 0.8rem; color: var(--text-muted); }
.sig-line { padding: 0.65rem 0.85rem; background: var(--surface-solid); border: 1px solid var(--border); border-radius: 8px; overflow-x: auto; margin-bottom: 0.85rem; }

.constraint-explorer { margin-bottom: 0.85rem; border: 1px solid rgba(229, 169, 60, 0.35); border-radius: 8px; background: rgba(229, 169, 60, 0.06); }
.constraint-explorer summary { padding: 0.55rem 0.85rem; cursor: pointer; font-size: 0.88rem; color: var(--amber); font-weight: 500; }
.explorer-body { padding: 0.65rem 0.85rem; border-top: 1px solid var(--border); font-size: 0.88rem; }
.explorer-row { margin-bottom: 0.45rem; }
.state-pill { display: inline-block; padding: 0.08rem 0.45rem; margin-right: 0.35rem; border: 1px solid var(--border); border-radius: 6px; background: var(--elevated); }

.special-card { margin: 0.85rem 0; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-solid); }
.special-card summary { padding: 0.55rem 0.85rem; cursor: pointer; font-weight: 600; font-size: 0.9rem; }
.special-card.section-examples summary { color: var(--mint); }
.special-card.section-constraints summary, .special-card.section-invariants summary, .special-card.section-safety summary { color: var(--amber); }
.special-card.section-errors summary { color: var(--coral); }
.special-body { padding: 0.55rem 0.85rem 0.85rem; border-top: 1px solid var(--border); }

.code-block { margin: 0.75rem 0; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-solid); overflow: hidden; }
.code-toolbar { display: flex; align-items: center; justify-content: space-between; padding: 0.35rem 0.75rem; border-bottom: 1px solid var(--border); background: var(--elevated); font-size: 0.75rem; color: var(--text-muted); }
.copy-btn { min-height: 28px; padding: 0.15rem 0.55rem; background: var(--surface-solid); color: var(--text); border: 1px solid var(--border); border-radius: 6px; cursor: pointer; }
.code-block pre { margin: 0; padding: 0.85rem; overflow-x: auto; }

.tok-kw { color: var(--indigo); font-weight: 600; }
.tok-ty { color: var(--cyan); }
.tok-str { color: var(--mint); }
.tok-num { color: var(--amber); }
.tok-cmt { color: var(--text-muted); font-style: italic; }
.tok-op { color: var(--amber); font-weight: 600; }

.root-main, .source-main { max-width: 1120px; margin: 0 auto; padding: 1.5rem 1.25rem; }
.pkg-grid, .mod-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 1rem; }
.pkg-card, .mod-card { display: block; padding: 1.15rem; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; color: var(--text); }
.pkg-card-head, .mod-card-head { display: flex; align-items: center; gap: 0.5rem; margin-bottom: 0.45rem; }
.pkg-card-meta { display: flex; gap: 1rem; font-size: 0.8rem; color: var(--text-muted); }

.source-card { border: 1px solid var(--border); border-radius: 12px; background: var(--surface-solid); overflow-x: auto; }
.source-table { width: 100%; border-collapse: collapse; }
.source-table .ln { width: 3.5rem; text-align: right; padding: 0.1rem 0.75rem; color: var(--text-muted); user-select: none; border-right: 1px solid var(--border); }
.source-table .lc { padding: 0.1rem 0.85rem; white-space: pre; }
.table-wrap { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; margin: 0.75rem 0; }
th, td { border: 1px solid var(--border); padding: 0.45rem 0.65rem; text-align: left; }

.reveal-card { opacity: 0; transform: translateY(12px); transition: opacity 260ms var(--ease-swiss), transform 260ms var(--ease-swiss); }
.reveal-card.is-visible { opacity: 1; transform: translateY(0); }

.search-modal[hidden] { display: none; }
.search-modal { position: fixed; inset: 0; z-index: 100; display: flex; align-items: flex-start; justify-content: center; padding-top: 10vh; }
.search-backdrop { position: fixed; inset: 0; background: rgba(7, 9, 13, 0.72); backdrop-filter: blur(4px); }
.search-dialog { position: relative; z-index: 101; width: min(680px, 92vw); background: var(--surface-solid); border: 1px solid var(--border); border-radius: 12px; overflow: hidden; }
.search-head { display: flex; gap: 0.5rem; padding: 0.75rem; border-bottom: 1px solid var(--border); }
.search-head input { flex: 1; min-height: 40px; padding: 0.45rem 0.75rem; background: var(--bg); color: var(--text); border: 1px solid var(--border); border-radius: 8px; }
.search-chips { display: flex; flex-wrap: wrap; gap: 0.35rem; padding: 0.5rem 0.75rem; border-bottom: 1px solid var(--border); }
.chip { min-height: 30px; padding: 0.15rem 0.55rem; background: var(--elevated); color: var(--text-muted); border: 1px solid var(--border); border-radius: 999px; cursor: pointer; font-size: 0.8rem; }
.chip.active { color: var(--text); border-color: var(--indigo); }
.search-results { list-style: none; margin: 0; padding: 0.35rem; max-height: 55vh; overflow-y: auto; }
.search-results li a { display: flex; align-items: center; justify-content: space-between; padding: 0.55rem 0.75rem; border-radius: 8px; color: var(--text); }
.search-results li.selected a, .search-results li a:hover { background: var(--elevated); text-decoration: none; }

.mobile-only { display: none; }

@media (max-width: 1023px) {
  .doc-shell { grid-template-columns: minmax(0, 1fr) 200px; }
  .mobile-only { display: inline-flex; align-items: center; justify-content: center; }
  .left-rail { display: none; position: fixed; top: 3.5rem; left: 0; bottom: 0; width: 260px; padding: 1rem; background: var(--surface-solid); border-right: 1px solid var(--border); z-index: 45; }
  .left-rail.open { display: block; }
}

@media (max-width: 767px) {
  .doc-shell { grid-template-columns: minmax(0, 1fr); padding: 1rem 0.75rem; }
  .right-rail { display: none; }
  .icon-btn, .search-trigger, .copy-btn, .chip { min-height: 44px; min-width: 44px; }
  .timeline-stream { padding-left: 0.85rem; }
}

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { transition: none !important; animation: none !important; }
  .reveal-card { opacity: 1 !important; transform: none !important; }
}
"#;

const DOC_JS: &str = r#"(function () {
  var root = document.documentElement;
  try {
    var saved = localStorage.getItem('veyll-doc-theme');
    if (saved === 'light' || saved === 'dark') {
      root.setAttribute('data-theme', saved);
    }
  } catch (e) {}

  var themeBtn = document.getElementById('theme-toggle');
  if (themeBtn) {
    themeBtn.addEventListener('click', function () {
      var next = root.getAttribute('data-theme') === 'light' ? 'dark' : 'light';
      root.setAttribute('data-theme', next);
      try { localStorage.setItem('veyll-doc-theme', next); } catch (e) {}
    });
  }

  var drawerBtn = document.getElementById('drawer-toggle');
  var leftRail = document.getElementById('left-rail');
  if (drawerBtn && leftRail) {
    drawerBtn.addEventListener('click', function () {
      leftRail.classList.toggle('open');
    });
  }

  // Reading progress hairline
  var fill = document.getElementById('progress-fill');
  function updateProgress() {
    if (!fill) return;
    var max = document.documentElement.scrollHeight - window.innerHeight;
    var pct = max > 0 ? Math.min(1, Math.max(0, window.scrollY / max)) : 1;
    fill.style.transform = 'scaleX(' + pct.toFixed(4) + ')';
  }
  window.addEventListener('scroll', updateProgress, { passive: true });
  updateProgress();

  // Scroll-reveal & left-margin timeline spine illumination
  var reduced = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  var reveals = document.querySelectorAll('.reveal-card');
  if (reduced || !('IntersectionObserver' in window)) {
    reveals.forEach(function (el) { el.classList.add('is-visible'); });
  } else {
    var obs = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (entry.isIntersecting) {
          entry.target.classList.add('is-visible');
          if (entry.target.classList.contains('item-card')) {
            entry.target.classList.add('spine-lit');
          }
        }
      });
    }, { threshold: 0.08 });
    reveals.forEach(function (el) { obs.observe(el); });
  }

  // Copyable code blocks
  document.querySelectorAll('[data-copy]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var pre = btn.closest('.code-block').querySelector('pre');
      var txt = pre ? pre.innerText : '';
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(txt);
      }
      btn.textContent = '● Copied';
      setTimeout(function () { btn.textContent = 'Copy'; }, 1400);
    });
  });

  // Offline Command-Palette Search
  var modal = document.getElementById('search-modal');
  var openBtn = document.getElementById('search-open');
  var closeBtn = document.getElementById('search-close');
  var backdrop = document.getElementById('search-backdrop');
  var input = document.getElementById('search-input');
  var resultsEl = document.getElementById('search-results');
  var chips = document.querySelectorAll('#search-chips .chip');
  var activeFilter = 'all';
  var selectedIdx = 0;

  function openSearch() {
    if (!modal) return;
    modal.hidden = false;
    if (input) { input.focus(); renderSearch(); }
  }
  function closeSearch() {
    if (!modal) return;
    modal.hidden = true;
  }

  if (openBtn) openBtn.addEventListener('click', openSearch);
  if (closeBtn) closeBtn.addEventListener('click', closeSearch);
  if (backdrop) backdrop.addEventListener('click', closeSearch);

  chips.forEach(function (chip) {
    chip.addEventListener('click', function () {
      chips.forEach(function (c) { c.classList.remove('active'); });
      chip.classList.add('active');
      activeFilter = chip.getAttribute('data-filter') || 'all';
      selectedIdx = 0;
      renderSearch();
    });
  });

  function renderSearch() {
    if (!resultsEl) return;
    var index = window.__VEYLL_SEARCH_INDEX__ || [];
    var rel = resultsEl.getAttribute('data-rel-prefix') || './';
    var q = (input ? input.value : '').trim().toLowerCase();
    var kindFilter = activeFilter;
    ['fn:', 'state:', 'constraint:', 'invariant:', 'branch:', 'type:', 'mod:'].forEach(function (pfx) {
      if (q.indexOf(pfx) === 0) {
        kindFilter = pfx.slice(0, -1);
        q = q.slice(pfx.length).trim();
      }
    });

    var matches = index.filter(function (entry) {
      if (kindFilter !== 'all' && entry.kind !== kindFilter) return false;
      if (!q) return true;
      return entry.name.toLowerCase().indexOf(q) !== -1 || entry.module.toLowerCase().indexOf(q) !== -1;
    }).slice(0, 25);

    if (selectedIdx >= matches.length) selectedIdx = 0;
    resultsEl.innerHTML = '';
    matches.forEach(function (m, idx) {
      var li = document.createElement('li');
      if (idx === selectedIdx) li.className = 'selected';
      var a = document.createElement('a');
      a.href = rel + m.href;
      a.innerHTML = '<span><strong>' + m.kind + '</strong> ' + m.name + ' <small>(' + m.package + '::' + m.module + ')</small></span>';
      a.addEventListener('click', closeSearch);
      li.appendChild(a);
      resultsEl.appendChild(li);
    });
  }

  if (input) {
    input.addEventListener('input', function () { selectedIdx = 0; renderSearch(); });
  }

  document.addEventListener('keydown', function (e) {
    if ((e.key === '/' && document.activeElement !== input) || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k')) {
      e.preventDefault();
      openSearch();
    } else if (e.key === 'Escape' && modal && !modal.hidden) {
      closeSearch();
    } else if (modal && !modal.hidden) {
      var items = resultsEl ? resultsEl.querySelectorAll('li') : [];
      if (e.key === 'ArrowDown' && items.length > 0) {
        e.preventDefault();
        selectedIdx = (selectedIdx + 1) % items.length;
        renderSearch();
      } else if (e.key === 'ArrowUp' && items.length > 0) {
        e.preventDefault();
        selectedIdx = (selectedIdx + items.length - 1) % items.length;
        renderSearch();
      } else if (e.key === 'Enter' && items[selectedIdx]) {
        var link = items[selectedIdx].querySelector('a');
        if (link) link.click();
      }
    }
  });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_docsite_markdown_special_sections_and_links() {
        let mut targets = BTreeMap::new();
        targets.insert(
            "Balance".to_string(),
            "pkg/mod.html#state-Balance".to_string(),
        );
        let mut broken = BTreeSet::new();
        let lines = vec![
            "Tracks [`Balance`] across ticks and [`MissingSym`].".to_string(),
            "# Examples".to_string(),
            "```vyl".to_string(),
            "state Balance(t) : Int = 100".to_string(),
            "```".to_string(),
        ];
        let html = render_doc_markdown(&lines, "../", &targets, &mut broken, true);
        assert!(html.contains("intra-link"));
        assert!(html.contains("pkg/mod.html#state-Balance"));
        assert!(html.contains("section-examples"));
        assert!(html.contains("tok-kw"));
        assert!(broken.contains("MissingSym"));
        assert!(!broken.contains("Balance"));
    }

    #[test]
    fn test_docsite_zero_external_urls() {
        assert!(!DOC_CSS.contains("http://") && !DOC_CSS.contains("https://"));
        assert!(!DOC_JS.contains("http://") && !DOC_JS.contains("https://"));
        assert!(DOC_CSS.contains("prefers-reduced-motion: reduce"));
        assert!(DOC_CSS.contains("767px"));
        assert!(DOC_CSS.contains("1023px"));
    }
}

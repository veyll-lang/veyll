//! Documentation generator (`veyl doc`) for `.vyl` modules in Markdown and HTML.

use veyl_hir::{HirModule, Quantifier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormat {
    Markdown,
    Html,
}

impl DocFormat {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "html" => Some(Self::Html),
            _ => None,
        }
    }
}

pub fn generate_docs(hir: &HirModule, source_name: &str, format: DocFormat) -> String {
    let md = generate_markdown(hir, source_name);
    match format {
        DocFormat::Markdown => md,
        DocFormat::Html => wrap_html(source_name, &md),
    }
}

fn generate_markdown(hir: &HirModule, source_name: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Veyll Module Documentation — `{}`\n\n",
        source_name
    ));

    if !hir.states.is_empty() {
        out.push_str("## Temporal States\n\n");
        for s in &hir.states {
            out.push_str(&format!(
                "### `state {}({}) : {}`\n\n",
                s.name, s.temporal_param, s.ty
            ));
            push_doc(&mut out, &s.doc);
        }
    }

    if !hir.consts.is_empty() {
        out.push_str("## Constants\n\n");
        for c in &hir.consts {
            out.push_str(&format!("### `const {} : {}`\n\n", c.name, c.ty));
            push_doc(&mut out, &c.doc);
        }
    }

    if !hir.structs.is_empty() {
        out.push_str("## Structs\n\n");
        for st in &hir.structs {
            let fields: Vec<String> = st
                .fields
                .iter()
                .map(|f| format!("{}: {}", f.name, f.ty))
                .collect();
            out.push_str(&format!(
                "### `struct {} {{ {} }}`\n\n",
                st.name,
                fields.join(", ")
            ));
            push_doc(&mut out, &st.doc);
        }
    }

    if !hir.enums.is_empty() {
        out.push_str("## Enums\n\n");
        for en in &hir.enums {
            let vars: Vec<String> = en.variants.iter().map(|v| v.name.clone()).collect();
            out.push_str(&format!(
                "### `enum {} {{ {} }}`\n\n",
                en.name,
                vars.join(", ")
            ));
            push_doc(&mut out, &en.doc);
        }
    }

    if !hir.traits.is_empty() {
        out.push_str("## Traits\n\n");
        for tr in &hir.traits {
            out.push_str(&format!("### `trait {}`\n\n", tr.name));
            push_doc(&mut out, &tr.doc);
            for m in &tr.methods {
                let ps: Vec<String> = m
                    .params
                    .iter()
                    .map(|p| format!("{}: {}", p.name, p.ty))
                    .collect();
                let ret = m
                    .return_type
                    .as_ref()
                    .map(|t| format!(" : {}", t))
                    .unwrap_or_default();
                out.push_str(&format!("- `fn {}({}){}`\n", m.name, ps.join(", "), ret));
            }
            out.push('\n');
        }
    }

    if !hir.constraints.is_empty() {
        out.push_str("## Constraints & Invariants\n\n");
        for c in &hir.constraints {
            let kw = if c.is_invariant {
                "invariant"
            } else {
                "constraint"
            };
            let q = match c.quantifier {
                Quantifier::Forall => "forall",
                Quantifier::Exists => "exists",
            };
            out.push_str(&format!(
                "### `{} {}` (`{} {}`)\n\n",
                kw, c.name, q, c.temporal_param
            ));
            push_doc(&mut out, &c.doc);
        }
    }

    if !hir.branches.is_empty() {
        out.push_str("## Reversible Branches\n\n");
        for b in &hir.branches {
            let ps: Vec<String> = b
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            out.push_str(&format!("### `branch {}({})`\n\n", b.name, ps.join(", ")));
            push_doc(&mut out, &b.doc);
        }
    }

    if !hir.functions.is_empty() {
        out.push_str("## Functions\n\n");
        for f in &hir.functions {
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
            out.push_str(&format!(
                "### `fn {}({}){}`\n\n",
                f.name,
                ps.join(", "),
                ret
            ));
            push_doc(&mut out, &f.doc);
        }
    }

    out
}

fn push_doc(out: &mut String, doc: &[String]) {
    if !doc.is_empty() {
        for line in doc {
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }
}

fn wrap_html(title: &str, markdown: &str) -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let escaped = markdown
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Veyll Docs — {title}</title>
<style>
  body {{ background: #0A0C10; color: #F1F3F7; font-family: Inter, system-ui, sans-serif; margin: 0; padding: 2rem; }}
  main {{ max-width: 880px; margin: 0 auto; background: #151923; border: 1px solid #232A3B; padding: 2rem; }}
  h1 {{ color: #5B6BF8; margin-top: 0; }}
  pre {{ background: #0F1219; border: 1px solid #232A3B; padding: 1rem; overflow-x: auto; font-family: 'JetBrains Mono', monospace; font-size: 0.9rem; line-height: 1.5; }}
</style>
</head>
<body>
<main>
  <h1>Veyll {ver} · Documentation</h1>
  <pre>{escaped}</pre>
</main>
</body>
</html>
"#
    )
}

//! `veyl-lsp` — Language Server Protocol (JSON-RPC 2.0) engine for Veyll v0.6.0.
//!
//! Provides diagnostics (syntax, typechecking, and temporal constraint pruning),
//! hover documentation, go-to-definition, whole-word rename, document symbols,
//! and temporal inlay hints (`●`, `▲`, `✕`) over stdio or in-process calls.

use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use veyl_hir::lower_module;
use veyl_hir::module_loader::load_project_module_from_source;
use veyl_query::{QueryDatabase, QueryStats};
use veyl_solver::solve_module;
use veyl_syntax::ast::Item;
use veyl_syntax::parse_file;
use veyl_syntax::span::{FileId, Span};

/// Stateful LSP server handling JSON-RPC 2.0 messages deterministically.
#[derive(Debug, Default)]
pub struct LspServer {
    documents: BTreeMap<String, String>,
    query_db: QueryDatabase,
    shutdown_requested: bool,
}

#[derive(Debug, Clone)]
struct SymbolInfo {
    name: String,
    kind: u64, // LSP SymbolKind
    detail: String,
    doc: Vec<String>,
    span: Span,
}

impl LspServer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_shutdown(&self) -> bool {
        self.shutdown_requested
    }

    pub fn query_stats(&self) -> &QueryStats {
        self.query_db.stats()
    }

    /// Process a single incoming JSON-RPC 2.0 message and return zero or more outgoing messages
    /// (responses and/or `textDocument/publishDiagnostics` notifications).
    pub fn handle_message(&mut self, msg: Value) -> Vec<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "capabilities": {
                            "textDocumentSync": 1,
                            "hoverProvider": true,
                            "definitionProvider": true,
                            "renameProvider": true,
                            "inlayHintProvider": true,
                            "documentSymbolProvider": true,
                            "completionProvider": {
                                "triggerCharacters": [".", ":"]
                            }
                        },
                        "serverInfo": {
                            "name": "veyl-lsp",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }
                });
                vec![resp]
            }
            "initialized" => Vec::new(),
            "shutdown" => {
                self.shutdown_requested = true;
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": Value::Null })]
            }
            "exit" => Vec::new(),
            "textDocument/didOpen" => {
                if let (Some(uri), Some(text)) = (
                    params.pointer("/textDocument/uri").and_then(|v| v.as_str()),
                    params
                        .pointer("/textDocument/text")
                        .and_then(|v| v.as_str()),
                ) {
                    self.documents.insert(uri.to_string(), text.to_string());
                    return vec![self.publish_diagnostics(uri, text)];
                }
                Vec::new()
            }
            "textDocument/didChange" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) {
                    if let Some(text) = params
                        .pointer("/contentChanges/0/text")
                        .and_then(|v| v.as_str())
                    {
                        self.documents.insert(uri.to_string(), text.to_string());
                        return vec![self.publish_diagnostics(uri, text)];
                    }
                }
                Vec::new()
            }
            "textDocument/didSave" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) {
                    if let Some(text) = self.documents.get(uri).cloned() {
                        return vec![self.publish_diagnostics(uri, &text)];
                    }
                }
                Vec::new()
            }
            "textDocument/didClose" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) {
                    self.documents.remove(uri);
                }
                Vec::new()
            }
            "textDocument/hover" => {
                let result = self.handle_hover(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            "textDocument/definition" => {
                let result = self.handle_definition(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            "textDocument/rename" => {
                let result = self.handle_rename(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            "textDocument/inlayHint" => {
                let result = self.handle_inlay_hints(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            "textDocument/documentSymbol" => {
                let result = self.handle_document_symbols(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            "textDocument/completion" => {
                let result = self.handle_completion(&params);
                vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })]
            }
            _ => {
                if let Some(req_id) = id {
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": {
                            "code": -32601,
                            "message": format!("Method not found: {}", method)
                        }
                    })]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn publish_diagnostics(&mut self, uri: &str, text: &str) -> Value {
        let mut diagnostics = Vec::new();
        let doc_path = Path::new(uri);
        self.query_db.set_file_content(doc_path, text);
        let parse_errs = match self.query_db.parse_query(doc_path) {
            Ok((_, errs, _)) => errs,
            Err(errs) => errs,
        };
        for err in &parse_errs {
            diagnostics.push(json!({
                "range": span_to_lsp_range(err.span),
                "severity": 1,
                "source": "veyl-syntax",
                "message": err.message,
            }));
        }

        if parse_errs.is_empty() {
            let hir_res = if let Some(fs_path) =
                uri_to_fs_path(uri).filter(|p| p.parent().is_some_and(|parent| parent.exists()))
            {
                load_project_module_from_source(&fs_path, text)
                    .map(|(hir, _)| std::sync::Arc::new(hir))
            } else {
                self.query_db.hir_query(doc_path)
            };
            match hir_res {
                Err(errs) => {
                    for err in errs {
                        diagnostics.push(json!({
                            "range": span_to_lsp_range(err.span),
                            "severity": 1,
                            "source": "veyl-hir",
                            "message": err.message,
                        }));
                    }
                }
                Ok(hir) => match solve_module(&hir) {
                    Err(errs) => {
                        for err in errs {
                            diagnostics.push(json!({
                                "range": span_to_lsp_range(err.span),
                                "severity": 1,
                                "source": "veyl-solver",
                                "message": err.message,
                            }));
                        }
                    }
                    Ok(res) => {
                        for p in res.pruned {
                            diagnostics.push(json!({
                                "range": span_to_lsp_range(p.span),
                                "severity": 2,
                                "source": "veyl-solver",
                                "message": format!(
                                    "✕ PRUNED timeline #{:02}: constraint `{}` violated at t={:02} ({})",
                                    p.timeline_id.0, p.constraint_name, p.violation_tick, p.violation_value
                                ),
                            }));
                        }
                    }
                },
            }
        }

        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": diagnostics
            }
        })
    }

    fn handle_hover(&self, params: &Value) -> Value {
        let Some((uri, text, line, col)) = self.extract_doc_pos(params) else {
            return Value::Null;
        };
        let _ = uri;
        let Some(ident) = ident_at_position(text, line, col) else {
            return Value::Null;
        };
        let symbols = collect_symbols(text);
        if let Some(sym) = symbols.into_iter().find(|s| s.name == ident) {
            let mut md = format!("```veyll\n{}\n```", sym.detail);
            if !sym.doc.is_empty() {
                md.push_str("\n\n");
                md.push_str(&sym.doc.join("\n"));
            }
            return json!({
                "contents": {
                    "kind": "markdown",
                    "value": md
                }
            });
        }
        Value::Null
    }

    fn handle_definition(&self, params: &Value) -> Value {
        let Some((uri, text, line, col)) = self.extract_doc_pos(params) else {
            return Value::Null;
        };
        let Some(ident) = ident_at_position(text, line, col) else {
            return Value::Null;
        };
        let symbols = collect_symbols(text);
        if let Some(sym) = symbols.into_iter().find(|s| s.name == ident) {
            return json!({
                "uri": uri,
                "range": span_to_lsp_range(sym.span)
            });
        }
        Value::Null
    }

    fn handle_rename(&self, params: &Value) -> Value {
        let Some((uri, text, line, col)) = self.extract_doc_pos(params) else {
            return Value::Null;
        };
        let Some(new_name) = params.get("newName").and_then(|v| v.as_str()) else {
            return Value::Null;
        };
        let Some(old_name) = ident_at_position(text, line, col) else {
            return Value::Null;
        };

        let mut edits = Vec::new();
        for (line_idx, line_str) in text.lines().enumerate() {
            let mut search_from = 0usize;
            while let Some(rel) = line_str[search_from..].find(&old_name) {
                let start = search_from + rel;
                let end = start + old_name.len();
                let left_ok =
                    start == 0 || !is_ident_char(line_str[..start].chars().next_back().unwrap());
                let right_ok = end == line_str.len()
                    || !is_ident_char(line_str[end..].chars().next().unwrap());
                if left_ok && right_ok {
                    edits.push(json!({
                        "range": {
                            "start": { "line": line_idx, "character": start },
                            "end": { "line": line_idx, "character": end }
                        },
                        "newText": new_name
                    }));
                }
                search_from = end;
            }
        }

        json!({
            "changes": {
                uri: edits
            }
        })
    }

    fn handle_inlay_hints(&self, params: &Value) -> Value {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) else {
            return json!([]);
        };
        let Some(text) = self.documents.get(uri) else {
            return json!([]);
        };
        let parsed = parse_file(FileId::new(0), text);
        if !parsed.errors.is_empty() {
            return json!([]);
        }
        let items = parsed.module.items.clone();
        let Ok(hir) = lower_module(parsed.module) else {
            return json!([]);
        };
        let Ok(solve_res) = solve_module(&hir) else {
            return json!([]);
        };

        let mut hints = Vec::new();
        for item in items {
            if let Item::Constraint(c) = item {
                let pruned = solve_res
                    .pruned
                    .iter()
                    .find(|p| p.constraint_name == c.name.0);
                let label = if let Some(p) = pruned {
                    format!("✕ PRUNED @ t={:02}", p.violation_tick)
                } else {
                    "● VERIFIED".to_string()
                };
                let line = c.span.start_loc.line.saturating_sub(1);
                let col = c.span.end_loc.column.saturating_sub(1);
                hints.push(json!({
                    "position": { "line": line, "character": col },
                    "label": format!("  {}", label),
                    "kind": 1,
                    "paddingLeft": true
                }));
            }
        }
        if let Some(conv) = solve_res.converged.first() {
            let last_line = text.lines().count().saturating_sub(1);
            hints.push(json!({
                "position": { "line": last_line, "character": 0 },
                "label": format!("▲ CONVERGED -> {}", conv.state_hash.short()),
                "kind": 1
            }));
        }
        Value::Array(hints)
    }

    fn handle_document_symbols(&self, params: &Value) -> Value {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) else {
            return json!([]);
        };
        let Some(text) = self.documents.get(uri) else {
            return json!([]);
        };
        let syms = collect_symbols(text);
        let out: Vec<Value> = syms
            .into_iter()
            .map(|s| {
                let range = span_to_lsp_range(s.span);
                json!({
                    "name": s.name,
                    "detail": s.detail,
                    "kind": s.kind,
                    "range": range,
                    "selectionRange": range
                })
            })
            .collect();
        Value::Array(out)
    }

    fn handle_completion(&self, params: &Value) -> Value {
        let mut items = Vec::new();
        if let Some(uri) = params.pointer("/textDocument/uri").and_then(|v| v.as_str()) {
            if let Some(text) = self.documents.get(uri) {
                for sym in collect_symbols(text) {
                    items.push(json!({
                        "label": sym.name,
                        "kind": sym.kind,
                        "detail": sym.detail,
                    }));
                }
            }
        }
        const KEYWORDS: &[&str] = &[
            "state",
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
            "const",
            "let",
            "if",
            "else",
            "match",
            "for",
            "while",
            "return",
            "assert",
            "assume",
            "requires",
            "ensures",
            "modifies",
            "forall",
            "exists",
            "use",
            "pub",
            "test",
        ];
        for kw in KEYWORDS {
            items.push(json!({
                "label": kw,
                "kind": 14, // Keyword
                "detail": "Veyll keyword",
            }));
        }
        const TYPES_AND_STD: &[&str] = &[
            "Int",
            "Float",
            "Bool",
            "String",
            "Option",
            "Result",
            "List",
            "Map",
            "std::core",
            "std::math",
            "std::collections",
            "std::string",
            "std::linalg",
            "std::graph",
            "std::encoding",
            "std::csv",
            "std::stats",
        ];
        for ty in TYPES_AND_STD {
            items.push(json!({
                "label": ty,
                "kind": 9, // Module / Type
                "detail": "Veyll built-in type or std module",
            }));
        }
        Value::Array(items)
    }

    fn extract_doc_pos<'a>(
        &'a self,
        params: &'a Value,
    ) -> Option<(&'a str, &'a str, usize, usize)> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let text = self.documents.get(uri)?.as_str();
        let line = params.pointer("/position/line")?.as_u64()? as usize;
        let col = params.pointer("/position/character")?.as_u64()? as usize;
        Some((uri, text, line, col))
    }
}

/// Run the blocking LSP stdio loop (`Content-Length` framed JSON-RPC 2.0).
pub fn run_stdio_server() -> Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut server = LspServer::new();

    while let Some(msg) = read_lsp_message(&mut reader)? {
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let responses = server.handle_message(msg.clone());
        for resp in responses {
            write_lsp_message(&mut writer, &resp)?;
        }
        if method == "exit" {
            break;
        }
    }
    Ok(())
}

fn read_lsp_message(reader: &mut impl BufRead) -> Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(len_str) = trimmed.strip_prefix("Content-Length:") {
            content_length = len_str.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val: Value = serde_json::from_slice(&buf)?;
    Ok(Some(val))
}

fn write_lsp_message(writer: &mut impl Write, msg: &Value) -> Result<()> {
    let body = serde_json::to_string(msg)?;
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()?;
    Ok(())
}

fn span_to_lsp_range(span: Span) -> Value {
    let sl = span.start_loc.line.saturating_sub(1);
    let sc = span.start_loc.column.saturating_sub(1);
    let el = span.end_loc.line.saturating_sub(1);
    let ec = span.end_loc.column.saturating_sub(1);
    json!({
        "start": { "line": sl, "character": sc },
        "end": { "line": el, "character": ec }
    })
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn ident_at_position(text: &str, line: usize, col: usize) -> Option<String> {
    let line_str = text.lines().nth(line)?;
    let chars: Vec<char> = line_str.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    if !is_ident_char(chars[idx]) {
        return None;
    }
    let mut start = idx;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

fn collect_symbols(text: &str) -> Vec<SymbolInfo> {
    let parsed = parse_file(FileId::new(0), text);
    let mut out = Vec::new();
    for item in parsed.module.items {
        match item {
            Item::State(s) => out.push(SymbolInfo {
                name: s.name.0.clone(),
                kind: 13, // Variable
                detail: format!("state {}({}) : {}", s.name.0, s.temporal_param.0, s.ty),
                doc: s.doc,
                span: s.span,
            }),
            Item::Const(c) => out.push(SymbolInfo {
                name: c.name.0.clone(),
                kind: 14, // Constant
                detail: format!("const {} : {}", c.name.0, c.ty),
                doc: c.doc,
                span: c.span,
            }),
            Item::Struct(st) => out.push(SymbolInfo {
                name: st.name.0.clone(),
                kind: 23, // Struct
                detail: format!("struct {}", st.name.0),
                doc: st.doc,
                span: st.span,
            }),
            Item::Enum(en) => out.push(SymbolInfo {
                name: en.name.0.clone(),
                kind: 10, // Enum
                detail: format!("enum {}", en.name.0),
                doc: en.doc,
                span: en.span,
            }),
            Item::Trait(tr) => out.push(SymbolInfo {
                name: tr.name.0.clone(),
                kind: 11, // Interface
                detail: format!("trait {}", tr.name.0),
                doc: tr.doc,
                span: tr.span,
            }),
            Item::Constraint(c) => out.push(SymbolInfo {
                name: c.name.0.clone(),
                kind: 19, // Object/Invariant
                detail: format!("constraint {}", c.name.0),
                doc: c.doc,
                span: c.span,
            }),
            Item::Branch(b) => out.push(SymbolInfo {
                name: b.name.0.clone(),
                kind: 6, // Method
                detail: format!("branch {}", b.name.0),
                doc: b.doc,
                span: b.span,
            }),
            Item::Function(f) => out.push(SymbolInfo {
                name: f.name.0.clone(),
                kind: 12, // Function
                detail: format!("fn {}", f.name.0),
                doc: f.doc,
                span: f.span,
            }),
            _ => {}
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn uri_to_fs_path(uri: &str) -> Option<PathBuf> {
    if let Some(rest) = uri.strip_prefix("file://") {
        let decoded = percent_decode(rest);
        let trimmed = if cfg!(windows) {
            let bytes = decoded.as_bytes();
            if bytes.len() >= 3
                && bytes[0] == b'/'
                && bytes[1].is_ascii_alphabetic()
                && bytes[2] == b':'
            {
                &decoded[1..]
            } else {
                decoded.as_str()
            }
        } else {
            decoded.as_str()
        };
        let p = PathBuf::from(trimmed);
        return Some(p);
    }
    let p = PathBuf::from(uri);
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lsp_lifecycle_diagnostics_hover_definition_rename_inlay() {
        let mut srv = LspServer::new();
        let init = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }));
        assert_eq!(init.len(), 1);
        assert!(init[0]["result"]["capabilities"]["hoverProvider"] == true);

        let src = r#"/// Account balance indexed by logical time.
state Balance(t) : Int = 1000
constraint NonNeg { forall t: Balance(t) >= 0 }
branch spend(amt: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amt
  revert ~> Balance(t + 1) = Balance(t)
}
fn main() { spend(1500) }
"#;
        let uri = "file:///ledger.vyl";
        let diags = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": { "uri": uri, "languageId": "veyll", "version": 1, "text": src }
            }
        }));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0]["method"], "textDocument/publishDiagnostics");
        let diag_arr = diags[0]["params"]["diagnostics"].as_array().unwrap();
        assert!(
            !diag_arr.is_empty(),
            "expected pruned branch warning diagnostic"
        );
        assert!(diag_arr[0]["message"].as_str().unwrap().contains("PRUNED"));

        // Hover on `Balance` at line 1, char 6
        let hover = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": uri }, "position": { "line": 1, "character": 6 } }
        }));
        let hover_val = hover[0]["result"]["contents"]["value"].as_str().unwrap();
        assert!(hover_val.contains("state Balance(t) : Int"));
        assert!(hover_val.contains("Account balance"));

        // Definition on `Balance` in `constraint NonNeg` (line 2, char 30)
        let def = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": uri }, "position": { "line": 2, "character": 30 } }
        }));
        assert_eq!(def[0]["result"]["range"]["start"]["line"], 1);

        // Inlay hints
        let hints = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/inlayHint",
            "params": { "textDocument": { "uri": uri } }
        }));
        assert!(!hints[0]["result"].as_array().unwrap().is_empty());

        // Rename `Balance` -> `Funds`
        let rename = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 1, "character": 6 },
                "newName": "Funds"
            }
        }));
        assert!(
            rename[0]["result"]["changes"][uri]
                .as_array()
                .unwrap()
                .len()
                >= 4
        );

        // Completion items
        let comp = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 7, "character": 12 }
            }
        }));
        let items = comp[0]["result"].as_array().unwrap();
        assert!(items.iter().any(|it| it["label"] == "Balance"));
        assert!(items.iter().any(|it| it["label"] == "NonNeg"));
        assert!(items.iter().any(|it| it["label"] == "constraint"));

        let shut = srv.handle_message(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "shutdown",
            "params": {}
        }));
        assert!(srv.is_shutdown());
        assert!(shut[0]["result"].is_null());
    }

    #[test]
    fn test_uri_to_fs_path_and_std_imports() {
        let p =
            uri_to_fs_path("file:///d%3A/Projects/veyll-lang/packages/double-entry/src/lib.vyl")
                .expect("should parse file URI");
        let s = p.to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            assert_eq!(
                s,
                "d:/Projects/veyll-lang/packages/double-entry/src/lib.vyl"
            );
        } else {
            assert_eq!(
                s,
                "/d:/Projects/veyll-lang/packages/double-entry/src/lib.vyl"
            );
        }
    }
}

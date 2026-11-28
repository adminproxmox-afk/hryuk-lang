//! Small LSP server backed by the HRYUK lexer, parser and semantic compiler.
use crate::{Analyzer, Compiler, Lexer, Parser, TokenKind};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
};

const MAX_MESSAGE: usize = 16 * 1024 * 1024;

pub fn run() -> io::Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut documents: HashMap<String, String> = HashMap::new();
    while let Some(message) = read_message(&mut input)? {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let mut response = None;
        match method {
            "initialize" => {
                response = Some(json!({"capabilities": {
                "textDocumentSync": 1,
                "completionProvider": {"triggerCharacters": [".", "("]},
                "hoverProvider": true
            }, "serverInfo": {"name":"HRYUK language service", "version": env!("CARGO_PKG_VERSION")}}))
            }
            "initialized" | "$ /cancelRequest" => {}
            "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                    let text = params
                        .pointer("/textDocument/text")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            params
                                .pointer("/contentChanges/0/text")
                                .and_then(Value::as_str)
                        });
                    if let Some(text) = text {
                        documents.insert(uri.to_owned(), text.to_owned());
                        publish_diagnostics(&mut output, uri, text)?;
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                    documents.remove(uri);
                    notify(
                        &mut output,
                        "textDocument/publishDiagnostics",
                        json!({"uri":uri,"diagnostics":[]}),
                    )?;
                }
            }
            "textDocument/completion" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let text = documents.get(uri).map(String::as_str).unwrap_or("");
                response = Some(completions(text));
            }
            "textDocument/hover" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let text = documents.get(uri).map(String::as_str).unwrap_or("");
                response = Some(hover(text, &params));
            }
            "shutdown" => response = Some(Value::Null),
            "exit" => break,
            _ => {
                if id.is_some() {
                    response = Some(Value::Null)
                }
            }
        }
        if let (Some(id), Some(result)) = (id, response) {
            send(
                &mut output,
                json!({"jsonrpc":"2.0", "id":id, "result":result}),
            )?;
        }
    }
    Ok(())
}

fn read_message(reader: &mut impl Read) -> io::Result<Option<Value>> {
    let mut header = Vec::new();
    let mut byte = [0];
    loop {
        if reader.read(&mut byte)? == 0 {
            return Ok(None);
        }
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
        if header.len() > 8192 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "LSP header too large",
            ));
        }
    }
    let header = String::from_utf8_lossy(&header);
    let length = header
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Missing Content-Length"))?;
    if length > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "LSP message too large",
        ));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn send(writer: &mut impl Write, message: Value) -> io::Result<()> {
    let body = serde_json::to_vec(&message).map_err(io::Error::other)?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}
fn notify(writer: &mut impl Write, method: &str, params: Value) -> io::Result<()> {
    send(
        writer,
        json!({"jsonrpc":"2.0", "method":method, "params":params}),
    )
}

fn publish_diagnostics(writer: &mut impl Write, uri: &str, source: &str) -> io::Result<()> {
    let path = uri_to_path(uri);
    let mut local = Vec::new();
    for mut item in diagnostics_for(source, path.as_deref()) {
        let Some(origin) = item.get_mut("x_hryuk_origin") else {
            local.push(item);
            continue;
        };
        let origin_path = origin
            .get("path")
            .and_then(Value::as_str)
            .map(std::path::PathBuf::from);
        let line = origin.get("line").and_then(Value::as_u64).unwrap_or(1) as usize;
        let column = origin.get("column").and_then(Value::as_u64).unwrap_or(1) as usize;
        let length = origin.get("length").and_then(Value::as_u64).unwrap_or(1) as usize;
        item.as_object_mut().unwrap().remove("x_hryuk_origin");
        let is_local = match (&origin_path, &path) {
            (Some(a), Some(b)) => a == b || a.canonicalize().ok() == b.canonicalize().ok(),
            _ => true,
        };
        if is_local {
            local.push(item);
        } else if let Some(origin_path) = origin_path {
            let origin_uri = path_to_uri(&origin_path);
            let text = std::fs::read_to_string(&origin_path).unwrap_or_default();
            let imported_item = diagnostic(
                &text,
                line,
                column,
                length,
                item["message"].as_str().unwrap_or("Ошибка HRYUK"),
            );
            notify(
                writer,
                "textDocument/publishDiagnostics",
                json!({"uri":origin_uri,"diagnostics":[imported_item]}),
            )?;
        }
    }
    notify(
        writer,
        "textDocument/publishDiagnostics",
        json!({"uri":uri,"diagnostics":local}),
    )
}

fn path_to_uri(path: &std::path::Path) -> String {
    let mut path = path.to_string_lossy().replace('\\', "/");
    if let Some(normalized) = path.strip_prefix("//?/") {
        path = normalized.to_owned();
    }
    let path = path
        .as_bytes()
        .iter()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"/-._~:".contains(byte) {
                (*byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect::<String>();
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

fn uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(raw.len());
    let input = raw.as_bytes();
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' && index + 2 < input.len() {
            let hex = std::str::from_utf8(&input[index + 1..index + 3]).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            bytes.push(input[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(bytes).ok()?;
    #[cfg(windows)]
    let decoded = decoded.strip_prefix('/').unwrap_or(&decoded).to_owned();
    Some(std::path::PathBuf::from(decoded))
}

#[cfg(test)]
fn diagnostics(source: &str) -> Vec<Value> {
    diagnostics_for(source, None)
}

fn diagnostics_for(source: &str, path: Option<&std::path::Path>) -> Vec<Value> {
    let tokens = match Lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(error) => {
            return vec![diagnostic(
                source,
                error.line,
                error.column,
                1,
                &error.message,
            )];
        }
    };
    let ast = match Parser::new(tokens.clone()).parse() {
        Ok(ast) => ast,
        Err(error) => {
            return vec![diagnostic(
                source,
                error.line,
                error.column,
                1,
                &error.message,
            )];
        }
    };
    let ast = if tokens.iter().any(|t| t.kind == TokenKind::Import) {
        if let Some(path) = path {
            match crate::project::load_source_with_override(path, source) {
                Ok(loaded) => loaded,
                Err(message) => return vec![diagnostic(source, 1, 1, 1, &message)],
            }
        } else {
            return vec![];
        }
    } else {
        ast
    };
    if let Err(error) = Analyzer::analyze(&ast) {
        return vec![diagnostic_from_error(
            source,
            error.line,
            error.column,
            error.length.max(1),
            &error.message,
            error.source.as_deref(),
        )];
    }
    if let Err(error) = Compiler::compile(&ast) {
        return vec![diagnostic_from_error(
            source,
            error.line,
            error.column,
            error.length.max(1),
            &error.message,
            error.source.as_deref(),
        )];
    }
    vec![]
}

fn diagnostic(source: &str, line: usize, column: usize, length: usize, message: &str) -> Value {
    let line_index = line.saturating_sub(1);
    let text = source.lines().nth(line_index).unwrap_or("");
    let char_index = column.saturating_sub(1);
    let start = text
        .chars()
        .take(char_index)
        .map(char::len_utf16)
        .sum::<usize>();
    let end = text
        .chars()
        .skip(char_index)
        .take(length.max(1))
        .map(char::len_utf16)
        .sum::<usize>()
        + start;
    json!({"range":{"start":{"line":line_index,"character":start},"end":{"line":line_index,"character":end.max(start+1)}},"severity":1,"source":"hryuk","message":message})
}

fn diagnostic_from_error(
    source: &str,
    line: usize,
    column: usize,
    length: usize,
    message: &str,
    path: Option<&std::path::Path>,
) -> Value {
    let mut item = diagnostic(source, line, column, length, message);
    if let Some(path) = path {
        item["x_hryuk_origin"] =
            json!({"path":path.to_string_lossy(),"line":line,"column":column,"length":length});
    }
    item
}

fn completions(source: &str) -> Value {
    let mut items = Vec::new();
    for keyword in crate::token::KEYWORD_NAMES {
        items.push(json!({"label":keyword,"kind":14,"detail":"Ключевое слово HRYUK"}));
    }
    for (name, signature) in crate::stdlib::BUILTIN_SIGNATURES {
        items.push(json!({"label":name,"kind":3,"detail":format!("Встроенная функция HRYUK: {signature}"),"insertText":format!("{name}($0)"),"insertTextFormat":2}));
    }
    if let Ok(tokens) = Lexer::tokenize(source) {
        for token in tokens {
            if let TokenKind::Identifier(name) = token.kind {
                items.push(json!({"label":name,"kind":6,"detail":"Идентификатор программы"}));
            }
        }
    }
    json!({"isIncomplete":false,"items":items})
}

fn hover(source: &str, params: &Value) -> Value {
    let Some(pos) = params.pointer("/position") else {
        return Value::Null;
    };
    let line = pos.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
    let character = pos.get("character").and_then(Value::as_u64).unwrap_or(0) as usize;
    let Some(text) = source.lines().nth(line) else {
        return Value::Null;
    };
    let mut utf16 = 0;
    let mut chars = Vec::new();
    for c in text.chars() {
        let width = c.len_utf16();
        if character >= utf16 && character < utf16 + width {
            chars.push(c);
        }
        utf16 += width;
    }
    let word: String = chars.into_iter().collect();
    if word.is_empty() {
        return Value::Null;
    }
    let signatures = crate::stdlib::BUILTIN_SIGNATURES
        .iter()
        .find(|(name, _)| *name == word);
    if let Some((name, signature)) = signatures {
        return json!({"contents":{"kind":"markdown","value":format!("**{name}**\n\nВстроенная функция HRYUK.\n\n`{signature}`")}});
    }
    if crate::token::KEYWORD_NAMES.contains(&word.as_str()) {
        return json!({"contents":{"kind":"markdown","value":format!("Ключевое слово языка HRYUK: `{word}`")}});
    }
    Value::Null
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_semantic_error_at_utf16_position() {
        let source = "КРИК \"😀\" + нетТакого";
        let result = diagnostics(source);
        assert_eq!(result.len(), 1);
        let prefix = &source[..source.find("нетТакого").unwrap()];
        let expected_utf16 = prefix.encode_utf16().count();
        assert_eq!(result[0]["range"]["start"]["line"], 0);
        assert_eq!(result[0]["range"]["start"]["character"], expected_utf16);
    }
    #[test]
    fn completion_comes_from_rust_keyword_and_builtin_catalogs() {
        let result = completions("");
        assert!(
            result["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["label"] == "КРИК")
        );
        assert!(
            result["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["label"] == "Подстрока")
        );
    }
}

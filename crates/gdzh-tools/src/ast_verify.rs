use oxc_allocator::Allocator;
use oxc_estree::CompactFixesSerializer;
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

const DISPLAY_PROPS: &[&str] = &[
    "label",
    "title",
    "placeholder",
    "aria-label",
    "ariaLabel",
    "subtitle",
    "description",
    "confirmationTitle",
    "dialogTitle",
    "tooltip",
    "header",
    "heading",
    "text",
    "message",
    "name",
    "children",
    "defaultMessage",
    "caption",
    "alt",
    "confirmButtonText",
    "cancelButtonText",
];
const DISPLAY_CALLS: &[&str] = &[
    "createElement",
    "renderMenuBackedAction",
    "renderFeatureModelPicker",
    "renderButtonGroupButton",
];
/// Stable, non-minified display callees safe to use when *generating* dictionaries
/// across multiple releases (minified identifiers such as `p_` change meaning per build).
pub(crate) const BUILDER_DISPLAY_CALLS: &[&str] = &[
    "createElement",
    "renderMenuBackedAction",
    "renderFeatureModelPicker",
    "renderButtonGroupButton",
];
const TRANSPARENT: &[&str] = &[
    "ConditionalExpression",
    "LogicalExpression",
    "SequenceExpression",
    "ArrayExpression",
    "TemplateLiteral",
];

pub struct VerifySummary {
    pub changed_literals: usize,
    pub changed_template_parts: usize,
}

pub(crate) fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        let cp = c as u32;
        (0x3400..=0x4DBF).contains(&cp)
            || (0x4E00..=0x9FFF).contains(&cp)
            || (0xF900..=0xFAFF).contains(&cp)
    })
}

pub(crate) fn punctuation_only(text: &str) -> bool {
    text.chars().all(|c| {
        c.is_whitespace() || c.is_ascii_punctuation() || {
            matches!(
                c,
                '，' | '。'
                    | '！'
                    | '？'
                    | '；'
                    | '：'
                    | '、'
                    | '（'
                    | '）'
                    | '【'
                    | '】'
                    | '《'
                    | '》'
                    | '“'
                    | '”'
                    | '‘'
                    | '’'
                    | '…'
                    | '—'
                    | '·'
            )
        }
    })
}
fn prop_name(node: &Value) -> Option<&str> {
    let key = node.get("key")?;
    match key.get("type").and_then(Value::as_str) {
        Some("Identifier") => key.get("name").and_then(Value::as_str),
        Some("Literal") => key.get("value").and_then(Value::as_str),
        _ => None,
    }
}

fn call_name(node: &Value) -> Option<&str> {
    let callee = node.get("callee")?;
    match callee.get("type").and_then(Value::as_str) {
        Some("Identifier") => callee.get("name").and_then(Value::as_str),
        Some("MemberExpression") => callee
            .get("property")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str),
        _ => None,
    }
}

#[derive(Clone)]
pub(crate) struct Ancestor<'a> {
    pub(crate) parent: &'a Value,
    pub(crate) field: &'a str,
    pub(crate) index: Option<usize>,
}

pub(crate) fn is_allowed_change(ancestors: &[Ancestor<'_>], callee_object_is_log: bool) -> bool {
    is_allowed_change_with(ancestors, callee_object_is_log, DISPLAY_CALLS)
}

pub(crate) fn is_allowed_change_with(
    ancestors: &[Ancestor<'_>],
    callee_object_is_log: bool,
    allowed_calls: &[&str],
) -> bool {
    if ancestors.is_empty() {
        return false;
    }
    let mut element_index: Option<usize> = None;
    for anc in ancestors.iter().rev() {
        if anc.parent.is_array() {
            element_index = anc.index;
            continue;
        }
        let ptype = anc.parent.get("type").and_then(Value::as_str).unwrap_or("");
        if ptype == "Property" && anc.field == "value" {
            if anc
                .parent
                .get("computed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return false;
            }
            return prop_name(anc.parent)
                .map(|name| DISPLAY_PROPS.contains(&name))
                .unwrap_or(false);
        }
        if (ptype == "CallExpression" || ptype == "NewExpression") && anc.field == "arguments" {
            let Some(name) = call_name(anc.parent) else {
                return false;
            };
            if name == "createElement" {
                return element_index.unwrap_or(0) >= 1;
            }
            if allowed_calls.contains(&name) {
                return true;
            }
            if callee_object_is_log && matches!(name, "error" | "warn" | "info") {
                return true;
            }
            return false;
        }
        if TRANSPARENT.contains(&ptype) {
            continue;
        }
        return false;
    }
    false
}

fn type_of(value: &Value) -> &str {
    value.get("type").and_then(Value::as_str).unwrap_or("")
}

fn compare_values<'a>(
    a: &'a Value,
    b: &Value,
    ancestors: &mut Vec<Ancestor<'a>>,
    errors: &mut Vec<String>,
    changed_literals: &mut usize,
    changed_template_parts: &mut usize,
    depth: usize,
) {
    if errors.len() >= 20 || depth > 512 {
        return;
    }
    match (a, b) {
        (Value::Object(am), Value::Object(bm)) => {
            let atype = type_of(a);
            // Literal: allow changing string `value` in a reviewed display context;
            // `raw` may change with escaping/quotes and is not structural.
            if atype == "Literal" || type_of(b) == "Literal" {
                if let (Some(av), Some(bv)) = (
                    a.get("value").and_then(Value::as_str),
                    b.get("value").and_then(Value::as_str),
                ) {
                    if av != bv {
                        if !is_allowed_change(ancestors, false) {
                            errors.push(format!(
                                "String literal changed outside reviewed display context: {av}"
                            ));
                        } else if !has_cjk(bv) {
                            errors.push(format!("Replacement is not Chinese text: {av}"));
                        } else {
                            *changed_literals += 1;
                        }
                    }
                } else if a.get("value") != b.get("value")
                    || a.get("regex") != b.get("regex")
                    || a.get("bigint") != b.get("bigint")
                {
                    errors.push("Non-text literal changed".to_string());
                }
            }
            if atype == "TemplateElement" && type_of(b) == "TemplateElement" {
                let av = a
                    .get("value")
                    .and_then(|v| v.get("cooked"))
                    .or_else(|| a.get("value").and_then(|v| v.get("raw")))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let bv = b
                    .get("value")
                    .and_then(|v| v.get("cooked"))
                    .or_else(|| b.get("value").and_then(|v| v.get("raw")))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if av != bv {
                    if !is_allowed_change(ancestors, false) {
                        errors.push(format!(
                            "Template text changed outside reviewed display context: {av}"
                        ));
                    } else if !(has_cjk(bv) || punctuation_only(bv)) {
                        errors.push(format!("Template replacement is not Chinese text: {av}"));
                    } else {
                        *changed_template_parts += 1;
                    }
                }
            }
            let ignored: HashSet<&str> = ["start", "end", "span", "range", "raw"]
                .into_iter()
                .collect();
            for key in am.keys() {
                if ignored.contains(key.as_str()) {
                    continue;
                }
                if (atype == "TemplateElement" || atype == "Literal") && key == "value" {
                    continue;
                }
                let Some(av) = am.get(key) else { continue };
                let Some(bv) = bm.get(key) else {
                    errors.push(format!("AST key missing after translation: {key}"));
                    continue;
                };
                ancestors.push(Ancestor {
                    parent: a,
                    field: key.as_str(),
                    index: None,
                });
                compare_values(
                    av,
                    bv,
                    ancestors,
                    errors,
                    changed_literals,
                    changed_template_parts,
                    depth + 1,
                );
                ancestors.pop();
            }
            for key in bm.keys() {
                if !am.contains_key(key) && !ignored.contains(key.as_str()) {
                    errors.push(format!("AST key added after translation: {key}"));
                }
            }
        }
        (Value::Array(aa), Value::Array(ba)) => {
            if aa.len() != ba.len() {
                errors.push("AST array length changed".to_string());
                return;
            }
            for (index, (av, bv)) in aa.iter().zip(ba.iter()).enumerate() {
                ancestors.push(Ancestor {
                    parent: a,
                    field: "",
                    index: Some(index),
                });
                compare_values(
                    av,
                    bv,
                    ancestors,
                    errors,
                    changed_literals,
                    changed_template_parts,
                    depth + 1,
                );
                ancestors.pop();
            }
        }
        (Value::String(as_), Value::String(bs)) => {
            if as_ != bs {
                errors.push(format!("Non-literal string value changed: {as_}"));
            }
        }
        (Value::Number(an), Value::Number(bn)) => {
            if an != bn {
                errors.push(format!("Number changed: {an} -> {bn}"));
            }
        }
        (Value::Bool(ab), Value::Bool(bb)) => {
            if ab != bb {
                errors.push(format!("Boolean changed: {ab} -> {bb}"));
            }
        }
        (Value::Null, Value::Null) => {}
        _ => {
            if a != b {
                errors.push("AST value changed".to_string());
            }
        }
    }
}

fn hex4(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 4 {
        return None;
    }
    let s = std::str::from_utf8(&bytes[..4]).ok()?;
    u32::from_str_radix(s, 16).ok()
}

/// Oxc's ESTree serializer can emit lone UTF-16 surrogate escapes, which are
/// valid JavaScript but rejected by strict JSON parsers. Normalize lone
/// surrogates to U+FFFD identically on both sides before comparison.
fn sanitize_lone_surrogates(json: &str) -> String {
    let bytes = json.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        if i + 1 >= bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        if bytes[i + 1] == b'\\' {
            out.push(bytes[i]);
            out.push(bytes[i + 1]);
            i += 2;
            continue;
        }
        if bytes[i + 1] == b'u' && i + 6 <= bytes.len() {
            if let Some(code) = hex4(&bytes[i + 2..i + 6]) {
                if (0xD800..=0xDBFF).contains(&code) {
                    if i + 12 <= bytes.len() && bytes[i + 6] == b'\\' && bytes[i + 7] == b'u' {
                        if let Some(low) = hex4(&bytes[i + 8..i + 12]) {
                            if (0xDC00..=0xDFFF).contains(&low) {
                                out.extend_from_slice(&bytes[i..i + 12]);
                                i += 12;
                                continue;
                            }
                        }
                    }
                    out.extend_from_slice(b"\\ufffd");
                    i += 6;
                    continue;
                }
                if (0xDC00..=0xDFFF).contains(&code) {
                    out.extend_from_slice(b"\\ufffd");
                    i += 6;
                    continue;
                }
                out.extend_from_slice(&bytes[i..i + 6]);
                i += 6;
                continue;
            }
        }
        out.push(bytes[i]);
        out.push(bytes[i + 1]);
        i += 2;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn parse_to_json_with_ranges(source: &str, path: &Path) -> Result<Value, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::cjs()).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "{} 解析失败：{:?}",
            path.display(),
            parsed.diagnostics.iter().take(3).collect::<Vec<_>>()
        ));
    }
    let json = CompactFixesSerializer::new(false, true).serialize_with_fixes(&parsed.program);
    let sanitized = sanitize_lone_surrogates(&json);
    serde_json::from_str(&sanitized).map_err(|e| format!("ESTree JSON 解析失败：{e}"))
}

fn parse_to_json(source: &str, path: &Path) -> Result<Value, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::cjs()).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "{} 解析失败：{:?}",
            path.display(),
            parsed.diagnostics.iter().take(3).collect::<Vec<_>>()
        ));
    }
    let json = CompactFixesSerializer::new(false, false).serialize_with_fixes(&parsed.program);
    let sanitized = sanitize_lone_surrogates(&json);
    serde_json::from_str(&sanitized).map_err(|e| format!("ESTree JSON 解析失败：{e}"))
}

pub fn verify_files(original: &Path, translated: &Path) -> Result<VerifySummary, String> {
    let original_src =
        fs::read_to_string(original).map_err(|e| format!("{}: {e}", original.display()))?;
    let translated_src =
        fs::read_to_string(translated).map_err(|e| format!("{}: {e}", translated.display()))?;
    verify_sources(
        &original_src,
        &translated_src,
        &original.display().to_string(),
    )
}

pub(crate) fn verify_sources(
    original_src: &str,
    translated_src: &str,
    label: &str,
) -> Result<VerifySummary, String> {
    let label_path = Path::new(label);
    let a = parse_to_json(original_src, label_path)?;
    let b = parse_to_json(translated_src, label_path)?;
    // Critical runtime markers must not be altered anywhere.
    for marker in [
        "ucrt64",
        "credential-desktop",
        "startBackgroundFetching",
        "stopBackgroundFetching",
    ] {
        if original_src.matches(marker).count() != translated_src.matches(marker).count() {
            return Err(format!("Critical marker changed: {marker}"));
        }
    }
    // 版本号字面量（如 4.0.1 / 3.7.2）：原文出现的每个语义化版本 token 计数必须不变，
    // 不再只硬编码 4.0.1 与 3.6.10。单次扫描统计，避免多 token 反复扫描大文件。
    let version_re = Regex::new(r"\d+\.\d+\.\d+").expect("valid version regex");
    let mut original_counts: HashMap<&str, usize> = HashMap::new();
    for found in version_re.find_iter(original_src) {
        *original_counts.entry(found.as_str()).or_insert(0) += 1;
    }
    let mut translated_counts: HashMap<&str, usize> = HashMap::new();
    for found in version_re.find_iter(translated_src) {
        *translated_counts.entry(found.as_str()).or_insert(0) += 1;
    }
    for (token, original_count) in &original_counts {
        let translated_count = translated_counts.get(token).copied().unwrap_or(0);
        if translated_count != *original_count {
            return Err(format!("Critical marker changed: {token}"));
        }
    }
    let mut errors = Vec::new();
    let mut changed_literals = 0;
    let mut changed_template_parts = 0;
    let mut ancestors = Vec::new();
    // The serializer wraps Program in { node, fixes }; compare the node payload.
    let a_node = a.get("node").cloned().unwrap_or(a);
    let b_node = b.get("node").cloned().unwrap_or(b);
    compare_values(
        &a_node,
        &b_node,
        &mut ancestors,
        &mut errors,
        &mut changed_literals,
        &mut changed_template_parts,
        0,
    );
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    if changed_literals + changed_template_parts == 0 {
        return Err("No translations applied".to_string());
    }
    Ok(VerifySummary {
        changed_literals,
        changed_template_parts,
    })
}

//! 由官方原版脚本 + `.zh` 译文规则构建字典（纯 Rust、AST 驱动）。
//!
//! 只汲取规则里的中文译文与 `&` 助记符约定，**不做全局子串替换**：
//! - 仅替换 AST 上通过严格显示上下文判定的完整 `Literal` 或完整 `TemplateLiteral`；
//! - 模板规则要求 `${...}` 插值表达式逐字节一致，绝不修改插值内部逻辑；
//! - 助记符约束：`&X`（忽略 `&&` 转义）集合在原文与译文中必须完全一致；
//! - 跨节点片段规则、非显示上下文规则、会丢失助记符的回退译文一律跳过；
//! - 落盘前必须通过 `ast_verify::verify_sources` 全量结构与显示上下文校验。

use crate::ast_verify::{
    has_cjk, is_allowed_change_with, parse_to_json_with_ranges, punctuation_only, verify_sources,
    Ancestor, BUILDER_DISPLAY_CALLS,
};
use crate::sha256_file;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

const DELIM: &str = ">*.*<";
const TARGETS: [&str; 2] = ["main.js", "renderer.js"];

pub struct BuildOptions {
    pub version: String,
    pub original_dir: PathBuf,
    pub rules_path: PathBuf,
    pub output_dir: PathBuf,
    pub fallback_from: Option<PathBuf>,
    pub fallback_original_dir: Option<PathBuf>,
    pub package_url: String,
    pub checksums_url: String,
    pub package_sha256: String,
    pub rules_repo_path: String,
    pub rules_source_note: String,
    pub license_translations_src: PathBuf,
    pub license_github_desktop_src: PathBuf,
}

#[derive(Debug, Clone)]
struct LiteralRule {
    zh_value: String,
    quote: char,
    index: usize,
}

struct RuleBook {
    literal_by_en: HashMap<String, LiteralRule>,
    template_by_raw: HashMap<String, (String, usize)>,
    quasi_by_raw: HashMap<String, (String, usize)>,
    rule_count: usize,
    skipped_rules: usize,
}

/// Escape cooked text for insertion as raw template quasi content (never introduces `${` or `` ` ``).
fn encode_template_raw(cooked: &str) -> String {
    let mut out = String::with_capacity(cooked.len());
    let mut chars = cooked.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            '`' => out.push_str("\\`"),
            '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
            c => out.push(c),
        }
    }
    out
}

fn extract_quasi_pairs(
    en_tpl: &str,
    zh_tpl: &str,
    rule_idx: usize,
    out: &mut HashMap<String, (String, usize)>,
) {
    let parse_quasis = |tpl: &str| -> Option<Vec<(String, String)>> {
        let parsed = parse_to_json_with_ranges(
            &format!("const __gdzh_q = {tpl};"),
            Path::new("inline-quasi.js"),
        )
        .ok()?;
        let root = parsed.get("node").unwrap_or(&parsed);
        let node = find_single_template(root)?;
        let arr = node.get("quasis")?.as_array()?;
        let mut v = Vec::new();
        for q in arr {
            let val = q.get("value")?;
            let raw = val.get("raw")?.as_str()?.to_string();
            let cooked = val
                .get("cooked")
                .and_then(Value::as_str)
                .unwrap_or(&raw)
                .to_string();
            v.push((raw, cooked));
        }
        Some(v)
    };
    let (Some(eq), Some(zq)) = (parse_quasis(en_tpl), parse_quasis(zh_tpl)) else {
        return;
    };
    if eq.len() != zq.len() {
        return;
    }
    for ((eraw, ecook), (zraw, zcook)) in eq.iter().zip(zq.iter()) {
        if eraw.is_empty() || zraw.is_empty() || ecook.is_empty() || zcook.is_empty() {
            continue;
        }
        if !mnemonic_ok(ecook, zcook) {
            continue;
        }
        if !(has_cjk(zcook) || punctuation_only(zcook)) {
            continue;
        }
        out.entry(eraw.clone())
            .or_insert((encode_template_raw(zcook), rule_idx));
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_val(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

/// Decode a single-line JS `'...'` or `"..."` literal (including its quotes).
/// Returns `None` for malformed escapes or lone UTF-16 surrogate escapes.
pub(crate) fn decode_js_quoted(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if (quote != b'"' && quote != b'\'') || bytes[bytes.len() - 1] != quote {
        return None;
    }
    let mut out = String::new();
    let mut i = 1usize;
    while i < bytes.len() - 1 {
        let b = bytes[i];
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() - 1 {
                return None;
            }
            let esc = bytes[i];
            match esc {
                b'n' => {
                    out.push('\n');
                    i += 1;
                }
                b'r' => {
                    out.push('\r');
                    i += 1;
                }
                b't' => {
                    out.push('\t');
                    i += 1;
                }
                b'b' => {
                    out.push('\u{8}');
                    i += 1;
                }
                b'f' => {
                    out.push('\u{c}');
                    i += 1;
                }
                b'v' => {
                    out.push('\u{b}');
                    i += 1;
                }
                b'0' => {
                    // Octal escapes like \01 are disallowed in strict mode; skip \0 only.
                    if i + 1 < bytes.len() - 1 && bytes[i + 1].is_ascii_digit() {
                        return None;
                    }
                    out.push('\0');
                    i += 1;
                }
                b'\n' => {
                    i += 1;
                }
                b'\r' => {
                    i += 1;
                    if i < bytes.len() - 1 && bytes[i] == b'\n' {
                        i += 1;
                    }
                }
                b'x' => {
                    if i + 2 >= bytes.len() - 1 {
                        return None;
                    }
                    let hi = hex_val(bytes[i + 1])?;
                    let lo = hex_val(bytes[i + 2])?;
                    out.push(char::from_u32(hi * 16 + lo)?);
                    i += 3;
                }
                b'u' => {
                    if i + 1 < bytes.len() - 1 && bytes[i + 1] == b'{' {
                        let mut j = i + 2;
                        let mut code: u32 = 0;
                        let mut digits = 0;
                        while j < bytes.len() - 1 && bytes[j] != b'}' {
                            code = code.checked_mul(16)?.checked_add(hex_val(bytes[j])?)?;
                            digits += 1;
                            j += 1;
                        }
                        if digits == 0 || j >= bytes.len() - 1 || code > 0x10FFFF {
                            return None;
                        }
                        let ch = char::from_u32(code)?;
                        // Disallow lone surrogates encoded via \u{...} (D800..DFFF).
                        if (0xD800..=0xDFFF).contains(&code) {
                            return None;
                        }
                        out.push(ch);
                        i = j + 1;
                    } else {
                        if i + 4 >= bytes.len() - 1 {
                            return None;
                        }
                        let mut code: u32 = 0;
                        for k in 1..=4 {
                            code = code * 16 + hex_val(bytes[i + k])?;
                        }
                        if (0xD800..=0xDBFF).contains(&code) {
                            // Expect a following \uDC00..\uDFFF pair.
                            if i + 10 >= bytes.len() - 1
                                || bytes[i + 5] != b'\\'
                                || bytes[i + 6] != b'u'
                            {
                                return None;
                            }
                            let mut low: u32 = 0;
                            for k in 7..=10 {
                                low = low * 16 + hex_val(bytes[i + k])?;
                            }
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return None;
                            }
                            let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            out.push(char::from_u32(combined)?);
                            i += 11;
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return None;
                        } else {
                            out.push(char::from_u32(code)?);
                            i += 5;
                        }
                    }
                }
                _ => {
                    if esc.is_ascii() {
                        out.push(esc as char);
                        i += 1;
                    } else {
                        let s = std::str::from_utf8(&bytes[i..bytes.len() - 1]).ok()?;
                        let ch = s.chars().next()?;
                        out.push(ch);
                        i += ch.len_utf8();
                    }
                }
            }
        } else {
            if b == b'\n' || b == b'\r' {
                return None;
            }
            let s = std::str::from_utf8(&bytes[i..bytes.len() - 1]).ok()?;
            let ch = s.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Some(out)
}

pub(crate) fn encode_js_string(value: &str, quote: char) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push(quote);
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Extract `&X` mnemonic letters (ignoring `&&` literal ampersands).
pub(crate) fn mnemonic_letters(text: &str) -> BTreeSet<char> {
    let mut set = BTreeSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' {
            if i + 1 < chars.len() && chars[i + 1] == '&' {
                i += 2;
                continue;
            }
            if i + 1 < chars.len() {
                let next = chars[i + 1];
                if next.is_ascii_alphanumeric() {
                    set.insert(next.to_ascii_lowercase());
                }
            }
        }
        i += 1;
    }
    set
}

pub(crate) fn mnemonic_ok(original: &str, replacement: &str) -> bool {
    mnemonic_letters(original) == mnemonic_letters(replacement)
}

/// Parse the `${...}` expression list from a whole template literal source.
/// Returns `None` if backticks are unbalanced or expressions are malformed.
pub(crate) fn template_expressions(raw_template: &str) -> Option<Vec<String>> {
    let s = raw_template;
    if s.len() < 2 || !s.starts_with('`') || !s.ends_with('`') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut exprs = Vec::new();
    let mut i = 1usize;
    let end_limit = bytes.len() - 1;
    while i < end_limit {
        match bytes[i] {
            b'\\' => {
                i += 2;
            }
            b'`' => return None,
            b'$' if i + 1 < end_limit && bytes[i + 1] == b'{' => {
                let expr_start = i + 2;
                let mut j = expr_start;
                let mut depth = 1usize;
                while j < end_limit && depth > 0 {
                    match bytes[j] {
                        b'\\' => j += 2,
                        b'\'' | b'"' => {
                            let q = bytes[j];
                            j += 1;
                            while j < end_limit && bytes[j] != q {
                                if bytes[j] == b'\\' {
                                    j += 1;
                                }
                                j += 1;
                            }
                            if j >= end_limit {
                                return None;
                            }
                            j += 1;
                        }
                        b'`' => {
                            // Skip nested template literal (without nested ${} depth tracking beyond braces).
                            j += 1;
                            while j < end_limit && bytes[j] != b'`' {
                                if bytes[j] == b'\\' {
                                    j += 1;
                                }
                                j += 1;
                            }
                            if j >= end_limit {
                                return None;
                            }
                            j += 1;
                        }
                        b'{' => {
                            depth += 1;
                            j += 1;
                        }
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            j += 1;
                        }
                        _ => j += 1,
                    }
                }
                if depth != 0 || j >= end_limit {
                    return None;
                }
                exprs.push(s[expr_start..j].trim().to_string());
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    Some(exprs)
}

fn load_rulebook(zh_text: &str, target: &str) -> RuleBook {
    let mut literal_by_en: HashMap<String, LiteralRule> = HashMap::new();
    let mut template_by_raw: HashMap<String, (String, usize)> = HashMap::new();
    let mut quasi_by_raw: HashMap<String, (String, usize)> = HashMap::new();
    let mut rule_count = 0usize;
    let mut skipped_rules = 0usize;
    for line in zh_text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(DELIM).collect();
        if parts.len() != 4 || parts[3].trim() != target {
            continue;
        }
        rule_count += 1;
        let en = parts[0];
        let zh = parts[1];
        if en.starts_with('`') && en.ends_with('`') && zh.starts_with('`') && zh.ends_with('`') {
            let ok = match (template_expressions(en), template_expressions(zh)) {
                (Some(a), Some(b)) => !a.is_empty() && a == b && mnemonic_ok(en, zh),
                _ => false,
            };
            if ok {
                let idx = rule_count - 1;
                template_by_raw
                    .entry(en.to_string())
                    .or_insert((zh.to_string(), idx));
                extract_quasi_pairs(en, zh, idx, &mut quasi_by_raw);
            } else {
                skipped_rules += 1;
            }
            continue;
        }
        if let (Some(en_val), Some(zh_val)) = (decode_js_quoted(en), decode_js_quoted(zh)) {
            if !en_val.is_empty() && has_cjk(&zh_val) && mnemonic_ok(&en_val, &zh_val) {
                let quote = if zh.starts_with('\'') { '\'' } else { '"' };
                let idx = rule_count - 1;
                literal_by_en.entry(en_val).or_insert(LiteralRule {
                    zh_value: zh_val,
                    quote,
                    index: idx,
                });
                continue;
            }
        }
        skipped_rules += 1;
    }
    RuleBook {
        literal_by_en,
        template_by_raw,
        quasi_by_raw,
        rule_count,
        skipped_rules,
    }
}

fn node_range(node: &Value) -> Option<(usize, usize)> {
    let s = node.get("start")?.as_u64()? as usize;
    let e = node.get("end")?.as_u64()? as usize;
    if s <= e {
        Some((s, e))
    } else {
        None
    }
}

/// True when the candidate node sits inside `${...}` of a template literal,
/// where strings may be expressions/logic rather than pure display text.
fn inside_template_expressions(ancestors: &[Ancestor<'_>]) -> bool {
    for anc in ancestors.iter().rev() {
        let ptype = anc.parent.get("type").and_then(Value::as_str).unwrap_or("");
        if ptype == "TemplateLiteral" && anc.field == "expressions" {
            return true;
        }
    }
    false
}

fn builder_allowed(ancestors: &[Ancestor<'_>]) -> bool {
    !inside_template_expressions(ancestors)
        && is_allowed_change_with(ancestors, false, BUILDER_DISPLAY_CALLS)
}

fn template_quasis_cooked(node: &Value) -> Option<Vec<String>> {
    let arr = node.get("quasis")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for q in arr {
        let v = q.get("value")?;
        let text = v
            .get("cooked")
            .and_then(Value::as_str)
            .or_else(|| v.get("raw").and_then(Value::as_str))?;
        out.push(text.to_string());
    }
    Some(out)
}

fn find_single_template(node: &Value) -> Option<&Value> {
    let body = node.get("body")?.as_array()?;
    let decl = body.first()?;
    let declarator = decl.get("declarations")?.as_array()?.first()?;
    let init = declarator.get("init")?;
    if init.get("type").and_then(Value::as_str) == Some("TemplateLiteral") {
        Some(init)
    } else {
        None
    }
}

fn template_replacement_valid(orig_node: &Value, zh_tpl: &str) -> bool {
    let Ok(parsed) = parse_to_json_with_ranges(
        &format!("const __gdzh_tpl = {zh_tpl};"),
        Path::new("inline-template.js"),
    ) else {
        return false;
    };
    let root = parsed.get("node").unwrap_or(&parsed);
    let Some(new_tpl) = find_single_template(root) else {
        return false;
    };
    let (Some(old_q), Some(new_q)) = (
        template_quasis_cooked(orig_node),
        template_quasis_cooked(new_tpl),
    ) else {
        return false;
    };
    if old_q.len() != new_q.len() || old_q.is_empty() {
        return false;
    }
    old_q.iter().zip(new_q.iter()).all(|(a, b)| {
        if a == b {
            true
        } else {
            has_cjk(b) || punctuation_only(b)
        }
    })
}

/// Re-attach missing `(&X)` mnemonics from the English source to a Chinese fallback
/// translation that dropped them (Chinese Windows convention: before trailing `…`/`:`).
fn restore_mnemonics(orig: &str, zh: &str) -> Option<String> {
    if mnemonic_ok(orig, zh) {
        return Some(zh.to_string());
    }
    let need = mnemonic_letters(orig);
    let have = mnemonic_letters(zh);
    if need.is_empty() || !have.is_subset(&need) {
        return None;
    }
    // Collect original-case letters after single `&` in source order.
    let mut letters: Vec<char> = Vec::new();
    let chars: Vec<char> = orig.chars().collect();
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '&' {
            if chars[i + 1] == '&' {
                i += 2;
                continue;
            }
            if chars[i + 1].is_ascii_alphanumeric()
                && need.contains(&chars[i + 1].to_ascii_lowercase())
            {
                let c = chars[i + 1];
                if !letters.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
                    letters.push(c);
                }
            }
        }
        i += 1;
    }
    if letters.len() != 1 {
        return None;
    }
    let tag = format!("(&{})", letters[0].to_ascii_uppercase());
    // Only append the missing letters; simplest correct tag uses all source mnemonic letters
    // only when `zh` had none, otherwise skip.
    if !have.is_empty() {
        return None;
    }
    let suffix_punct = ["…", "...", "：", ":", "。", "？"];
    let mut base = zh.to_string();
    let mut trailing = String::new();
    for p in suffix_punct {
        if let Some(stripped) = base.strip_suffix(p) {
            base = stripped.to_string();
            trailing = p.to_string();
            break;
        }
    }
    let candidate = format!("{base}{tag}{trailing}");
    if mnemonic_ok(orig, &candidate) {
        Some(candidate)
    } else {
        None
    }
}

/// Collect literal translation pairs from an already verified dictionary to use
/// as lower-priority fallback (mnemonics restored or verified before use).
fn collect_fallback_pairs(
    orig_node: &Value,
    trans_node: &Value,
    out: &mut HashMap<String, String>,
    quasi_out: &mut HashMap<String, String>,
) {
    match (orig_node, trans_node) {
        (Value::Object(om), Value::Object(tm)) => {
            let atype = om.get("type").and_then(Value::as_str).unwrap_or("");
            if atype == "Literal" {
                if let (Some(av), Some(bv)) = (
                    om.get("value").and_then(Value::as_str),
                    tm.get("value").and_then(Value::as_str),
                ) {
                    if av != bv && has_cjk(bv) {
                        if let Some(fixed) = restore_mnemonics(av, bv) {
                            out.entry(av.to_string()).or_insert(fixed);
                        }
                    }
                }
            }
            if atype == "TemplateElement" {
                let ar = om
                    .get("value")
                    .and_then(|v| v.get("raw"))
                    .and_then(Value::as_str);
                let br = tm
                    .get("value")
                    .and_then(|v| v.get("raw"))
                    .and_then(Value::as_str);
                if let (Some(ar), Some(br)) = (ar, br) {
                    if ar != br && !ar.is_empty() && has_cjk(br) && mnemonic_ok(ar, br) {
                        quasi_out
                            .entry(ar.to_string())
                            .or_insert_with(|| encode_template_raw(br));
                    }
                }
            }
            for (k, av) in om {
                if matches!(k.as_str(), "start" | "end" | "span" | "range" | "raw") {
                    continue;
                }
                if (atype == "Literal" || atype == "TemplateElement") && k == "value" {
                    continue;
                }
                if let Some(bv) = tm.get(k) {
                    collect_fallback_pairs(av, bv, out, quasi_out);
                }
            }
        }
        (Value::Array(oa), Value::Array(ta)) if oa.len() == ta.len() => {
            for (a, b) in oa.iter().zip(ta.iter()) {
                collect_fallback_pairs(a, b, out, quasi_out);
            }
        }
        _ => {}
    }
}

struct ApplyState {
    replacements: Vec<(usize, usize, String)>,
    rule_hits: Vec<usize>,
    literal_fallback_hits: usize,
}

fn walk_apply<'a>(
    node: &'a Value,
    ancestors: &mut Vec<Ancestor<'a>>,
    src: &str,
    rules: &mut RuleBook,
    fallback: &HashMap<String, String>,
    quasi_fallback: &HashMap<String, String>,
    state: &mut ApplyState,
) {
    let Some(map) = node.as_object() else {
        return;
    };
    let ntype = map.get("type").and_then(Value::as_str).unwrap_or("");
    if ntype == "Literal" {
        if let Some(val) = map.get("value").and_then(Value::as_str) {
            if builder_allowed(ancestors) {
                if let Some(rule) = rules.literal_by_en.get(val) {
                    if mnemonic_ok(val, &rule.zh_value) && has_cjk(&rule.zh_value) {
                        if let Some((s, e)) = node_range(node) {
                            let quote = rule.quote;
                            let zh = rule.zh_value.clone();
                            let idx = rule.index;
                            state
                                .replacements
                                .push((s, e, encode_js_string(&zh, quote)));
                            if idx < state.rule_hits.len() {
                                state.rule_hits[idx] += 1;
                            }
                            return;
                        }
                    }
                } else if let Some(fb) = fallback.get(val) {
                    if mnemonic_ok(val, fb) && has_cjk(fb) {
                        if let Some((s, e)) = node_range(node) {
                            state.replacements.push((s, e, encode_js_string(fb, '"')));
                            state.literal_fallback_hits += 1;
                            return;
                        }
                    }
                }
            }
            return;
        }
    }
    if ntype == "TemplateLiteral" && builder_allowed(ancestors) {
        if let Some((s, e)) = node_range(node) {
            if let Some(raw_slice) = src.get(s..e) {
                if let Some((zh_tpl, idx)) = rules.template_by_raw.get(raw_slice).cloned() {
                    if mnemonic_ok(raw_slice, &zh_tpl) && template_replacement_valid(node, &zh_tpl)
                    {
                        state.replacements.push((s, e, zh_tpl));
                        if idx < state.rule_hits.len() {
                            state.rule_hits[idx] += 1;
                        }
                        return;
                    }
                }
            }
        }
    }
    if ntype == "TemplateElement" && builder_allowed(ancestors) {
        if let Some((s, e)) = node_range(node) {
            if let Some(raw_slice) = src.get(s..e) {
                if let Some((zh_raw, idx)) = rules.quasi_by_raw.get(raw_slice) {
                    let zh_raw = zh_raw.clone();
                    let idx = *idx;
                    state.replacements.push((s, e, zh_raw));
                    if idx < state.rule_hits.len() {
                        state.rule_hits[idx] += 1;
                    }
                    return;
                } else if let Some(qfb) = quasi_fallback.get(raw_slice) {
                    state.replacements.push((s, e, qfb.clone()));
                    return;
                }
            }
        }
    }

    let ignored = ["start", "end", "span", "range", "raw", "fixes"];
    for (key, value) in map {
        if ignored.contains(&key.as_str()) {
            continue;
        }
        if ntype == "Literal" && key == "value" {
            continue;
        }
        if let Some(arr) = value.as_array() {
            ancestors.push(Ancestor {
                parent: node,
                field: key.as_str(),
                index: None,
            });
            for (idx, item) in arr.iter().enumerate() {
                ancestors.push(Ancestor {
                    parent: value,
                    field: "",
                    index: Some(idx),
                });
                walk_apply(item, ancestors, src, rules, fallback, quasi_fallback, state);
                ancestors.pop();
            }
            ancestors.pop();
        } else if value.is_object() {
            ancestors.push(Ancestor {
                parent: node,
                field: key.as_str(),
                index: None,
            });
            walk_apply(
                value,
                ancestors,
                src,
                rules,
                fallback,
                quasi_fallback,
                state,
            );
            ancestors.pop();
        }
    }
}

fn apply_rules_to_source(
    original_src: &str,
    rules_zh: &str,
    target: &str,
    fallback: &HashMap<String, String>,
    quasi_fallback: &HashMap<String, String>,
) -> Result<(String, Value, usize), String> {
    let parsed = parse_to_json_with_ranges(original_src, Path::new(target))?;
    let root = parsed.get("node").unwrap_or(&parsed);
    let mut rules = load_rulebook(rules_zh, target);
    let mut state = ApplyState {
        replacements: Vec::new(),
        rule_hits: vec![0usize; rules.rule_count],
        literal_fallback_hits: 0,
    };
    let mut ancestors = Vec::new();
    walk_apply(
        root,
        &mut ancestors,
        original_src,
        &mut rules,
        fallback,
        quasi_fallback,
        &mut state,
    );

    state.replacements.sort_by_key(|(s, e, _)| (*s, *e));
    let mut prev_end = 0usize;
    for (s, e, _) in &state.replacements {
        if *s < prev_end {
            return Err(format!("内部错误：替换区间重叠 {s}..{e}"));
        }
        prev_end = *e;
    }
    let mut out = original_src.to_string();
    for (s, e, repl) in state.replacements.iter().rev() {
        out.replace_range(s..e, repl);
    }

    let summary = verify_sources(original_src, &out, target)?;
    let matched_rules = state.rule_hits.iter().filter(|c| **c > 0).count();
    let unmatched_rules = rules.rule_count.saturating_sub(matched_rules);
    let validation = json!({
        "file": target,
        "changedLiterals": summary.changed_literals,
        "changedTemplateParts": summary.changed_template_parts,
        "structureUnchanged": true,
        "protectedConstantsUnchanged": true,
        "displayContextEnforced": true,
    });
    let stats = json!({
        "ruleLines": rules.rule_count,
        "skippedRules": rules.skipped_rules,
        "matchedRules": matched_rules,
        "unmatchedRules": unmatched_rules,
        "fallbackLiteralNodes": state.literal_fallback_hits,
        "appliedNodes": state.rule_hits.iter().sum::<usize>(),
    });
    Ok((
        out,
        json!({"validation": validation, "stats": stats, "unmatched": unmatched_rules}),
        unmatched_rules,
    ))
}

pub fn build_dictionary(opts: &BuildOptions) -> Result<(), String> {
    fs::create_dir_all(&opts.output_dir)
        .map_err(|e| format!("无法创建输出目录 {}: {e}", opts.output_dir.display()))?;
    let rules_bytes = fs::read(&opts.rules_path)
        .map_err(|e| format!("无法读取规则文件 {}: {e}", opts.rules_path.display()))?;
    let rules_zh = std::str::from_utf8(&rules_bytes)
        .map_err(|e| format!("规则文件非 UTF-8：{e}"))?
        .to_string();
    let rules_sha = sha256_hex(&rules_bytes);

    // Verify and build every target in memory before touching any destination file.
    let mut staged: Vec<(String, Vec<u8>, Value)> = Vec::new();
    for target in TARGETS {
        let orig_path = opts.original_dir.join(target);
        let orig_bytes =
            fs::read(&orig_path).map_err(|e| format!("{}: {e}", orig_path.display()))?;
        let orig_sha = sha256_hex(&orig_bytes);
        let orig_src =
            std::str::from_utf8(&orig_bytes).map_err(|e| format!("{target} 非 UTF-8：{e}"))?;

        let mut fallback = HashMap::new();
        let mut quasi_fallback = HashMap::new();
        if let Some(fb_dir) = &opts.fallback_from {
            let fb_path = fb_dir.join(target);
            if fb_path.is_file() {
                let fb_bytes =
                    fs::read(&fb_path).map_err(|e| format!("{}: {e}", fb_path.display()))?;
                // Integrity check against fallback dictionary provenance when present.
                let prov_path = fb_dir.join("provenance.json");
                if prov_path.is_file() {
                    let prov_text = fs::read_to_string(&prov_path)
                        .map_err(|e| format!("{}: {e}", prov_path.display()))?;
                    let prov: Value = serde_json::from_str(&prov_text)
                        .map_err(|e| format!("{} 无法解析：{e}", prov_path.display()))?;
                    if let Some(expected) = prov
                        .get("files")
                        .and_then(|f| f.get(target))
                        .and_then(|f| f.get("translated_sha256"))
                        .and_then(Value::as_str)
                    {
                        if sha256_hex(&fb_bytes) != expected {
                            return Err(format!("回退字典 {target} 散列与其 provenance 不一致"));
                        }
                    }
                }
                let fb_orig_dir = opts
                    .fallback_original_dir
                    .as_ref()
                    .unwrap_or(&opts.original_dir);
                let fb_orig_path = fb_orig_dir.join(target);
                let fb_orig_src = fs::read_to_string(&fb_orig_path)
                    .map_err(|e| format!("{}: {e}", fb_orig_path.display()))?;
                let fb_src = std::str::from_utf8(&fb_bytes)
                    .map_err(|e| format!("{} 非 UTF-8：{e}", fb_path.display()))?;
                let a = parse_to_json_with_ranges(&fb_orig_src, &fb_orig_path)?;
                let b = parse_to_json_with_ranges(fb_src, &fb_path)?;
                let a_node = a.get("node").cloned().unwrap_or(a);
                let b_node = b.get("node").cloned().unwrap_or(b);
                collect_fallback_pairs(&a_node, &b_node, &mut fallback, &mut quasi_fallback);
            }
        }

        let (out_src, meta, _unmatched) =
            apply_rules_to_source(orig_src, &rules_zh, target, &fallback, &quasi_fallback)?;
        let out_bytes = out_src.into_bytes();
        let entry = json!({
            "original_sha256": orig_sha,
            "translated_sha256": sha256_hex(&out_bytes),
            "original_size": orig_bytes.len(),
            "translated_size": out_bytes.len(),
            "matched_rules": meta["stats"]["matchedRules"],
            "unmatched_rules": meta["stats"]["unmatchedRules"],
            "validation": meta["validation"],
            "build_stats": meta["stats"],
        });
        staged.push((target.to_string(), out_bytes, entry));
    }

    // All AST checks passed: write dictionary files, licenses and deterministic provenance.
    let mut files_map = serde_json::Map::new();
    for (target, bytes, entry) in &staged {
        fs::write(opts.output_dir.join(target), bytes)
            .map_err(|e| format!("写入 {target} 失败：{e}"))?;
        files_map.insert(target.clone(), entry.clone());
    }

    for lic_name in ["main.js.LICENSE.txt", "renderer.js.LICENSE.txt"] {
        let src = opts.original_dir.join(lic_name);
        if src.is_file() {
            fs::copy(&src, opts.output_dir.join(lic_name))
                .map_err(|e| format!("复制许可证 {lic_name} 失败：{e}"))?;
        }
    }
    fs::copy(
        &opts.license_translations_src,
        opts.output_dir.join("LICENSE.translations"),
    )
    .map_err(|e| format!("复制 LICENSE.translations 失败：{e}"))?;
    fs::copy(
        &opts.license_github_desktop_src,
        opts.output_dir.join("LICENSE.github-desktop"),
    )
    .map_err(|e| format!("复制 LICENSE.github-desktop 失败：{e}"))?;

    let provenance = json!({
        "version": opts.version,
        "platform": "win32-x64",
        "targets": TARGETS,
        "package_url": opts.package_url,
        "checksums_url": opts.checksums_url,
        "package_sha256": opts.package_sha256,
        "translation_rules": opts.rules_repo_path,
        "translation_rules_sha256": rules_sha,
        "translation_source": opts.rules_source_note,
        "generator": "gdzh-tools build-dictionary (Rust/oxc AST display-context application)",
        "policy": {
            "displayContextEnforced": true,
            "mnemonicsPreserved": true,
            "templateExpressionsUnchanged": true,
            "wholeAstNodesOnly": true,
            "targets": TARGETS,
        },
        "files": files_map,
    });
    let prov_text = format!(
        "{}\n",
        serde_json::to_string_pretty(&provenance).map_err(|e| e.to_string())?
    );
    fs::write(opts.output_dir.join("provenance.json"), prov_text)
        .map_err(|e| format!("写入 provenance.json 失败：{e}"))?;

    println!(
        "✓ {} 字典已构建并通过 AST 校验：{}",
        opts.version,
        opts.output_dir.display()
    );
    for (target, _, entry) in &staged {
        println!(
            "  {target}: 字面量改动 {}，模板片段改动 {}，命中规则 {}/{}",
            entry["validation"]["changedLiterals"],
            entry["validation"]["changedTemplateParts"],
            entry["matched_rules"],
            entry["build_stats"]["ruleLines"]
        );
    }
    Ok(())
}

fn curl_program() -> PathBuf {
    if cfg!(windows) {
        let sys = PathBuf::from(r"C:\Windows\System32\curl.exe");
        if sys.is_file() {
            return sys;
        }
    }
    PathBuf::from("curl")
}

fn tar_program() -> PathBuf {
    if cfg!(windows) {
        // Prefer Windows bsdtar over Git's GNU tar (GNU tar cannot read zip/nupkg).
        let sys = PathBuf::from(r"C:\Windows\System32\tar.exe");
        if sys.is_file() {
            return sys;
        }
    }
    PathBuf::from("tar")
}

fn run_checked(cmd: &mut std::process::Command, label: &str) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("{label} 启动失败：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{label} 失败（{}）：{}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn official_nupkg_name(version: &str) -> String {
    format!("GitHubDesktop-{version}-x64-full.nupkg")
}

fn checksum_entry_for(checksums_text: &str, file_name: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hex), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        if name.trim_start_matches('*') == file_name && hex.len() == 64 {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

/// Verify rule-built dictionaries against live GitHub Desktop official checksums,
/// downloaded official nupkg archives and the Rust AST verifier.
pub fn verify_official_packages(
    root: &Path,
    versions: &[String],
    packages_dir: &Path,
) -> Result<(), String> {
    let dictionaries = root.join("dictionaries");
    let mut selected: Vec<String> = Vec::new();
    if versions.is_empty() {
        let entries = fs::read_dir(&dictionaries)
            .map_err(|e| format!("无法读取 {}: {e}", dictionaries.display()))?;
        for entry in entries.flatten() {
            let prov_path = entry.path().join("provenance.json");
            if !prov_path.is_file() {
                continue;
            }
            let Ok(text) = fs::read_to_string(&prov_path) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if v.get("generator")
                .and_then(Value::as_str)
                .unwrap_or("")
                .starts_with("gdzh-tools build-dictionary")
            {
                selected.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        selected.sort_by(|a, b| {
            crate::version_numbers(a)
                .cmp(&crate::version_numbers(b))
                .then_with(|| a.cmp(b))
        });
    } else {
        selected = versions.to_vec();
    }
    if selected.is_empty() {
        return Err("没有找到需要官方原包核验的规则构建字典版本".to_string());
    }

    let mut errors: Vec<String> = Vec::new();
    for version in &selected {
        match verify_one_official(root, version, packages_dir) {
            Ok(msg) => println!("{msg}"),
            Err(err) => {
                eprintln!("✗ {version}: {err}");
                errors.push(format!("{version}: {err}"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(format!("{} 个版本未通过官方原包与 AST 核验", errors.len()));
    }
    println!(
        "✓ 官方原包、checksums.txt 与 Rust AST 核验全部通过（{} 个版本）",
        selected.len()
    );
    Ok(())
}

fn verify_one_official(root: &Path, version: &str, packages_dir: &Path) -> Result<String, String> {
    let dict_dir = root.join("dictionaries").join(version);
    let prov_text = fs::read_to_string(dict_dir.join("provenance.json"))
        .map_err(|e| format!("缺少 provenance.json：{e}"))?;
    let prov: Value =
        serde_json::from_str(&prov_text).map_err(|e| format!("provenance.json 无法解析：{e}"))?;
    let package_url = prov
        .get("package_url")
        .and_then(Value::as_str)
        .ok_or("provenance 缺少 package_url")?;
    let checksums_url = prov
        .get("checksums_url")
        .and_then(Value::as_str)
        .ok_or("provenance 缺少 checksums_url")?;
    let package_sha = prov
        .get("package_sha256")
        .and_then(Value::as_str)
        .ok_or("provenance 缺少 package_sha256")?
        .to_ascii_lowercase();

    let work = packages_dir.join(version);
    fs::create_dir_all(&work).map_err(|e| format!("创建缓存目录失败：{e}"))?;
    let checksums_path = work.join("checksums.txt");
    run_checked(
        std::process::Command::new(curl_program())
            .args(["-fL", "--retry", "3", "-sS", "-o"])
            .arg(&checksums_path)
            .arg(checksums_url),
        "下载官方 checksums.txt",
    )?;
    let checksums_text =
        fs::read_to_string(&checksums_path).map_err(|e| format!("读取 checksums.txt：{e}"))?;
    let pkg_name = official_nupkg_name(version);
    let official_sha = checksum_entry_for(&checksums_text, &pkg_name)
        .ok_or_else(|| format!("官方 checksums.txt 中未找到 {pkg_name}"))?;
    if official_sha != package_sha {
        return Err(format!(
            "provenance 的 package_sha256 与官方 checksums.txt 不一致（{package_sha} != {official_sha}）"
        ));
    }

    let nupkg_path = work.join(&pkg_name);
    let cached_ok = nupkg_path.is_file()
        && sha256_file(&nupkg_path).ok().as_deref() == Some(package_sha.as_str());
    if !cached_ok {
        if nupkg_path.exists() {
            let _ = fs::remove_file(&nupkg_path);
        }
        let tmp_path = work.join(format!("{pkg_name}.part-{}", std::process::id()));
        let _ = fs::remove_file(&tmp_path);
        run_checked(
            std::process::Command::new(curl_program())
                .args(["-fL", "--retry", "3", "-sS", "-o"])
                .arg(&tmp_path)
                .arg(package_url),
            "下载官方 nupkg",
        )?;
        fs::rename(&tmp_path, &nupkg_path).map_err(|e| format!("重命名下载文件失败：{e}"))?;
    }
    let actual_pkg_sha = sha256_file(&nupkg_path)?;
    if actual_pkg_sha != package_sha {
        return Err(format!(
            "nupkg SHA-256 不一致：{actual_pkg_sha} != {package_sha}"
        ));
    }

    let extract_dir = work.join(format!("extract-{}", std::process::id()));
    if extract_dir.exists() {
        fs::remove_dir_all(&extract_dir).map_err(|e| format!("清理旧解包目录失败：{e}"))?;
    }
    fs::create_dir_all(&extract_dir).map_err(|e| format!("创建解包目录失败：{e}"))?;
    let result = (|| -> Result<String, String> {
        run_checked(
            std::process::Command::new(tar_program())
                .arg("-xf")
                .arg(&nupkg_path)
                .arg("-C")
                .arg(&extract_dir)
                .arg("lib/net45/resources/app/main.js")
                .arg("lib/net45/resources/app/renderer.js")
                .arg("lib/net45/resources/app/package.json"),
            "解包官方 nupkg 目标文件",
        )?;
        let app_dir = extract_dir.join("lib/net45/resources/app");
        let pkg_json: Value = serde_json::from_str(
            &fs::read_to_string(app_dir.join("package.json"))
                .map_err(|e| format!("读取包内 package.json：{e}"))?,
        )
        .map_err(|e| format!("包内 package.json 无法解析：{e}"))?;
        if pkg_json.get("version").and_then(Value::as_str) != Some(version) {
            return Err(format!("包内 package.json 版本不是 {version}"));
        }
        for target in TARGETS {
            let entry = prov
                .get("files")
                .and_then(|f| f.get(target))
                .ok_or_else(|| format!("provenance 缺少 {target}"))?;
            let orig_path = app_dir.join(target);
            let orig_sha = sha256_file(&orig_path)?;
            let expected_orig = entry
                .get("original_sha256")
                .and_then(Value::as_str)
                .unwrap_or("");
            if orig_sha != expected_orig {
                return Err(format!("{target} 原始散列与 provenance 不一致"));
            }
            let summary = crate::ast_verify::verify_files(&orig_path, &dict_dir.join(target))?;
            if let Some(val) = entry.get("validation") {
                let cl = val.get("changedLiterals").and_then(Value::as_u64);
                let ct = val.get("changedTemplateParts").and_then(Value::as_u64);
                if cl != Some(summary.changed_literals as u64)
                    || ct != Some(summary.changed_template_parts as u64)
                    || val.get("displayContextEnforced").and_then(Value::as_bool) != Some(true)
                {
                    return Err(format!(
                        "{target} AST 改动计数或 displayContextEnforced 与 provenance 不一致"
                    ));
                }
            } else {
                return Err(format!("{target} provenance 缺少 validation 记录"));
            }
        }
        Ok(format!(
            "  ✓ {version}：官方包散列、checksums、原脚本散列与 AST 计数一致"
        ))
    })();
    let _ = fs::remove_dir_all(&extract_dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_element_span_covers_raw_quasi_content() {
        let src = "const a = {label: `O&pen in ${x} now`};";
        let p = parse_to_json_with_ranges(src, Path::new("t.js")).unwrap();
        let root = p.get("node").unwrap_or(&p);
        fn find_tl(v: &Value) -> Option<&Value> {
            if v.get("type").and_then(Value::as_str) == Some("TemplateLiteral") {
                return Some(v);
            }
            match v {
                Value::Object(m) => m.values().find_map(find_tl),
                Value::Array(a) => a.iter().find_map(find_tl),
                _ => None,
            }
        }
        let tl = find_tl(root).unwrap();
        let quasis = tl.get("quasis").unwrap().as_array().unwrap();
        assert_eq!(quasis.len(), 2);
        for q in quasis {
            let (s, e) = node_range(q).unwrap();
            let slice = &src[s..e];
            let raw = q["value"]["raw"].as_str().unwrap();
            assert_eq!(slice, raw);
        }
    }

    #[test]
    fn decode_and_encode_js_strings_roundtrip() {
        assert_eq!(decode_js_quoted("\"Hello\"").as_deref(), Some("Hello"));
        assert_eq!(
            decode_js_quoted(r#"'It\'s \"ok\"\n\x41\u{4e2d}'"#).as_deref(),
            Some("It's \"ok\"\nA中")
        );
        assert_eq!(decode_js_quoted(r"'\uD83D'"), None);
        assert_eq!(decode_js_quoted(r"'\uD83D\uDE00'").as_deref(), Some("😀"));
        assert_eq!(decode_js_quoted(r"'\uD800'"), None);
        let enc = encode_js_string("命令(&F)\n\"引号\"", '"');
        assert_eq!(
            decode_js_quoted(&enc).as_deref(),
            Some("命令(&F)\n\"引号\"")
        );
    }

    #[test]
    fn mnemonic_and_template_expression_guards() {
        assert!(mnemonic_ok("&File", "文件(&F)"));
        assert!(!mnemonic_ok("&File", "文件"));
        assert!(mnemonic_ok("Plain && literal", "纯文本 && 字面"));
        assert!(!mnemonic_ok("Open", "打开(&O)"));
        assert_eq!(
            restore_mnemonics("&File", "文件").as_deref(),
            Some("文件(&F)")
        );
        assert_eq!(
            restore_mnemonics("&Remove…", "移除…").as_deref(),
            Some("移除(&R)…")
        );

        let exprs = template_expressions(r#"`O&pen in ${t??"shell"}`"#).unwrap();
        assert_eq!(exprs, vec![r#"t??"shell""#.to_string()]);
        assert_ne!(
            template_expressions(r#"`O&pen in ${t??"shell"}`"#),
            template_expressions(r#"`在 ${t??"终端"} 中打开(&P)`"#)
        );
    }

    #[test]
    fn applies_only_display_nodes_and_preserves_mnemonics_and_exprs() {
        let original = r#"const m={label:"&File",id:"file-menu",command:"open-file"};const c=fn("Remove");const u=flag?"&Open":"&Close";const s={label:`Run ${cmd??"shell"} now`};const lbl={label:`Open in ${"shell"}`};"#;
        let rules = concat!(
            "\"&File\">*.*<\"文件(&F)\">*.*<x.ts>*.*<renderer.js\n",
            "\"Remove\">*.*<\"移除\">*.*<x.ts>*.*<renderer.js\n",
            "\"&Open\">*.*<\"打开(&O)\">*.*<x.ts>*.*<renderer.js\n",
            "\"shell\">*.*<\"终端\">*.*<x.ts>*.*<renderer.js\n",
            "`Run ${cmd??\"shell\"} now`>*.*<`运行 ${cmd??\"shell\"} 现在`>*.*<x.ts>*.*<renderer.js\n",
            "`Open in ${\"shell\"}`>*.*<`在 ${\"终端\"} 中打开`>*.*<x.ts>*.*<renderer.js\n",
        );
        let (out, _, _) = apply_rules_to_source(
            original,
            rules,
            "renderer.js",
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        assert!(
            out.contains(r#"{label:"文件(&F)",id:"file-menu",command:"open-file"}"#),
            "{out}"
        );
        assert!(out.contains(r#"const c=fn("Remove")"#), "{out}");
        assert!(out.contains(r#"const u=flag?"&Open":"&Close""#), "{out}");
        // Template ${cmd??"shell"} keeps inner "shell", outer text becomes Chinese.
        assert!(out.contains(r#"`运行 ${cmd??"shell"} 现在`"#), "{out}");
        // Whole-template rule that alters inner expression is skipped, inner literal untouched.
        assert!(out.contains(r#"`Open in ${"shell"}`"#), "{out}");
    }

    #[test]
    fn rejects_non_display_property_and_template_expression_literals() {
        let original = r#"const a={type:"dialog",title:"Open"};const b=createElement("div",null,"Hello");const t={label:`Count: ${"items"}`};"#;
        let rules = concat!(
            "\"dialog\">*.*<\"对话框\">*.*<x>*.*<renderer.js\n",
            "\"Open\">*.*<\"打开\">*.*<x>*.*<renderer.js\n",
            "\"div\">*.*<\"容器\">*.*<x>*.*<renderer.js\n",
            "\"Hello\">*.*<\"你好\">*.*<x>*.*<renderer.js\n",
            "\"items\">*.*<\"项\">*.*<x>*.*<renderer.js\n",
        );
        let (out, _, _) = apply_rules_to_source(
            original,
            rules,
            "renderer.js",
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        assert!(out.contains(r#"type:"dialog""#), "{out}");
        assert!(out.contains(r#"title:"打开""#), "{out}");
        assert!(out.contains(r#"createElement("div",null,"你好")"#), "{out}");
        // "items" inside ${...} must not be translated as display text.
        assert!(out.contains(r#"${"items"}"#), "{out}");
    }
}

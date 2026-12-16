//! Dependency-free syntax highlighter producing per-line colored token spans.

use std::ops::Range;

use crate::language::{AttributeStyle, Language};

/// Semantic class of a highlighted code token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    Constant,
    String,
    Number,
    Comment,
    Function,
    Property,
    Operator,
    Punctuation,
    Attribute,
    Macro,
    Tag,
    TagName,
}

/// A single highlighted span of text. Tokens never span multiple lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
}

/// Zero-allocation byte-range span within a single source line, used internally by the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// One source line tokenized into colored spans.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightedLine {
    pub tokens: Vec<Token>,
}

impl HighlightedLine {
    /// Visible plain text of the line (concatenation of token texts).
    pub fn text(&self) -> String {
        let total_len: usize = self.tokens.iter().map(|t| t.text.len()).sum();
        let mut out = String::with_capacity(total_len);
        for t in &self.tokens {
            out.push_str(&t.text);
        }
        out
    }

    /// Number of visible characters on the line.
    pub fn char_count(&self) -> usize {
        self.tokens.iter().map(|t| t.text.chars().count()).sum()
    }
}

/// Zero-allocation line splitter matching `.replace("\r\n", "\n").replace('\r', "\n").split('\n')`.
struct RawLines<'a> {
    rest: &'a str,
    done: bool,
}

impl<'a> RawLines<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            rest: source,
            done: false,
        }
    }
}

impl<'a> Iterator for RawLines<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let bytes = self.rest.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                let line = &self.rest[..i];
                self.rest = &self.rest[i + 1..];
                return Some(line);
            }
            if b == b'\r' {
                let line = &self.rest[..i];
                let skip = if bytes.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                self.rest = &self.rest[i + skip..];
                return Some(line);
            }
        }
        self.done = true;
        Some(self.rest)
    }
}

/// Normalizes raw clipboard code into clean lines: expands tabs, strips trailing whitespace,
/// trims common leading indentation, and drops leading/trailing blank lines.
pub fn format_source(source: &str) -> Vec<String> {
    format_source_inner(source, None)
}

/// Same as [`format_source`], but stops after reading at most `max_lines` lines from the first
/// non-blank line (used for bounded UI previews so huge clipboard buffers stay instant).
pub fn format_source_limited(source: &str, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    format_source_inner(source, Some(max_lines))
}

fn format_source_inner(source: &str, max_lines: Option<usize>) -> Vec<String> {
    let mut raw: Vec<&str> = Vec::new();
    let mut started = false;
    for line in RawLines::new(source) {
        if !started {
            if line.trim().is_empty() {
                continue;
            }
            started = true;
        }
        raw.push(line);
        if max_lines.is_some_and(|limit| raw.len() >= limit) {
            break;
        }
    }
    while raw.last().is_some_and(|l| l.trim().is_empty()) {
        raw.pop();
    }
    if raw.is_empty() {
        return Vec::new();
    }

    const TAB_WIDTH: usize = 4;
    let min_indent = raw
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| leading_columns(l, TAB_WIDTH))
        .min()
        .unwrap_or(0);

    let mut out = Vec::with_capacity(raw.len());
    for line in raw {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }
        if !trimmed.contains('\t') {
            let skip = trimmed
                .bytes()
                .take_while(|&b| b == b' ')
                .count()
                .min(min_indent);
            out.push(trimmed[skip..].to_string());
        } else {
            out.push(expand_tabs_dedented(trimmed, TAB_WIDTH, min_indent));
        }
    }
    out
}

fn leading_columns(line: &str, tab_width: usize) -> usize {
    let mut col = 0usize;
    for b in line.bytes() {
        match b {
            b' ' => col += 1,
            b'\t' => col = ((col / tab_width) + 1) * tab_width,
            _ => break,
        }
    }
    col
}

fn expand_tabs_dedented(line: &str, tab_width: usize, dedent: usize) -> String {
    let mut out = String::with_capacity(line.len());
    let mut col = 0usize;
    let mut leading = true;
    for ch in line.chars() {
        if ch == '\t' {
            let next = ((col / tab_width) + 1) * tab_width;
            for c in col..next {
                if !leading || c >= dedent {
                    out.push(' ');
                }
            }
            col = next;
        } else {
            if ch != ' ' {
                leading = false;
            }
            if !leading || col >= dedent {
                out.push(ch);
            }
            col += 1;
        }
    }
    out
}

/// Tokenizes already-formatted lines for `language`, carrying multi-line block comment state
/// across lines.
pub fn highlight_lines(lines: &[String], language: Language) -> Vec<HighlightedLine> {
    let all_spans = highlight_line_spans(lines, language);
    lines
        .iter()
        .zip(all_spans)
        .map(|(line, spans)| HighlightedLine {
            tokens: spans
                .into_iter()
                .map(|span| Token {
                    text: line[span.range].to_string(),
                    kind: span.kind,
                })
                .collect(),
        })
        .collect()
}

/// Zero-allocation tokenizer producing byte-range spans referencing each line in `lines`.
pub(crate) fn highlight_line_spans(lines: &[String], language: Language) -> Vec<Vec<Span>> {
    match language {
        Language::Markdown => return highlight_markdown_spans(lines),
        Language::Html => return highlight_markup_spans(lines),
        Language::Css => return highlight_css_spans(lines),
        _ => {}
    }
    let syntax = language.syntax();
    let mut out = Vec::with_capacity(lines.len());
    let mut block_comment: Option<(&'static str, &'static str)> = None;
    for line in lines {
        let mut spans: Vec<Span> = Vec::new();
        let mut idx = 0usize;
        // Continue an open block comment from the previous line.
        if let Some((_open, close)) = block_comment {
            if let Some(pos) = line.find(close) {
                let end = pos + close.len();
                push_span(&mut spans, 0..end, TokenKind::Comment);
                idx = end;
                block_comment = None;
            } else {
                push_span(&mut spans, 0..line.len(), TokenKind::Comment);
                out.push(spans);
                continue;
            }
        }
        let mut plain_start = idx;
        while idx < line.len() {
            // Block comment start.
            if let Some((open, close)) = syntax.block_comment
                && line[idx..].starts_with(open)
            {
                flush_plain_span(&mut spans, plain_start..idx);
                if let Some(pos) = line[idx + open.len()..].find(close) {
                    let end = idx + open.len() + pos + close.len();
                    push_span(&mut spans, idx..end, TokenKind::Comment);
                    idx = end;
                } else {
                    push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                    block_comment = Some((open, close));
                    idx = line.len();
                }
                plain_start = idx;
                continue;
            }
            // Line comment.
            if syntax
                .line_comments
                .iter()
                .any(|m| line[idx..].starts_with(*m))
            {
                flush_plain_span(&mut spans, plain_start..idx);
                push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                idx = line.len();
                plain_start = idx;
                break;
            }

            let ch = line[idx..].chars().next().unwrap();
            let ch_len = ch.len_utf8();

            // String / char literals (in Rust, distinguish `'c'` char literals from `'a` lifetimes
            // so lifetimes never swallow trailing code or comments as a string).
            if syntax.quotes.iter().any(|q| q.ch() == ch) {
                let end = if ch == '\'' && syntax.raw_strings {
                    scan_rust_char_literal(line, idx)
                } else {
                    scan_string(line, idx, ch, syntax.triple_quotes)
                };
                if let Some(end) = end {
                    flush_plain_span(&mut spans, plain_start..idx);
                    // JSON / YAML / TOML quoted keys: `"key":`.
                    let kind = if syntax.key_colon_properties
                        && line[end..].trim_start().starts_with(':')
                    {
                        TokenKind::Property
                    } else {
                        TokenKind::String
                    };
                    push_span(&mut spans, idx..end, kind);
                    idx = end;
                    plain_start = idx;
                    continue;
                }
            }

            // Rust raw strings: r"...", r#"..."#, br"...".
            if syntax.raw_strings
                && ch == 'r'
                && let Some(end) = scan_raw_string(line, idx)
            {
                flush_plain_span(&mut spans, plain_start..idx);
                push_span(&mut spans, idx..end, TokenKind::String);
                idx = end;
                plain_start = idx;
                continue;
            }

            // Preprocessor directives: #include, #define, ...
            if syntax.attributes == AttributeStyle::Preprocessor && ch == '#' {
                flush_plain_span(&mut spans, plain_start..idx);
                let end = line[idx..]
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '#')
                    .map(|p| idx + p)
                    .unwrap_or(line.len());
                push_span(&mut spans, idx..end, TokenKind::Attribute);
                idx = end;
                plain_start = idx;
                continue;
            }

            // Rust / C# attributes: `#[...]` / `#![...]`.
            if syntax.attributes == AttributeStyle::HashBracket && ch == '#' {
                let bracket_offset = if line[idx + ch_len..].starts_with('[') {
                    Some(idx + ch_len)
                } else if line[idx + ch_len..].starts_with("![") {
                    Some(idx + ch_len + 1)
                } else {
                    None
                };
                if let Some(bracket_idx) = bracket_offset {
                    flush_plain_span(&mut spans, plain_start..idx);
                    let end = matching_bracket(line, bracket_idx).unwrap_or(line.len());
                    push_span(&mut spans, idx..end, TokenKind::Attribute);
                    idx = end;
                    plain_start = idx;
                    continue;
                }
            }

            // Python / Java / Kotlin decorators & annotations: `@Override`, `@dataclass`.
            if syntax.attributes == AttributeStyle::AtSign && ch == '@' {
                flush_plain_span(&mut spans, plain_start..idx);
                let end = scan_identifier_end(line, idx + ch_len);
                push_span(&mut spans, idx..end, TokenKind::Attribute);
                idx = end;
                plain_start = idx;
                continue;
            }

            // Numbers.
            if ch.is_ascii_digit()
                && (idx == 0 || !is_ident_continue(line[..idx].chars().next_back().unwrap_or(' ')))
            {
                flush_plain_span(&mut spans, plain_start..idx);
                let end = scan_number(line, idx);
                push_span(&mut spans, idx..end, TokenKind::Number);
                idx = end;
                plain_start = idx;
                continue;
            }

            // Identifiers & keywords.
            if is_ident_start(ch) {
                let end = scan_identifier_end(line, idx);
                let word = &line[idx..end];
                if let Some(kind) = classify_word(word, &line[end..], &syntax) {
                    flush_plain_span(&mut spans, plain_start..idx);
                    push_span(&mut spans, idx..end, kind);
                    idx = end;
                    plain_start = idx;
                } else {
                    idx = end;
                }
                continue;
            }

            // Rust macro invocation `foo!`.
            if ch == '!' && syntax.attributes == AttributeStyle::HashBracket && idx > 0 {
                idx += ch_len;
                continue;
            }

            // Operators.
            if is_operator_char(ch) {
                flush_plain_span(&mut spans, plain_start..idx);
                let end = scan_operator(line, idx);
                push_span(&mut spans, idx..end, TokenKind::Operator);
                idx = end;
                plain_start = idx;
                continue;
            }

            idx += ch_len;
        }
        flush_plain_span(&mut spans, plain_start..line.len());
        out.push(spans);
    }
    out
}

/// Tokenizes HTML / XML markup: tag names, attribute names, attribute values, comments,
/// and text content.
fn highlight_markup_spans(lines: &[String]) -> Vec<Vec<Span>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut in_comment = false;
    for line in lines {
        let mut spans = Vec::new();
        let mut idx = 0usize;
        while idx < line.len() {
            if in_comment {
                if let Some(pos) = line[idx..].find("-->") {
                    let end = idx + pos + 3;
                    push_span(&mut spans, idx..end, TokenKind::Comment);
                    idx = end;
                    in_comment = false;
                } else {
                    push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                    idx = line.len();
                }
                continue;
            }
            if line[idx..].starts_with("<!--") {
                if let Some(pos) = line[idx..].find("-->") {
                    let end = idx + pos + 3;
                    push_span(&mut spans, idx..end, TokenKind::Comment);
                    idx = end;
                } else {
                    push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                    idx = line.len();
                    in_comment = true;
                }
                continue;
            }
            if line[idx..].starts_with("</") || line[idx..].starts_with('<') {
                let close = line[idx..].starts_with("</");
                let start = idx;
                idx += if close { 2 } else { 1 };
                let name_start = idx;
                idx = scan_identifier_end(line, idx);
                push_span(&mut spans, start..name_start, TokenKind::Operator);
                push_span(&mut spans, name_start..idx, TokenKind::Tag);
                // Attributes until `>`.
                while idx < line.len() {
                    let ch = line[idx..].chars().next().unwrap();
                    if ch == '>' {
                        push_span(&mut spans, idx..idx + 1, TokenKind::Operator);
                        idx += 1;
                        break;
                    }
                    if ch.is_whitespace() {
                        let ws_start = idx;
                        idx += ch.len_utf8();
                        while idx < line.len()
                            && line[idx..].chars().next().unwrap().is_whitespace()
                        {
                            idx += line[idx..].chars().next().unwrap().len_utf8();
                        }
                        push_span(&mut spans, ws_start..idx, TokenKind::Plain);
                        continue;
                    }
                    if ch == '=' {
                        push_span(&mut spans, idx..idx + 1, TokenKind::Operator);
                        idx += 1;
                        continue;
                    }
                    if (ch == '"' || ch == '\'')
                        && let Some(end) = scan_string(line, idx, ch, false)
                    {
                        push_span(&mut spans, idx..end, TokenKind::String);
                        idx = end;
                        continue;
                    }
                    if is_ident_start(ch) || ch == '-' {
                        let attr_start = idx;
                        idx = scan_identifier_end(line, idx);
                        if idx == attr_start {
                            idx += ch.len_utf8();
                        }
                        push_span(&mut spans, attr_start..idx, TokenKind::Attribute);
                        continue;
                    }
                    let unk_start = idx;
                    idx += ch.len_utf8();
                    push_span(&mut spans, unk_start..idx, TokenKind::Plain);
                }
                continue;
            }
            // Plain text run until next `<`.
            let text_start = idx;
            idx = line[idx..].find('<').map(|p| idx + p).unwrap_or(line.len());
            push_span(&mut spans, text_start..idx, TokenKind::Plain);
        }
        out.push(spans);
    }
    out
}

/// Tokenizes CSS: at-rules, selectors, property names, values, and comments.
fn highlight_css_spans(lines: &[String]) -> Vec<Vec<Span>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut in_comment = false;
    let mut in_block = false;
    for line in lines {
        let mut spans = Vec::new();
        let mut idx = 0usize;
        while idx < line.len() {
            if in_comment {
                if let Some(pos) = line[idx..].find("*/") {
                    let end = idx + pos + 2;
                    push_span(&mut spans, idx..end, TokenKind::Comment);
                    idx = end;
                    in_comment = false;
                } else {
                    push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                    idx = line.len();
                }
                continue;
            }
            let ch = line[idx..].chars().next().unwrap();
            if line[idx..].starts_with("/*") {
                if let Some(pos) = line[idx..].find("*/") {
                    let end = idx + pos + 2;
                    push_span(&mut spans, idx..end, TokenKind::Comment);
                    idx = end;
                } else {
                    push_span(&mut spans, idx..line.len(), TokenKind::Comment);
                    in_comment = true;
                    idx = line.len();
                }
                continue;
            }
            if ch == '@' {
                let end = scan_identifier_end(line, idx + 1).max(idx + 1);
                push_span(&mut spans, idx..end, TokenKind::Keyword);
                idx = end;
                continue;
            }
            if ch == '{' {
                in_block = true;
                push_span(&mut spans, idx..idx + 1, TokenKind::Punctuation);
                idx += 1;
                continue;
            }
            if ch == '}' {
                in_block = false;
                push_span(&mut spans, idx..idx + 1, TokenKind::Punctuation);
                idx += 1;
                continue;
            }
            if ch == '#' || ch == '.' {
                let end = line[idx + 1..]
                    .find(|c: char| !is_ident_continue(c) && c != '-')
                    .map(|p| idx + 1 + p)
                    .unwrap_or(line.len());
                push_span(
                    &mut spans,
                    idx..end,
                    if in_block {
                        TokenKind::Number
                    } else {
                        TokenKind::Type
                    },
                );
                idx = end;
                continue;
            }
            if (ch == '"' || ch == '\'')
                && let Some(end) = scan_string(line, idx, ch, false)
            {
                push_span(&mut spans, idx..end, TokenKind::String);
                idx = end;
                continue;
            }
            if ch.is_ascii_digit() {
                let end = scan_number(line, idx);
                push_span(&mut spans, idx..end, TokenKind::Number);
                idx = end;
                continue;
            }
            if is_ident_start(ch) || ch == '-' {
                let end = line[idx..]
                    .find(|c: char| !is_ident_continue(c) && c != '-')
                    .map(|p| idx + p)
                    .unwrap_or(line.len());
                let rest = &line[end..];
                let kind = if syntax_property_ctx(rest, in_block) {
                    TokenKind::Property
                } else if rest.trim_start().starts_with('(') {
                    TokenKind::Function
                } else {
                    TokenKind::Plain
                };
                push_span(&mut spans, idx..end, kind);
                idx = end;
                continue;
            }
            // Punctuation & whitespace accumulate as plain.
            let plain_start = idx;
            idx += ch.len_utf8();
            while idx < line.len() {
                let c = line[idx..].chars().next().unwrap();
                if line[idx..].starts_with("/*")
                    || c == '@'
                    || c == '{'
                    || c == '}'
                    || c == '#'
                    || c == '.'
                    || c == '"'
                    || c == '\''
                    || c.is_ascii_digit()
                    || is_ident_start(c)
                {
                    break;
                }
                idx += c.len_utf8();
            }
            push_span(&mut spans, plain_start..idx, TokenKind::Plain);
        }
        out.push(spans);
    }
    out
}

fn syntax_property_ctx(rest: &str, in_block: bool) -> bool {
    in_block && rest.trim_start().starts_with(':')
}

fn highlight_markdown_spans(lines: &[String]) -> Vec<Vec<Span>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut in_fence = false;
    for line in lines {
        let mut spans = Vec::new();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            push_span(&mut spans, 0..line.len(), TokenKind::Comment);
        } else if in_fence {
            push_span(&mut spans, 0..line.len(), TokenKind::String);
        } else if trimmed.starts_with('#') {
            let lead = line.len() - trimmed.len();
            let marker_len = trimmed.bytes().take_while(|&b| b == b'#').count() + 1;
            let split = lead + marker_len.min(line.len() - lead);
            push_span(&mut spans, 0..split, TokenKind::Keyword);
            push_span(&mut spans, split..line.len(), TokenKind::Plain);
        } else if trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("> ")
        {
            let lead = line.len() - trimmed.len();
            push_span(&mut spans, 0..lead + 2, TokenKind::Keyword);
            push_span(&mut spans, lead + 2..line.len(), TokenKind::Plain);
        } else {
            push_span(&mut spans, 0..line.len(), TokenKind::Plain);
        }
        out.push(spans);
    }
    out
}

fn push_span(spans: &mut Vec<Span>, range: Range<usize>, kind: TokenKind) {
    if range.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    spans.push(Span { range, kind });
}

fn flush_plain_span(spans: &mut Vec<Span>, range: Range<usize>) {
    push_span(spans, range, TokenKind::Plain);
}

fn classify_word(word: &str, rest: &str, syntax: &crate::language::Syntax) -> Option<TokenKind> {
    let contains = |table: &[&str]| -> bool {
        if syntax.case_insensitive_keywords {
            table.iter().any(|k| k.eq_ignore_ascii_case(word))
        } else {
            table.contains(&word)
        }
    };
    if contains(syntax.keywords) {
        return Some(TokenKind::Keyword);
    }
    if contains(syntax.types) {
        return Some(TokenKind::Type);
    }
    if contains(syntax.constants) {
        return Some(TokenKind::Constant);
    }
    // Property keys in JSON / YAML / TOML / CSS: `key:`.
    if syntax.key_colon_properties && rest.trim_start().starts_with(':') {
        return Some(TokenKind::Property);
    }
    // Function call or definition: `name(`.
    if rest.trim_start().starts_with('(') {
        return Some(TokenKind::Function);
    }
    // Macro invocation: `name!` in Rust.
    if syntax.attributes == AttributeStyle::HashBracket && rest.starts_with('!') {
        return Some(TokenKind::Macro);
    }
    None
}

fn scan_identifier_end(line: &str, start: usize) -> usize {
    let mut end = start;
    for (off, ch) in line[start..].char_indices() {
        if off == 0 {
            if !is_ident_start(ch) {
                return start;
            }
        } else if !is_ident_continue(ch) {
            return start + off;
        }
        end = start + off + ch.len_utf8();
    }
    end
}

fn scan_number(line: &str, start: usize) -> usize {
    let bytes = line.as_bytes();
    let mut i = start;
    if line[start..].starts_with("0x") || line[start..].starts_with("0X") {
        i += 2;
        while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
            i += 1;
        }
        return i;
    }
    if line[start..].starts_with("0b") || line[start..].starts_with("0B") {
        i += 2;
        while i < bytes.len() && (bytes[i] == b'0' || bytes[i] == b'1' || bytes[i] == b'_') {
            i += 1;
        }
        return i;
    }
    let mut seen_dot = false;
    let mut seen_exp = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_digit() || c == '_' {
            i += 1;
        } else if c == '.' && !seen_dot && !seen_exp {
            // Only consume the dot when followed by a digit, so `1..2` stays an operator.
            if i + 1 < bytes.len() && (bytes[i + 1] as char).is_ascii_digit() {
                seen_dot = true;
                i += 1;
            } else {
                break;
            }
        } else if (c == 'e' || c == 'E') && !seen_exp {
            seen_exp = true;
            i += 1;
            if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                i += 1;
            }
        } else if c.is_ascii_alphabetic() {
            // Numeric suffix (`u32`, `f64`, `L`, ...).
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Scans a Rust character literal (`'a'`, `'\n'`, `'\x7f'`, `'\u{1f600}'`), returning `None`
/// for lifetimes (`'a`, `'static`, `'_`) or loop labels (`'outer:`).
fn scan_rust_char_literal(line: &str, start: usize) -> Option<usize> {
    let rest = &line[start + 1..];
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    if first == '\'' {
        return None;
    }
    if first == '\\' {
        // Escape sequence: `\n`, `\xNN`, `\u{...}` followed by closing `'`.
        let mut escaped_body = 0usize;
        for (off, ch) in chars {
            if ch == '\'' {
                return if escaped_body > 0 {
                    Some(start + 1 + off + 1)
                } else {
                    None
                };
            }
            escaped_body += 1;
            if escaped_body > 12 {
                return None;
            }
        }
        return None;
    }
    // Single Unicode scalar value immediately followed by closing `'`.
    let (next_off, next_ch) = chars.next()?;
    if next_ch == '\'' {
        Some(start + 1 + next_off + 1)
    } else {
        None
    }
}

fn scan_string(line: &str, start: usize, quote: char, triple_quotes: bool) -> Option<usize> {
    if triple_quotes {
        let triple = match quote {
            '"' => Some("\"\"\""),
            '\'' => Some("'''"),
            _ => None,
        };
        if let Some(triple) = triple
            && line[start..].starts_with(triple)
        {
            if let Some(pos) = line[start + 3..].find(triple) {
                return Some(start + 3 + pos + 3);
            }
            return Some(line.len());
        }
    }
    let mut escaped = false;
    for (off, ch) in line[start + quote.len_utf8()..].char_indices() {
        let idx = start + quote.len_utf8() + off;
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some(idx + ch.len_utf8());
        }
    }
    Some(line.len())
}

fn scan_raw_string(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = start + 1;
    let mut hash_count = 0usize;
    while i < bytes.len() && bytes[i] == b'#' {
        hash_count += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    let mut pos = i + 1;
    while pos < bytes.len() {
        if bytes[pos] == b'"' {
            let end = pos + 1 + hash_count;
            if end <= bytes.len() && bytes[pos + 1..end].iter().all(|&b| b == b'#') {
                return Some(end);
            }
        }
        pos += 1;
    }
    Some(line.len())
}

fn scan_operator(line: &str, start: usize) -> usize {
    const MULTI: &[&str] = &[
        "===", "!==", ">>>", "<<=", ">>=", "**=", "...", "::", "->", "=>", "==", "!=", "<=", ">=",
        "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<", ">>", ":=",
        "..", "?.", "??", "**", "|>", "<-",
    ];
    for op in MULTI {
        if line[start..].starts_with(op) {
            return start + op.len();
        }
    }
    let ch = line[start..].chars().next().unwrap();
    start + ch.len_utf8()
}

fn is_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '$'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn is_operator_char(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-'
            | '*'
            | '/'
            | '%'
            | '='
            | '<'
            | '>'
            | '!'
            | '&'
            | '|'
            | '^'
            | '~'
            | '?'
            | ':'
            | '.'
    )
}

fn matching_bracket(line: &str, open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (off, ch) in line[open_idx..].char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open_idx + off + 1);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_source_expands_tabs_and_dedents() {
        let raw = "\n\tfn main() {\n\t\tprintln!(\"hi\");   \n\t}\n\n";
        let lines = format_source(raw);
        assert_eq!(
            lines,
            vec![
                "fn main() {".to_string(),
                "    println!(\"hi\");".to_string(),
                "}".to_string(),
            ]
        );
    }

    #[test]
    fn formats_source_handles_crlf_and_limit() {
        let raw = "\r\n\r\n  line 1\r\n    line 2\r  line 3\n  line 4\n";
        assert_eq!(
            format_source_limited(raw, 2),
            vec!["line 1".to_string(), "  line 2".to_string()]
        );
    }

    #[test]
    fn highlights_rust_keywords_strings_and_comments() {
        let lines = vec![
            "fn main() {".to_string(),
            "    // comment".to_string(),
            "    println!(\"hi\");".to_string(),
        ];
        let out = highlight_lines(&lines, Language::Rust);
        assert!(
            out[0]
                .tokens
                .iter()
                .any(|t| t.text == "fn" && t.kind == TokenKind::Keyword)
        );
        assert!(out[1].tokens.iter().any(|t| t.kind == TokenKind::Comment));
        assert!(
            out[2]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::Macro && t.text == "println")
        );
        assert!(out[2].tokens.iter().any(|t| t.kind == TokenKind::String));
    }

    #[test]
    fn highlights_rust_raw_strings_without_alloc() {
        let lines = vec![r###"let s = r#"hello "world""#;"###.to_string()];
        let out = highlight_lines(&lines, Language::Rust);
        assert!(
            out[0]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::String && t.text == r###"r#"hello "world""#"###)
        );
    }

    #[test]
    fn highlights_multiline_block_comments() {
        let lines = vec![
            "/* start".to_string(),
            "still comment".to_string(),
            "end */ let x = 1;".to_string(),
        ];
        let out = highlight_lines(&lines, Language::JavaScript);
        assert!(out[1].tokens.iter().all(|t| t.kind == TokenKind::Comment));
        assert!(
            out[2]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::Keyword && t.text == "let")
        );
    }

    #[test]
    fn highlights_rust_lifetimes_without_swallowing_comments() {
        let lines = vec!["fn render<'a>(ui: &mut Ui<'_>, ch: '\\n') { // trailing".to_string()];
        let out = highlight_lines(&lines, Language::Rust);
        assert!(
            out[0]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::Comment && t.text == "// trailing")
        );
        assert!(
            out[0]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::String && t.text == "'\\n'")
        );
    }

    #[test]
    fn highlights_json_property_keys() {
        let lines = vec!["  \"name\": \"steve\",".to_string()];
        let out = highlight_lines(&lines, Language::Json);
        assert!(
            out[0]
                .tokens
                .iter()
                .any(|t| t.kind == TokenKind::Property && t.text.contains("name"))
        );
    }
}

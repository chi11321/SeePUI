//! Supported clipboard code languages, ML + heuristic language detection, and per-language
//! lexical rules (keywords, comment markers, string delimiters).

use serde::{Deserialize, Serialize};

use crate::keywords::*;

/// A programming or markup language supported by the code image generator.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Go,
    C,
    Cpp,
    CSharp,
    Java,
    Kotlin,
    Swift,
    Ruby,
    Php,
    Shell,
    Sql,
    Lua,
    Haskell,
    Json,
    Yaml,
    Toml,
    Html,
    Css,
    Markdown,
    #[default]
    PlainText,
}

impl Language {
    /// Every language offered by the manual language picker, in display order.
    pub const ALL: [Self; 23] = [
        Self::Rust,
        Self::Python,
        Self::JavaScript,
        Self::TypeScript,
        Self::Go,
        Self::C,
        Self::Cpp,
        Self::CSharp,
        Self::Java,
        Self::Kotlin,
        Self::Swift,
        Self::Ruby,
        Self::Php,
        Self::Shell,
        Self::Sql,
        Self::Lua,
        Self::Haskell,
        Self::Json,
        Self::Yaml,
        Self::Toml,
        Self::Html,
        Self::Css,
        Self::Markdown,
    ];

    /// Stable lowercase identifier used in configuration and persisted state.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Go => "go",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::CSharp => "csharp",
            Self::Java => "java",
            Self::Kotlin => "kotlin",
            Self::Swift => "swift",
            Self::Ruby => "ruby",
            Self::Php => "php",
            Self::Shell => "shell",
            Self::Sql => "sql",
            Self::Lua => "lua",
            Self::Haskell => "haskell",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Html => "html",
            Self::Css => "css",
            Self::Markdown => "markdown",
            Self::PlainText => "plaintext",
        }
    }

    /// Human-readable language name shown in the title bar and language picker.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Go => "Go",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::CSharp => "C#",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Swift => "Swift",
            Self::Ruby => "Ruby",
            Self::Php => "PHP",
            Self::Shell => "Shell",
            Self::Sql => "SQL",
            Self::Lua => "Lua",
            Self::Haskell => "Haskell",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Markdown => "Markdown",
            Self::PlainText => "Plain Text",
        }
    }

    /// Conventional file extension (without the dot) used to build the fake window title.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Rust => "rs",
            Self::Python => "py",
            Self::JavaScript => "js",
            Self::TypeScript => "ts",
            Self::Go => "go",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::CSharp => "cs",
            Self::Java => "java",
            Self::Kotlin => "kt",
            Self::Swift => "swift",
            Self::Ruby => "rb",
            Self::Php => "php",
            Self::Shell => "sh",
            Self::Sql => "sql",
            Self::Lua => "lua",
            Self::Haskell => "hs",
            Self::Json => "json",
            Self::Yaml => "yml",
            Self::Toml => "toml",
            Self::Html => "html",
            Self::Css => "css",
            Self::Markdown => "md",
            Self::PlainText => "txt",
        }
    }

    /// Default file name shown centered in the macOS-style title bar.
    pub const fn default_filename(self) -> &'static str {
        match self {
            Self::Rust => "main.rs",
            Self::Python => "main.py",
            Self::JavaScript => "index.js",
            Self::TypeScript => "index.ts",
            Self::Go => "main.go",
            Self::C => "main.c",
            Self::Cpp => "main.cpp",
            Self::CSharp => "Program.cs",
            Self::Java => "Main.java",
            Self::Kotlin => "Main.kt",
            Self::Swift => "main.swift",
            Self::Ruby => "main.rb",
            Self::Php => "index.php",
            Self::Shell => "script.sh",
            Self::Sql => "query.sql",
            Self::Lua => "main.lua",
            Self::Haskell => "Main.hs",
            Self::Json => "data.json",
            Self::Yaml => "config.yml",
            Self::Toml => "config.toml",
            Self::Html => "index.html",
            Self::Css => "style.css",
            Self::Markdown => "README.md",
            Self::PlainText => "snippet.txt",
        }
    }

    /// Parses a persisted language id (case-insensitive) back into a [`Language`].
    pub fn parse_id(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .chain(std::iter::once(Self::PlainText))
            .find(|lang| lang.id() == lower)
    }

    pub(crate) const fn syntax(self) -> Syntax {
        match self {
            Self::Rust => Syntax {
                keywords: RUST_KEYWORDS,
                types: RUST_TYPES,
                constants: RUST_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: true,
                triple_quotes: false,
                attributes: AttributeStyle::HashBracket,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Python => Syntax {
                keywords: PYTHON_KEYWORDS,
                types: PYTHON_TYPES,
                constants: PYTHON_CONSTANTS,
                line_comments: &["#"],
                block_comment: None,
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: true,
                attributes: AttributeStyle::AtSign,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::JavaScript | Self::TypeScript => Syntax {
                keywords: JS_KEYWORDS,
                types: JS_TYPES,
                constants: JS_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double, Quote::Backtick],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::AtSign,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Go => Syntax {
                keywords: GO_KEYWORDS,
                types: GO_TYPES,
                constants: GO_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double, Quote::Backtick],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::C => Syntax {
                keywords: C_KEYWORDS,
                types: C_TYPES,
                constants: C_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::Preprocessor,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Cpp => Syntax {
                keywords: CPP_KEYWORDS,
                types: CPP_TYPES,
                constants: C_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::Preprocessor,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::CSharp => Syntax {
                keywords: CSHARP_KEYWORDS,
                types: CSHARP_TYPES,
                constants: CSHARP_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::HashBracket,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Java => Syntax {
                keywords: JAVA_KEYWORDS,
                types: JAVA_TYPES,
                constants: JAVA_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::AtSign,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Kotlin => Syntax {
                keywords: KOTLIN_KEYWORDS,
                types: KOTLIN_TYPES,
                constants: KOTLIN_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::AtSign,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Swift => Syntax {
                keywords: SWIFT_KEYWORDS,
                types: SWIFT_TYPES,
                constants: SWIFT_CONSTANTS,
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::AtSign,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Ruby => Syntax {
                keywords: RUBY_KEYWORDS,
                types: RUBY_TYPES,
                constants: RUBY_CONSTANTS,
                line_comments: &["#"],
                block_comment: Some(("=begin", "=end")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Php => Syntax {
                keywords: PHP_KEYWORDS,
                types: PHP_TYPES,
                constants: PHP_CONSTANTS,
                line_comments: &["//", "#"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Shell => Syntax {
                keywords: SHELL_KEYWORDS,
                types: SHELL_TYPES,
                constants: SHELL_CONSTANTS,
                line_comments: &["#"],
                block_comment: None,
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Sql => Syntax {
                keywords: SQL_KEYWORDS,
                types: SQL_TYPES,
                constants: SQL_CONSTANTS,
                line_comments: &["--"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: true,
            },
            Self::Lua => Syntax {
                keywords: LUA_KEYWORDS,
                types: LUA_TYPES,
                constants: LUA_CONSTANTS,
                line_comments: &["--"],
                block_comment: Some(("--[[", "]]")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Haskell => Syntax {
                keywords: HASKELL_KEYWORDS,
                types: HASKELL_TYPES,
                constants: HASKELL_CONSTANTS,
                line_comments: &["--"],
                block_comment: Some(("{-", "-}")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
            Self::Json => Syntax {
                keywords: &[],
                types: &[],
                constants: &["true", "false", "null"],
                line_comments: &[],
                block_comment: None,
                quotes: &[Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: true,
                case_insensitive_keywords: false,
            },
            Self::Yaml | Self::Toml => Syntax {
                keywords: &[],
                types: &[],
                constants: &["true", "false", "null", "yes", "no"],
                line_comments: &["#"],
                block_comment: None,
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: true,
                case_insensitive_keywords: false,
            },
            Self::Html => Syntax {
                keywords: HTML_KEYWORDS,
                types: &[],
                constants: &[],
                line_comments: &[],
                block_comment: Some(("<!--", "-->")),
                quotes: &[Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::MarkupTag,
                key_colon_properties: false,
                case_insensitive_keywords: true,
            },
            Self::Css => Syntax {
                keywords: CSS_AT_RULES,
                types: &[],
                constants: &[],
                line_comments: &["//"],
                block_comment: Some(("/*", "*/")),
                quotes: &[Quote::Single, Quote::Double],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::Css,
                key_colon_properties: true,
                case_insensitive_keywords: false,
            },
            Self::Markdown | Self::PlainText => Syntax {
                keywords: &[],
                types: &[],
                constants: &[],
                line_comments: &[],
                block_comment: None,
                quotes: &[],
                raw_strings: false,
                triple_quotes: false,
                attributes: AttributeStyle::None,
                key_colon_properties: false,
                case_insensitive_keywords: false,
            },
        }
    }
}

/// Lexical rules driving the generic tokenizer in [`crate::highlight`].
pub(crate) struct Syntax {
    pub keywords: &'static [&'static str],
    pub types: &'static [&'static str],
    pub constants: &'static [&'static str],
    pub line_comments: &'static [&'static str],
    pub block_comment: Option<(&'static str, &'static str)>,
    pub quotes: &'static [Quote],
    /// Supports Rust-style raw strings (`r"..."`, `r#"..."#`).
    pub raw_strings: bool,
    /// Supports Python-style triple-quoted strings and docstrings.
    pub triple_quotes: bool,
    pub attributes: AttributeStyle,
    /// Marks identifiers directly followed by `:` as property keys (JSON/YAML/TOML/CSS).
    pub key_colon_properties: bool,
    pub case_insensitive_keywords: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quote {
    Single,
    Double,
    Backtick,
}

impl Quote {
    pub(crate) const fn ch(self) -> char {
        match self {
            Self::Single => '\'',
            Self::Double => '"',
            Self::Backtick => '`',
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttributeStyle {
    None,
    /// `#[...]` (Rust) and `[Attr]` (C#).
    HashBracket,
    /// `@Decorator` / Java annotations.
    AtSign,
    /// `#include`, `#define`, ... directives.
    Preprocessor,
    /// Markup `<tag attr="v">` elements.
    MarkupTag,
    /// CSS selectors, `@media`, `#id`, `.class`, `property: value;`.
    Css,
}

/// Minimum top-class probability for the embedded ML classifier to be trusted.
const MODEL_MIN_CONFIDENCE: f32 = 0.5;
/// Maximum UTF-8 byte prefix scanned by fallback keyword heuristics so huge clipboard buffers
/// stay fast and bounded in memory.
const HEURISTIC_MAX_BYTES: usize = 16 * 1024;

/// Truncates `s` to at most `max_bytes` bytes without splitting a UTF-8 code point.
fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Detects the most likely language of a clipboard snippet.
///
/// Exact structural signals (shebang, strict JSON object/array, `<?php`, HTML doctype) are
/// checked first, then a small embedded ML classifier ([`betlang`], a Magika student model) runs
/// fully locally. When the model is not confident enough, keyword-based heuristics act as fallback.
/// Returns `None` when nothing is confident enough, in which case the caller shows the manual
/// language picker dialog.
pub fn detect(source: &str) -> Option<Language> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Strong, near-certain signals first.
    if let Some(shebang_lang) = detect_shebang(trimmed) {
        return Some(shebang_lang);
    }
    // Only treat structured JSON documents (objects/arrays) as JSON, and validate without
    // allocating a DOM tree so bare literals like `42` or `"hello"` are not misclassified.
    if (trimmed.starts_with('{') || trimmed.starts_with('['))
        && serde_json::from_str::<serde::de::IgnoredAny>(trimmed).is_ok()
    {
        return Some(Language::Json);
    }
    let sample = truncate_utf8(trimmed, HEURISTIC_MAX_BYTES);
    if sample.contains("<?php") {
        return Some(Language::Php);
    }
    if trimmed.starts_with("<!DOCTYPE html") || trimmed.starts_with("<!doctype html") {
        return Some(Language::Html);
    }
    if has_unambiguous_rust_syntax(sample) {
        return Some(Language::Rust);
    }

    // Embedded ML classifier first; fall back to bounded keyword heuristics when unsure.
    detect_with_model(trimmed).or_else(|| detect_by_heuristics(sample))
}

/// Checks for line-leading syntax that is uniquely Rust (e.g. `pub(crate)`, `#[derive(`, `#![`),
/// preventing Rust files with embedded strings/keyword tables from being misclassified by the ML
/// classifier.
fn has_unambiguous_rust_syntax(sample: &str) -> bool {
    sample.lines().take(60).any(|line| {
        let t = line.trim_start();
        t.starts_with("pub(crate) ")
            || t.starts_with("pub(super) ")
            || t.starts_with("#[derive(")
            || t.starts_with("#![")
    })
}

/// Queries the embedded classifier and returns a language only when the top supported
/// prediction is confident and clearly ahead of the runner-up.
fn detect_with_model(text: &str) -> Option<Language> {
    let detection = betlang::detect(text);
    let mut supported = detection
        .top_languages()
        .filter_map(|(prob, lang)| map_model_language(lang).map(|lang| (lang, prob)));
    let (best, prob) = supported.next()?;
    if prob < MODEL_MIN_CONFIDENCE {
        return None;
    }
    if let Some((_, second)) = supported.next()
        && second >= prob * 0.8
    {
        return None;
    }
    Some(best)
}

/// Maps a label from the embedded Magika student model to a supported [`Language`].
fn map_model_language(lang: betlang::Language) -> Option<Language> {
    Some(match lang {
        betlang::Language::Rust => Language::Rust,
        betlang::Language::Python => Language::Python,
        betlang::Language::JavaScript => Language::JavaScript,
        betlang::Language::TypeScript => Language::TypeScript,
        betlang::Language::Go => Language::Go,
        betlang::Language::C => Language::C,
        betlang::Language::Cpp => Language::Cpp,
        betlang::Language::Cs => Language::CSharp,
        betlang::Language::Java => Language::Java,
        betlang::Language::Kotlin => Language::Kotlin,
        betlang::Language::Swift => Language::Swift,
        betlang::Language::Ruby => Language::Ruby,
        betlang::Language::Php => Language::Php,
        betlang::Language::Shell => Language::Shell,
        betlang::Language::Sql => Language::Sql,
        betlang::Language::Lua => Language::Lua,
        betlang::Language::Haskell => Language::Haskell,
        betlang::Language::Json => Language::Json,
        betlang::Language::Yaml => Language::Yaml,
        betlang::Language::Toml => Language::Toml,
        betlang::Language::Html => Language::Html,
        betlang::Language::Css => Language::Css,
        betlang::Language::Markdown => Language::Markdown,
        _ => return None,
    })
}

/// Weighted keyword heuristic fallback used when the ML classifier is not confident.
fn detect_by_heuristics(trimmed: &str) -> Option<Language> {
    let sample = truncate_utf8(trimmed, HEURISTIC_MAX_BYTES);
    let first_nonempty = sample.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut best: Option<(Language, i32)> = None;
    let mut second_score = 0;

    for &lang in &Language::ALL {
        if lang == Language::Markdown {
            continue;
        }
        let score = score_lang(lang, sample, first_nonempty);
        if score <= 0 {
            continue;
        }
        match best {
            Some((_, best_score)) if score > best_score => {
                second_score = best_score;
                best = Some((lang, score));
            }
            Some((_, _)) if score > second_score => {
                second_score = score;
            }
            None => {
                best = Some((lang, score));
            }
            _ => {}
        }
    }

    let (best_lang, best_score) = best?;
    if best_score < 4 || second_score == best_score {
        return None;
    }
    Some(best_lang)
}

fn detect_shebang(text: &str) -> Option<Language> {
    let first = text.lines().next()?.trim();
    if !first.starts_with("#!") {
        return None;
    }
    let lower = first.to_ascii_lowercase();
    if lower.contains("python") {
        return Some(Language::Python);
    }
    if lower.contains("node") || lower.contains("deno") || lower.contains("bun") {
        return Some(Language::JavaScript);
    }
    if lower.contains("bash")
        || lower.contains("/sh")
        || lower.contains(" zsh")
        || lower.contains("fish")
    {
        return Some(Language::Shell);
    }
    if lower.contains("ruby") {
        return Some(Language::Ruby);
    }
    if lower.contains("perl") {
        return None;
    }
    if lower.contains("php") {
        return Some(Language::Php);
    }
    if lower.contains("lua") {
        return Some(Language::Lua);
    }
    if lower.contains("runhaskell") || lower.contains("runghc") {
        return Some(Language::Haskell);
    }
    None
}

fn score_lang(lang: Language, text: &str, first_nonempty: &str) -> i32 {
    let mut score = 0;

    match lang {
        Language::Rust => {
            score += count(
                text,
                &[
                    ("fn ", 4),
                    ("let mut ", 3),
                    ("impl ", 4),
                    ("use std::", 5),
                    ("println!", 4),
                    ("-> ", 2),
                    ("#[derive", 4),
                    ("pub fn ", 4),
                    ("match ", 1),
                    ("Some(", 1),
                    ("Ok(", 1),
                    ("&mut ", 3),
                    ("Result<", 2),
                    ("Option<", 2),
                    ("String::", 2),
                    ("vec![", 3),
                ],
            );
        }
        Language::Python => {
            score += count(
                text,
                &[
                    ("def ", 4),
                    ("elif ", 5),
                    ("self.", 3),
                    ("print(", 3),
                    ("__init__", 5),
                    ("lambda ", 3),
                    ("None", 2),
                    ("from ", 1),
                    ("return ", 1),
                    ("async def ", 5),
                    ("yield ", 3),
                    ("True", 1),
                    ("False", 1),
                ],
            );
            // Python blocks end their headers with a colon.
            if first_nonempty.trim_start().starts_with("def ")
                || first_nonempty.trim_start().starts_with("class ")
            {
                score += 2;
            }
            if first_nonempty.trim_end().ends_with(':') {
                score += 2;
            }
            // Indented `:` lines are a strong Python signal.
            let colon_lines = text
                .lines()
                .filter(|l| {
                    let t = l.trim_end();
                    t.ends_with(':')
                        && (t.starts_with("def ")
                            || t.starts_with("class ")
                            || t.starts_with("if ")
                            || t.starts_with("for ")
                            || t.starts_with("while ")
                            || t.starts_with("elif ")
                            || t.starts_with("else")
                            || t.starts_with("try")
                            || t.starts_with("except"))
                })
                .count();
            score += (colon_lines.min(4) as i32) * 2;
        }
        Language::JavaScript | Language::TypeScript => {
            let js_score = count(
                text,
                &[
                    ("function ", 4),
                    ("const ", 3),
                    ("let ", 2),
                    ("=>", 3),
                    ("console.log", 5),
                    ("require(", 4),
                    ("module.exports", 5),
                    ("export default", 3),
                    ("=== ", 2),
                    ("undefined", 2),
                    ("document.", 3),
                    ("window.", 2),
                    ("addEventListener", 4),
                    ("async ", 1),
                    ("await ", 2),
                    ("Promise", 1),
                ],
            );
            if lang == Language::TypeScript {
                let ts_score = count(
                    text,
                    &[
                        ("interface ", 5),
                        (": string", 3),
                        (": number", 3),
                        (": boolean", 3),
                        (": void", 3),
                        ("type ", 3),
                        ("enum ", 4),
                        ("implements ", 4),
                        ("readonly ", 4),
                        (" as ", 1),
                        ("private ", 2),
                        ("public ", 2),
                        (": Array<", 4),
                        (": Promise<", 4),
                        (": Record<", 4),
                    ],
                );
                score += js_score.min(8) + ts_score;
            } else {
                // Plain JS loses points when TS-only keywords are present.
                let ts_score = count(
                    text,
                    &[
                        ("interface ", 5),
                        (": string", 3),
                        (": number", 3),
                        (": boolean", 3),
                        (": void", 3),
                        ("enum ", 4),
                        ("implements ", 4),
                        ("readonly ", 4),
                    ],
                );
                score += (js_score - ts_score).max(0);
            }
        }
        Language::Go => {
            score += count(
                text,
                &[
                    ("package main", 6),
                    ("func ", 5),
                    (" := ", 5),
                    (":= ", 4),
                    ("fmt.", 4),
                    ("import (", 5),
                    ("go func", 4),
                    ("defer ", 3),
                    ("chan ", 3),
                    ("var ", 1),
                    ("range ", 2),
                    ("nil", 2),
                    ("make(", 2),
                    ("map[", 3),
                    ("struct {", 2),
                ],
            );
        }
        Language::C => {
            score += count(
                text,
                &[
                    ("#include <", 6),
                    ("#include \"", 5),
                    ("int main(", 6),
                    ("printf(", 4),
                    ("malloc(", 3),
                    ("sizeof(", 2),
                    ("struct ", 2),
                    ("return 0;", 3),
                    ("->", 1),
                    ("NULL", 1),
                ],
            );
            if text.contains("std::") || text.contains("template<") || text.contains("namespace ") {
                score -= 4;
            }
        }
        Language::Cpp => {
            score += count(
                text,
                &[
                    ("#include <", 5),
                    ("#include \"", 4),
                    ("std::", 6),
                    ("template<", 5),
                    ("class ", 2),
                    ("public:", 4),
                    ("private:", 4),
                    ("cout", 3),
                    ("nullptr", 2),
                    ("int main(", 4),
                    ("auto ", 1),
                    ("constexpr", 2),
                    ("virtual ", 2),
                ],
            );
        }
        Language::CSharp => {
            score += count(
                text,
                &[
                    ("using System", 6),
                    ("Console.WriteLine", 6),
                    ("namespace ", 4),
                    ("public class", 2),
                    ("static void Main", 5),
                    ("get;", 4),
                    ("set;", 4),
                    ("async Task", 5),
                    ("var ", 1),
                    ("string[]", 2),
                    ("override ", 2),
                ],
            );
        }
        Language::Java => {
            score += count(
                text,
                &[
                    ("public static void main", 7),
                    ("System.out.println", 6),
                    ("import java.", 6),
                    ("public class", 4),
                    ("private int", 3),
                    ("extends ", 3),
                    ("implements ", 3),
                    ("@Override", 5),
                    ("new String", 2),
                    ("throws ", 2),
                ],
            );
        }
        Language::Kotlin => {
            score += count(
                text,
                &[
                    ("fun main", 6),
                    ("fun ", 5),
                    ("val ", 4),
                    ("var ", 2),
                    ("println(", 3),
                    (": Int", 4),
                    (": String", 4),
                    ("when (", 4),
                    ("data class", 6),
                    ("import kotlin", 6),
                    ("listOf(", 4),
                    ("?.", 2),
                    ("!!", 1),
                ],
            );
        }
        Language::Swift => {
            score += count(
                text,
                &[
                    ("import SwiftUI", 7),
                    ("import Foundation", 6),
                    ("func ", 5),
                    ("let ", 3),
                    ("var ", 2),
                    ("guard let", 5),
                    ("guard ", 3),
                    ("if let", 4),
                    ("struct ", 2),
                    ("var body: some View", 7),
                    ("@State", 5),
                    ("print(", 2),
                    ("-> ", 1),
                ],
            );
        }
        Language::Ruby => {
            score += count(
                text,
                &[
                    ("def ", 4),
                    ("end", 2),
                    ("puts ", 4),
                    ("require '", 5),
                    ("require \"", 5),
                    ("class ", 1),
                    ("attr_accessor", 5),
                    ("do |", 4),
                    ("unless ", 3),
                    ("elsif ", 4),
                    (".each", 3),
                    ("nil", 2),
                ],
            );
            if text.contains("end\n") || text.lines().any(|l| l.trim() == "end") {
                score += 3;
            }
            // Ruby has `def ...` without trailing colon.
            let def_colon = text.lines().any(|l| {
                let t = l.trim_start();
                t.starts_with("def ") && t.trim_end().ends_with(':')
            });
            if def_colon {
                score -= 3;
            }
        }
        Language::Php => {
            score += count(
                text,
                &[
                    ("<?php", 10),
                    ("$this->", 5),
                    ("function ", 2),
                    ("echo ", 3),
                    ("=>", 1),
                    ("array(", 3),
                    ("namespace ", 2),
                    ("use ", 1),
                    ("new ", 1),
                ],
            );
            if text.contains("<?php") {
                score += 10;
            }
        }
        Language::Shell => {
            score += count(
                text,
                &[
                    ("#!/bin/bash", 10),
                    ("#!/bin/sh", 10),
                    ("#!/usr/bin/env bash", 10),
                    ("echo ", 3),
                    ("fi", 2),
                    ("done", 2),
                    ("export ", 2),
                    ("sudo ", 2),
                    ("$(", 3),
                    ("${", 2),
                    ("then", 1),
                    ("if [", 4),
                    ("chmod ", 3),
                    ("curl ", 2),
                    ("${1:-", 4),
                ],
            );
            let shell_ctrl = text
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    t == "fi"
                        || t == "done"
                        || t == "esac"
                        || t.starts_with("if [")
                        || t.starts_with("for ")
                        || t.starts_with("while ")
                })
                .count();
            score += (shell_ctrl.min(4) as i32) * 2;
        }
        Language::Sql => {
            // Only score uppercase-formatted SQL so prose doesn't match; check this once before
            // allocating an uppercased copy.
            let has_upper_header = text.lines().take(40).any(|l| {
                let t = l.trim_start();
                t.chars().take(8).any(|c| c.is_ascii_uppercase())
            });
            if has_upper_header {
                let upper = text.to_ascii_uppercase();
                score += count(
                    &upper,
                    &[
                        ("SELECT ", 4),
                        (" FROM ", 4),
                        ("INSERT INTO", 5),
                        ("UPDATE ", 3),
                        ("DELETE FROM", 4),
                        ("CREATE TABLE", 5),
                        ("WHERE ", 3),
                        ("JOIN ", 3),
                        ("GROUP BY", 4),
                        ("ORDER BY", 4),
                        ("VALUES (", 4),
                        ("PRIMARY KEY", 4),
                        ("ALTER TABLE", 4),
                        ("DROP TABLE", 4),
                    ],
                );
            }
            if text.contains('；') || text.trim_end().ends_with(';') {
                score += 1;
            }
        }
        Language::Lua => {
            score += count(
                text,
                &[
                    ("local ", 5),
                    ("function ", 3),
                    ("end", 2),
                    ("then", 2),
                    ("elseif ", 4),
                    ("require(", 3),
                    ("nil", 2),
                    ("..", 1),
                    ("--[[", 5),
                ],
            );
            if text.contains("function ") && text.contains("end") {
                score += 3;
            }
        }
        Language::Haskell => {
            score += count(
                text,
                &[
                    ("module ", 4),
                    ("where", 3),
                    ("data ", 4),
                    ("type ", 2),
                    ("instance ", 5),
                    ("->", 3),
                    ("<-", 4),
                    ("::", 4),
                    ("import qualified", 6),
                    ("putStrLn", 4),
                    ("otherwise", 4),
                    ("deriving", 4),
                    ("case ", 2),
                ],
            );
        }
        Language::Json => {
            // JSON is handled by strict parsing above; only count near-misses here.
            let _ = text;
        }
        Language::Yaml => {
            let mut pair_lines = 0;
            for line in text.lines().take(200) {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
                    continue;
                }
                if let Some(pos) = t.find(':') {
                    let key = &t[..pos];
                    if !key.is_empty()
                        && key.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')
                        })
                    {
                        pair_lines += 1;
                    }
                }
            }
            if pair_lines >= 2 && !text.contains('{') && !text.contains(';') {
                score += 3 + pair_lines.min(6);
            }
            if text.trim_start().starts_with("---") {
                score += 4;
            }
        }
        Language::Toml => {
            let mut has_section = false;
            let mut has_assign = false;
            for line in text.lines() {
                let t = line.trim();
                if !has_section && t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
                    has_section = true;
                }
                if !has_assign
                    && ((!t.starts_with('#') && t.contains('=') && !t.contains(':'))
                        || t.contains(" = "))
                {
                    has_assign = true;
                }
                if has_section && has_assign {
                    break;
                }
            }
            if has_section {
                score += 5;
            }
            if has_section && has_assign {
                score += 4;
            }
            score += count(text, &[("[package]", 6), ("[dependencies]", 6), ("[[", 2)]);
        }
        Language::Html => {
            score += count(
                text,
                &[
                    ("<!DOCTYPE", 8),
                    ("<html", 8),
                    ("</", 2),
                    ("<div", 4),
                    ("<script", 4),
                    ("<head", 4),
                    ("<body", 4),
                    ("class=\"", 3),
                    ("<span", 3),
                    ("<meta", 4),
                    ("<link", 3),
                    ("<a href", 4),
                    ("</html>", 8),
                ],
            );
        }
        Language::Css => {
            score += count(
                text,
                &[
                    ("{", 1),
                    ("}", 1),
                    ("color:", 3),
                    ("background", 3),
                    ("margin:", 3),
                    ("padding:", 3),
                    ("display:", 3),
                    ("font-size:", 4),
                    ("@media", 5),
                    ("px;", 2),
                    ("flex", 2),
                    ("grid", 2),
                    ("!important", 5),
                ],
            );
            if text.contains('{') && text.contains(':') && text.contains(';') {
                score += 2;
            }
        }
        Language::Markdown | Language::PlainText => {}
    }
    score
}

fn count(text: &str, weighted: &[(&str, i32)]) -> i32 {
    let mut total = 0;
    for &(pattern, weight) in weighted {
        if text.contains(pattern) {
            total += weight;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_languages() {
        let rust = "fn main() {\n    let mut v = Vec::new();\n    println!(\"hi\");\n}\n";
        assert_eq!(detect(rust), Some(Language::Rust));

        let py = "import os\n\ndef main():\n    print('hi')\n\nif __name__ == '__main__':\n    main()\n";
        assert_eq!(detect(py), Some(Language::Python));

        let ts = "interface User {\n  id: number;\n  name: string;\n}\n\nexport function greet(user: User): string {\n  return user.name;\n}\n";
        assert_eq!(detect(ts), Some(Language::TypeScript));

        let go = "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Println(\"hi\")\n}\n";
        assert_eq!(detect(go), Some(Language::Go));

        let json = "{\n  \"name\": \"seepui\",\n  \"version\": 1\n}";
        assert_eq!(detect(json), Some(Language::Json));

        let sh = "#!/bin/bash\nset -e\necho \"hello\"\n";
        assert_eq!(detect(sh), Some(Language::Shell));

        let sql = "SELECT id, name\nFROM users\nWHERE active = 1\nORDER BY name;\n";
        assert_eq!(detect(sql), Some(Language::Sql));
    }

    #[test]
    fn ambiguous_or_plain_text_returns_none() {
        assert_eq!(detect(""), None);
        assert_eq!(detect("hello world, just some prose here"), None);
        assert_eq!(detect("1\n2\n3"), None);
        // Bare JSON primitive literals should not be misclassified as JSON documents.
        assert_eq!(detect("42"), None);
        assert_eq!(detect("true"), None);
        assert_eq!(detect("\"hello\""), None);
    }

    #[test]
    fn model_maps_supported_languages() {
        assert_eq!(detect("using System;\nclass Program { static void Main() { Console.WriteLine(\"hi\"); } }\n"), Some(Language::CSharp));
        assert_eq!(detect("interface User {\n  id: number;\n}\n"), Some(Language::TypeScript));
        assert_eq!(detect("name: seepui\nversion: 1\n"), Some(Language::Yaml));
        assert_eq!(detect("[package]\nname = \"seepui\"\n"), Some(Language::Toml));
    }

    #[test]
    fn rust_file_with_foreign_keyword_tables_is_detected_as_rust() {
        let sample = include_str!("keywords.rs");
        assert_eq!(detect(sample), Some(Language::Rust));
    }

    #[test]
    fn language_metadata_round_trips() {
        for lang in Language::ALL {
            assert_eq!(Language::parse_id(lang.id()), Some(lang));
            assert!(!lang.display_name().is_empty());
            assert!(!lang.extension().is_empty());
            assert!(!lang.default_filename().is_empty());
        }
        assert_eq!(Language::parse_id("plaintext"), Some(Language::PlainText));
    }
}

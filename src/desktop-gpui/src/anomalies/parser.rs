//! Port of `anomalies/parser.ts`. Strings are handled as `char` vectors so that
//! indices line up between a text and its quote-stripped copy, as in the TS.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InferredType {
    Boolean,
    Number,
    Character,
    String,
    Unknown,
}

impl InferredType {
    pub fn as_str(self) -> &'static str {
        match self {
            InferredType::Boolean => "boolean",
            InferredType::Number => "number",
            InferredType::Character => "character",
            InferredType::String => "string",
            InferredType::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedAssignment {
    pub is_assignment: bool,
    pub valid: bool,
    pub lhs: Option<String>,
    pub rhs: Option<String>,
    pub operator: Option<String>,
    pub identifiers: Vec<String>,
    pub inferred_type: InferredType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedComparison {
    pub left: String,
    pub operator: String,
    pub right: String,
    pub right_type: InferredType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedCondition {
    pub valid: bool,
    pub is_else: bool,
    pub uses_double_equals: bool,
    pub identifiers: Vec<String>,
    pub comparisons: Vec<ParsedComparison>,
}

const KEYWORDS: [&str; 18] = [
    "ET", "OU", "NON", "SINON", "TRUE", "FALSE", "VRAI", "FAUX", "POUR", "ALLANT", "DE", "A", "À", "PAR", "PAS",
    "CROISSANT", "DECROISSANT", "DÉCROISSANT",
];

static IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}_][\p{L}\p{N}_]*(?:[ \t]+[\p{L}_][\p{L}\p{N}_]*)*$").unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}_][\p{L}\p{N}_]*").unwrap());
static BOOLEAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:true|false|vrai|faux)$").unwrap());
pub(crate) static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[+-]?(?:[0-9]+(?:[.,][0-9]+)?|[.,][0-9]+)$").unwrap());
static CHARACTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^'(?:[^'\\\n]|\\.)'$").unwrap());
static STRING_DQ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^"(?:[^"\\\n]|\\.)*"$"#).unwrap());
static STRING_SQ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^'(?:[^'\\\n]|\\.){2,}'$").unwrap());
static INVALID_LOGICAL_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:(?-u:\b)(?:ET|OU)(?-u:\b)|&&|\|\|)\s*$").unwrap());
static INVALID_LOGICAL_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(?:(?-u:\b)(?:ET|OU)(?-u:\b)|&&|\|\|)").unwrap());

const COMPARATORS: [&str; 11] = ["==", "!=", "<>", "<=", ">=", "≠", "≤", "≥", "=", "<", ">"];

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn string(c: &[char]) -> String {
    c.iter().collect()
}

fn starts_with(hay: &[char], at: usize, needle: &str) -> bool {
    let n: Vec<char> = needle.chars().collect();
    at + n.len() <= hay.len() && hay[at..at + n.len()] == n[..]
}

fn index_of(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from.min(hay.len()));
    }
    if needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == needle[..])
}

/// JS `lastIndexOf(search, from)`.
fn last_index_of(hay: &[char], needle: &str, from: usize) -> isize {
    let n: Vec<char> = needle.chars().collect();
    if n.len() > hay.len() {
        return -1;
    }
    let start = from.min(hay.len() - n.len());
    (0..=start).rev().find(|&i| hay[i..i + n.len()] == n[..]).map_or(-1, |i| i as isize)
}

fn upper(c: &[char]) -> Vec<char> {
    c.iter().map(|ch| ch.to_uppercase().next().unwrap_or(*ch)).collect()
}

fn lower(c: &[char]) -> Vec<char> {
    c.iter().map(|ch| ch.to_lowercase().next().unwrap_or(*ch)).collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric() || c == '_'
}

fn is_single_quote_delimiter(v: &[char], i: usize) -> bool {
    let prev = if i > 0 { v.get(i - 1) } else { None };
    let next = v.get(i + 1);
    !(matches!(prev, Some(p) if p.is_alphabetic()) && matches!(next, Some(n) if n.is_alphabetic()))
}

/// Replace quoted text (and escapes inside quotes) with spaces.
pub fn strip_quoted_text(value: &str) -> String {
    string(&strip_chars(&chars(value)))
}

fn strip_chars(v: &[char]) -> Vec<char> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut out = Vec::with_capacity(v.len());
    for (i, &c) in v.iter().enumerate() {
        if escaped {
            out.push(if quote.is_some() { ' ' } else { c });
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            out.push(if quote.is_some() { ' ' } else { c });
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            out.push(' ');
            continue;
        }
        if c == '"' || (c == '\'' && is_single_quote_delimiter(v, i)) {
            quote = Some(c);
            out.push(' ');
            continue;
        }
        out.push(c);
    }
    out
}

pub fn extract_identifiers(value: &str, known: &[String]) -> Vec<String> {
    let stripped = strip_chars(&chars(value));
    let stripped_lower = lower(&stripped);
    let mut found: Vec<String> = Vec::new();
    let mut occupied = vec![false; stripped.len()];
    let mut symbols: Vec<&String> = known.iter().filter(|s| !s.is_empty()).collect();
    symbols.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    for symbol in symbols {
        let sym = chars(symbol);
        let sym_lower = lower(&sym);
        let mut cursor = 0;
        while cursor < stripped.len() {
            let Some(index) = index_of(&stripped_lower, &sym_lower, cursor) else { break };
            let before = if index > 0 { stripped.get(index - 1) } else { None };
            let after = stripped.get(index + sym.len());
            let bounded = before.is_none_or(|c| !is_word_char(*c)) && after.is_none_or(|c| !is_word_char(*c));
            if bounded && !occupied[index..(index + sym.len()).min(occupied.len())].iter().any(|o| *o) {
                found.push(symbol.trim().to_owned());
                for o in occupied.iter_mut().skip(index).take(sym.len()) {
                    *o = true;
                }
            }
            cursor = index + sym.len().max(1);
        }
    }
    let remaining: String = stripped.iter().enumerate().map(|(i, c)| if occupied[i] { ' ' } else { *c }).collect();
    for m in WORD.find_iter(&remaining) {
        let word = m.as_str();
        if !KEYWORDS.contains(&word.to_uppercase().as_str()) {
            found.push(word.to_owned());
        }
    }
    let mut seen = HashSet::new();
    found
        .into_iter()
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty() && seen.insert(n.clone()))
        .collect()
}

pub fn infer_literal_type(value: Option<&str>) -> InferredType {
    let Some(value) = value else { return InferredType::Unknown };
    if value.is_empty() {
        return InferredType::Unknown;
    }
    let text = value.trim();
    if BOOLEAN.is_match(text) {
        InferredType::Boolean
    } else if NUMBER.is_match(text) {
        InferredType::Number
    } else if CHARACTER.is_match(text) {
        InferredType::Character
    } else if STRING_DQ.is_match(text) || STRING_SQ.is_match(text) {
        InferredType::String
    } else {
        InferredType::Unknown
    }
}

fn find_top_level_operator(v: &[char], operators: &[&str]) -> Option<(String, usize)> {
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    for i in 0..v.len() {
        let c = v[i];
        if let Some(q) = quote {
            if c == q && (i == 0 || v[i - 1] != '\\') {
                quote = None;
            }
            continue;
        }
        if c == '"' || (c == '\'' && is_single_quote_delimiter(v, i)) {
            quote = Some(c);
            continue;
        }
        if c == '(' {
            depth += 1;
            continue;
        }
        if c == ')' {
            depth -= 1;
            continue;
        }
        if depth != 0 {
            continue;
        }
        if let Some(op) = operators.iter().find(|op| starts_with(v, i, op)) {
            return Some(((*op).to_owned(), i));
        }
    }
    None
}

pub fn parse_assignment(value: &str, known: &[String]) -> ParsedAssignment {
    let text = chars(value.trim());
    let Some((operator, index)) = find_top_level_operator(&text, &["←", "<-", "->", "==", "="]) else {
        return ParsedAssignment {
            is_assignment: false,
            valid: true,
            lhs: None,
            rhs: None,
            operator: None,
            identifiers: Vec::new(),
            inferred_type: InferredType::Unknown,
        };
    };
    let lhs = string(&text[..index]).trim().to_owned();
    let rhs = string(&text[index + operator.chars().count()..]).trim().to_owned();
    let shaped = IDENTIFIER.is_match(&lhs) && !rhs.is_empty() && operator != "==";
    let identifiers = extract_identifiers(&rhs, known);
    let inferred_type = infer_literal_type(Some(&rhs));
    if !shaped {
        return ParsedAssignment {
            is_assignment: operator != "==",
            valid: false,
            lhs: (!lhs.is_empty()).then_some(lhs),
            rhs: (!rhs.is_empty()).then_some(rhs),
            operator: Some(operator),
            identifiers,
            inferred_type,
        };
    }
    ParsedAssignment {
        is_assignment: true,
        valid: operator == "←" || operator == "<-",
        lhs: Some(lhs),
        rhs: Some(rhs),
        operator: Some(operator),
        identifiers,
        inferred_type,
    }
}

/// `replace(/^[\s(]+|[\s)]+$/g, "")` then trim.
fn trim_operand(s: &str) -> String {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '(')
        .trim_end_matches(|c: char| c.is_whitespace() || c == ')')
        .trim()
        .to_owned()
}

fn comparator_matches(stripped: &[char]) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < stripped.len() {
        if let Some(op) = COMPARATORS.iter().find(|op| starts_with(stripped, i, op)) {
            out.push((i, *op));
            i += op.chars().count();
        } else {
            i += 1;
        }
    }
    out
}

pub fn parse_condition(value: &str, known: &[String]) -> ParsedCondition {
    let text_str = value.trim();
    if text_str.to_lowercase() == "sinon" {
        return ParsedCondition {
            valid: true,
            is_else: true,
            uses_double_equals: false,
            identifiers: Vec::new(),
            comparisons: Vec::new(),
        };
    }
    if text_str.is_empty() {
        return ParsedCondition {
            valid: false,
            is_else: false,
            uses_double_equals: false,
            identifiers: Vec::new(),
            comparisons: Vec::new(),
        };
    }
    let text = chars(text_str);
    let stripped = strip_chars(&text);
    let stripped_str = string(&stripped);
    let balanced = has_balanced_parentheses(&stripped);
    let uses_double_equals = stripped_str.contains("==");
    let invalid_logical = INVALID_LOGICAL_END.is_match(&stripped_str) || INVALID_LOGICAL_START.is_match(&stripped_str);
    let up = upper(&stripped);
    let matches = comparator_matches(&stripped);
    let mut comparisons = Vec::new();
    for &(index, op) in &matches {
        let left_start = [
            last_index_of(&stripped, "&&", index),
            last_index_of(&stripped, "||", index),
            last_index_of(&up, " ET ", index),
            last_index_of(&up, " OU ", index),
        ]
        .into_iter()
        .max()
        .unwrap()
            + 1;
        let end = index + op.chars().count();
        let right_end = [
            index_of(&stripped, &chars("&&"), end),
            index_of(&stripped, &chars("||"), end),
            index_of(&up, &chars(" ET "), end),
            index_of(&up, &chars(" OU "), end),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(stripped.len());
        let left_start = (left_start as usize).min(index);
        let left = trim_operand(&string(&stripped[left_start..index]));
        let right = trim_operand(&string(&text[end.min(right_end)..right_end]));
        if !left.is_empty() && !right.is_empty() {
            let right_type = infer_literal_type(Some(&right));
            comparisons.push(ParsedComparison { left, operator: op.to_owned(), right, right_type });
        }
    }
    let valid = balanced && !invalid_logical && !uses_double_equals && (matches.is_empty() || comparisons.len() == matches.len());
    ParsedCondition { valid, is_else: false, uses_double_equals, identifiers: extract_identifiers(text_str, known), comparisons }
}

pub fn normalize_assignment(value: &str) -> String {
    let v = chars(value);
    let Some((op, index)) = find_top_level_operator(&v, &["->", "="]) else { return value.to_owned() };
    format!(
        "{} ← {}",
        string(&v[..index]).trim(),
        string(&v[index + op.chars().count()..]).trim()
    )
}

pub fn normalize_comparison(value: &str) -> String {
    let v = chars(value);
    let mut quote: Option<char> = None;
    let mut out = String::new();
    let mut i = 0;
    while i < v.len() {
        let c = v[i];
        if let Some(q) = quote {
            out.push(c);
            if c == q && (i == 0 || v[i - 1] != '\\') {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || (c == '\'' && is_single_quote_delimiter(&v, i)) {
            quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if starts_with(&v, i, "==") {
            out.push('=');
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

pub fn types_compatible(left: InferredType, right: InferredType) -> bool {
    use InferredType::*;
    left == Unknown
        || right == Unknown
        || left == right
        || (matches!(left, Character | String) && matches!(right, Character | String))
}

pub fn dictionary_type_to_inferred(value: Option<&str>) -> InferredType {
    let Some(v) = value.filter(|v| !v.is_empty()) else { return InferredType::Unknown };
    let n = v.to_lowercase();
    if n.contains("bool") {
        InferredType::Boolean
    } else if n.contains("caractère") && !n.contains("chaine") {
        InferredType::Character
    } else if n.contains("chaine") || n.contains("chaîne") {
        InferredType::String
    } else if n.contains("entier") || n.contains("décimal") || n.contains("nombre") {
        InferredType::Number
    } else {
        InferredType::Unknown
    }
}

fn has_balanced_parentheses(v: &[char]) -> bool {
    let mut depth = 0;
    for &c in v {
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth -= 1;
            if depth < 0 {
                return false;
            }
        }
    }
    depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignments() {
        let p = parse_assignment("x ← y + 1", &[]);
        assert!(p.is_assignment && p.valid);
        assert_eq!(p.identifiers, vec!["y"]);
        let p = parse_assignment("x = 3", &[]);
        assert!(p.is_assignment && !p.valid);
        assert_eq!(p.inferred_type, InferredType::Number);
        assert_eq!(normalize_assignment("x = 3"), "x ← 3");
        assert!(!parse_assignment("Calculer la somme", &[]).is_assignment);
    }

    #[test]
    fn conditions() {
        let c = parse_condition("a = 1", &[]);
        assert!(c.valid);
        assert_eq!(c.comparisons[0].left, "a");
        assert_eq!(c.comparisons[0].right_type, InferredType::Number);
        let c = parse_condition("a == 1", &[]);
        assert!(!c.valid && c.uses_double_equals);
        assert_eq!(normalize_comparison("a == 'x=='"), "a = 'x=='");
        assert!(!parse_condition("a = 1 ET", &[]).valid);
        assert!(parse_condition("Sinon", &[]).is_else);
        let c = parse_condition("a = 1 ET b = \"x\"", &[]);
        assert_eq!(c.comparisons.len(), 2);
        assert_eq!(c.comparisons[1].left, "ET b");
    }

    #[test]
    fn identifiers() {
        let ids = extract_identifiers("somme totale + x * 'c'", &["somme totale".into()]);
        assert_eq!(ids, vec!["somme totale", "x"]);
        assert_eq!(extract_identifiers("c ET NON b", &[]), vec!["c", "b"]);
        // "A" is a keyword ("allant de … à"), as in the web editor.
        assert_eq!(extract_identifiers("a", &[]), Vec::<String>::new());
    }
}

//! Automatic label rewrites applied when a field loses focus (`Probleme` and
//! `Condition` focusout handlers).

use std::sync::LazyLock;

use regex::Regex;

static COMPOUND: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"((?-u:\w)+)\s*\+=\s*((?-u:\w)+)", "+"),
        (r"((?-u:\w)+)\s*-=\s*((?-u:\w)+)", "-"),
        (r"((?-u:\w)+)\s*\*=\s*((?-u:\w)+)", "*"),
        (r"((?-u:\w)+)/=\s*((?-u:\w)+)", "/"),
    ]
    .into_iter()
    .map(|(re, op)| (Regex::new(re).unwrap(), op))
    .collect()
});
static INCREMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"((?-u:\w)+)\+\+").unwrap());
static DECREMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"((?-u:\w)+)--").unwrap());

/// JS `String.replace(string, string)`: first occurrence only, replacement literal
/// except for `$` patterns, which never appear in our generated replacements.
fn replace_first(text: &str, needle: &str, with: &str) -> String {
    text.replacen(needle, with, 1)
}

/// Problem label rewrites: `<-` → `←`, compound assignments, `++` and `--`. Each
/// rule fires at most once, as in the web editor.
pub fn problem_label(label: &str) -> String {
    let mut text = replace_first(label, "<-", "←");
    for (re, op) in COMPOUND.iter() {
        if let Some(caps) = re.captures(&text) {
            let (whole, a, b) = (caps[0].to_owned(), caps[1].to_owned(), caps[2].to_owned());
            text = replace_first(&text, &whole, &format!("{a} ← {a} {op} {b}"));
        }
    }
    for (re, suffix) in [(&*INCREMENT, "+ 1"), (&*DECREMENT, "- 1")] {
        if let Some(caps) = re.captures(&text) {
            let (whole, a) = (caps[0].to_owned(), caps[1].to_owned());
            text = replace_first(&text, &whole, &format!("{a} ← {a} {suffix}"));
        }
    }
    text
}

/// `Si` condition rewrites: every `&&` → `ET`, every `||` → `OU`.
pub fn si_condition(label: &str) -> String {
    label.replace("&&", "ET").replace("||", "OU")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problem_rewrites() {
        assert_eq!(problem_label("x <- 2"), "x ← 2");
        assert_eq!(problem_label("i++"), "i ← i + 1");
        assert_eq!(problem_label("n--"), "n ← n - 1");
        assert_eq!(problem_label("s += x"), "s ← s + x");
        assert_eq!(problem_label("s/=2"), "s ← s / 2");
        assert_eq!(problem_label("a*=b, c*=d"), "a ← a * b, c*=d");
        assert_eq!(problem_label("été++"), "été++".replace("t++", "t ← t + 1"));
    }

    #[test]
    fn condition_rewrites() {
        assert_eq!(si_condition("a && b || c && d"), "a ET b OU c ET d");
    }
}

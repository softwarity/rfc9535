//! I-Regexp (RFC 9485), the patterns of `match` and `search`: checked
//! against its grammar and translated into the syntax of the `regex` crate.
//!
//! The translation follows RFC 9485 §5.3: `.` outside a class becomes
//! `[^\n\r]`; every literal character is written as `\x{..}`, so that no
//! character means more in `regex` than in I-Regexp (`^`, `$`, and in
//! classes `&&`, `--`, `~~`, `[`); `match` anchors the whole pattern.
//!
//! The translator is iterative: a pattern from a document cannot exhaust
//! the stack however its parentheses nest.

use core::fmt::Write as _;

use regex::{Regex, RegexBuilder};

/// The largest cache of the lazy DFA of one regular expression, in bytes:
/// `regex` keeps one per regular expression and per thread that uses it, and
/// a pattern such as `[ab]*a[ab]{20}c` fills any cache. Beyond it, `regex`
/// falls back to its other engines, slower but in bounded memory.
const DFA_CACHE: usize = 64 * 1024;
/// The deepest nesting of groups and repetitions: `regex`'s own default,
/// set here so that it does not change with it. Its compiler recurses on
/// nesting.
pub(crate) const NEST_LIMIT: u32 = 250;

/// The regular expression of an I-Regexp: anchored at both ends for
/// `match`, unanchored for `search`. `None` if `pattern` is not a valid
/// I-Regexp, if its program would be larger than `size_limit` bytes, or if
/// it nests deeper than [`NEST_LIMIT`].
pub(crate) fn compile(pattern: &str, whole: bool, size_limit: usize) -> Option<Regex> {
    let translated = translate(pattern)?;
    let re = if whole {
        format!(r"\A(?:{translated})\z")
    } else {
        translated
    };
    RegexBuilder::new(&re)
        .size_limit(size_limit)
        .dfa_size_limit(size_limit.min(DFA_CACHE))
        .nest_limit(NEST_LIMIT)
        .build()
        .ok()
}

/// The pattern in `regex` syntax, `None` if it is not an I-Regexp.
fn translate(pattern: &str) -> Option<String> {
    let mut out = String::with_capacity(pattern.len() * 2);
    let mut chars = pattern.chars().peekable();
    let mut depth = 0_usize;
    // Whether the previous piece is an atom that a quantifier may follow.
    let mut quantifiable = false;
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                depth += 1;
                out.push_str("(?:");
                quantifiable = false;
            }
            ')' => {
                depth = depth.checked_sub(1)?;
                out.push(')');
                quantifiable = true;
            }
            '|' => {
                out.push('|');
                quantifiable = false;
            }
            '*' | '+' | '?' => {
                if !quantifiable {
                    return None;
                }
                out.push(c);
                quantifiable = false;
            }
            '{' => {
                if !quantifiable {
                    return None;
                }
                let min = digits(&mut chars)?;
                out.push('{');
                out.push_str(&min);
                if chars.peek() == Some(&',') {
                    chars.next();
                    out.push(',');
                    if chars.peek().is_some_and(char::is_ascii_digit) {
                        let max = digits(&mut chars)?;
                        if number(&max) < number(&min) {
                            return None;
                        }
                        out.push_str(&max);
                    }
                }
                if chars.next() != Some('}') {
                    return None;
                }
                out.push('}');
                quantifiable = false;
            }
            '.' => {
                out.push_str(r"[^\n\r]");
                quantifiable = true;
            }
            '\\' => {
                match escape(&mut chars)? {
                    Escape::Char(c) => literal(&mut out, c),
                    Escape::Category(negated, name) => category(&mut out, negated, name),
                }
                quantifiable = true;
            }
            '[' => {
                class(&mut chars, &mut out)?;
                quantifiable = true;
            }
            ']' | '}' => return None,
            c => {
                literal(&mut out, c);
                quantifiable = true;
            }
        }
    }
    (depth == 0).then_some(out)
}

type Chars<'a> = core::iter::Peekable<core::str::Chars<'a>>;

/// `QuantExact`: one or more ASCII digits, leading zeros dropped.
fn digits(chars: &mut Chars<'_>) -> Option<String> {
    let mut s = String::new();
    let mut any = false;
    while let Some(&d) = chars.peek() {
        if !d.is_ascii_digit() {
            break;
        }
        chars.next();
        any = true;
        if !(s.is_empty() && d == '0') {
            s.push(d);
        }
    }
    match (any, s.is_empty()) {
        (false, _) => None,
        (true, true) => Some("0".to_owned()),
        (true, false) => Some(s),
    }
}

/// The value of a digit string, saturated: only compared.
fn number(s: &str) -> u128 {
    s.parse().unwrap_or(u128::MAX)
}

enum Escape {
    Char(char),
    /// `\p{..}` (false) or `\P{..}` (true), with the category name.
    Category(bool, &'static str),
}

/// After `\`: a `SingleCharEsc` or a `charClassEsc`.
fn escape(chars: &mut Chars<'_>) -> Option<Escape> {
    let c = chars.next()?;
    Some(match c {
        '(' | ')' | '*' | '+' | '-' | '.' | '?' | '[' | '\\' | ']' | '^' | '{' | '|' | '}' => {
            Escape::Char(c)
        }
        'n' => Escape::Char('\n'),
        'r' => Escape::Char('\r'),
        't' => Escape::Char('\t'),
        'p' | 'P' => {
            if chars.next()? != '{' {
                return None;
            }
            let mut name = String::new();
            loop {
                match chars.next()? {
                    '}' => break,
                    c if name.len() < 2 => name.push(c),
                    _ => return None,
                }
            }
            Escape::Category(c == 'P', category_name(&name)?)
        }
        _ => return None,
    })
}

/// The general categories `IsCategory` names.
fn category_name(name: &str) -> Option<&'static str> {
    const NAMES: [&str; 36] = [
        "L", "Ll", "Lm", "Lo", "Lt", "Lu", "M", "Mc", "Me", "Mn", "N", "Nd", "Nl", "No", "P", "Pc",
        "Pd", "Pe", "Pf", "Pi", "Po", "Ps", "Z", "Zl", "Zp", "Zs", "S", "Sc", "Sk", "Sm", "So",
        "C", "Cc", "Cf", "Cn", "Co",
    ];
    NAMES.iter().copied().find(|n| *n == name)
}

fn category(out: &mut String, negated: bool, name: &str) {
    out.push_str(if negated { r"\P{" } else { r"\p{" });
    out.push_str(name);
    out.push('}');
}

/// A character matched as itself.
fn literal(out: &mut String, c: char) {
    if c.is_ascii_alphanumeric() {
        out.push(c);
    } else {
        let _ = write!(out, r"\x{{{:x}}}", u32::from(c));
    }
}

/// After `[`: a `charClassExpr`, up to its `]`.
fn class(chars: &mut Chars<'_>, out: &mut String) -> Option<()> {
    out.push('[');
    if chars.peek() == Some(&'^') {
        chars.next();
        out.push('^');
    }
    // A leading '-' is a character.
    let mut first = true;
    loop {
        let c = chars.next()?;
        match c {
            ']' if !first => break,
            '-' if first => literal(out, '-'),
            // A trailing '-' just before ']'.
            '-' if chars.peek() == Some(&']') => {
                literal(out, '-');
                chars.next();
                break;
            }
            '-' | '[' | ']' => return None,
            c => {
                let low = match class_char(c, chars)? {
                    Escape::Category(negated, name) => {
                        category(out, negated, name);
                        first = false;
                        continue;
                    }
                    Escape::Char(c) => c,
                };
                literal(out, low);
                // A range, unless the '-' ends the class.
                let mut ahead = chars.clone();
                if ahead.next() == Some('-') && !matches!(ahead.peek(), Some(']') | None) {
                    chars.next();
                    let c = chars.next()?;
                    if matches!(c, '-' | '[' | ']') {
                        return None;
                    }
                    let Escape::Char(high) = class_char(c, chars)? else {
                        return None;
                    };
                    if high < low {
                        return None;
                    }
                    out.push('-');
                    literal(out, high);
                }
            }
        }
        first = false;
    }
    out.push(']');
    Some(())
}

/// A `CCchar` (or a `charClassEsc`) starting with `c`.
fn class_char(c: char, chars: &mut Chars<'_>) -> Option<Escape> {
    if c == '\\' {
        escape(chars)
    } else {
        Some(Escape::Char(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(pattern: &str, subject: &str) -> bool {
        compile(pattern, true, 1 << 20)
            .unwrap_or_else(|| panic!("{pattern:?} refused"))
            .is_match(subject)
    }

    #[test]
    fn accepts_the_grammar() {
        for p in [
            "",
            "a",
            "a|",
            "|",
            "()",
            "(a|b)*c+d?",
            "a{2}",
            "a{2,}",
            "a{2,3}",
            "a{0}",
            "a{007}",
            ".",
            r"\.",
            r"\n\r\t",
            r"\p{L}",
            r"\P{Nd}",
            r"\p{Cn}",
            "[abc]",
            "[^abc]",
            "[a-z]",
            "[-a]",
            "[a-]",
            "[-]",
            "[^-]",
            "[-a-]",
            r"[\p{L}\n-]",
            r"[\]\[\\]",
            "[.^$&~]",
            "^$",
            "a,b-c",
            "€😀",
            r"[\-a]",
            r"[\--a]",
            "[--]",
            "[^^]",
        ] {
            assert!(translate(p).is_some(), "{p:?} refused");
        }
    }

    #[test]
    fn refuses_what_is_not_i_regexp() {
        for p in [
            "(",
            ")",
            "a)",
            "*",
            "a**",
            "a*?",
            "a+?",
            "{1}",
            "a{",
            "a{}",
            "a{,2}",
            "a{2,1}",
            "a{1",
            "]",
            "}",
            "[",
            "[]",
            "[^]",
            "[a",
            "[a-b-c]",
            "[z-a]",
            "[a[b]",
            r"\d",
            r"\w",
            r"\s",
            r"\b",
            r"\1",
            r"\x41",
            r"\u0041",
            r"\p{Lx}",
            r"\p{IsBasicLatin}",
            r"\p{Cs}",
            r"\p{L",
            r"\pL",
            r"[\p{L}-z]",
            "[--a]",
            "(?:a)",
            "(?i)a",
            r"\",
            r"[a-\-]",
            r"[\d]",
        ] {
            assert!(translate(p).is_none(), "{p:?} accepted");
        }
    }

    #[test]
    fn refuses_bad_ranges() {
        for p in ["[a-[]", "[a-]]", r"[a-\p{L}]", "[a-", r"[a-\P{L}]"] {
            assert!(translate(p).is_none(), "{p:?} accepted");
        }
        assert!(translate(r"[\[-\]]").is_some());
    }

    #[test]
    fn matches_as_i_regexp() {
        assert!(is("a.c", "abc"));
        assert!(!is("a.c", "a\nc"));
        assert!(!is("a.c", "a\rc"));
        assert!(is("a.c", "a\u{2028}c"));
        assert!(is("^a$", "^a$"));
        assert!(is("[a-c]+", "abcab"));
        assert!(is("[^a]", "😀"));
        assert!(is("[&&a]+", "&&a"));
        assert!(is("[a~~b]+", "~"));
        assert!(is("[--]|x", "x"));
        assert!(is(r"\p{Lu}\p{Ll}+", "Élan"));
        assert!(is(r"[\P{L}]", "1"));
        assert!(is("a{2,3}", "aaa"));
        assert!(!is("a{2,3}", "aaaa"));
        assert!(is("(ab|c)*", "abcab"));
        // Anchored for match(), not for search().
        assert!(!is("b", "abc"));
        assert!(compile("b", false, 1 << 20).unwrap().is_match("abc"));
        // Alternation inside the anchors.
        assert!(!is("a|b", "ab"));
    }

    #[test]
    fn is_bounded() {
        assert!(compile("a{1000}{1000}", true, 1 << 20).is_none());
        // Valid, but nested beyond what `regex` compiles: refused, without
        // exhausting the stack.
        let deep = format!("{}a{}", "(".repeat(100_000), ")*".repeat(100_000));
        assert!(translate(&deep).is_some());
        assert!(compile(&deep, true, 1 << 20).is_none());
        let fine = format!("{}a{}", "(".repeat(100), ")*".repeat(100));
        assert!(compile(&fine, true, 1 << 20).is_some());
    }
}

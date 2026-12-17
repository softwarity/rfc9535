//! JSON text read lazily, without building a tree (the `raw` feature).
//!
//! A node is the offset of a value's first byte. The evaluator reads only
//! what the query needs: a value it does not look into is skipped, by a scan
//! that finds where it ends without checking it. What is read is checked as
//! `serde_json` would: strings (escapes, UTF-8, control characters),
//! numbers, literals, and the punctuation of the arrays and objects walked
//! through. So, for valid JSON, the result is the one `serde_json::Value`
//! gives; for invalid JSON, it is an error if the evaluation reads the
//! invalid part, and unspecified otherwise.
//!
//! Every byte scanned costs: a step per 64 bytes, added to the evaluation's
//! budget.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;

use crate::doc::{Doc, Kind, Link, position};
use crate::error::Error;
use crate::num::Num;

/// Bytes scanned per step.
const BYTES_PER_STEP: usize = 64;

/// Bytes of a string looked at one by one before a SIMD scan of the rest.
const SHORT: usize = 16;

/// Bytes of a string checked at a time for control characters.
const BLOCK: usize = 64;

/// JSON text.
pub(crate) struct RawDoc<'d> {
    text: &'d [u8],
    /// Bytes scanned not yet counted in steps.
    scanned: Cell<usize>,
}

/// A member name: the bytes between its quotes, and whether they hold an
/// escape.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Name {
    start: usize,
    end: usize,
    escaped: bool,
}

impl<'d> RawDoc<'d> {
    pub fn new(text: &'d [u8]) -> Self {
        RawDoc {
            text,
            scanned: Cell::new(0),
        }
    }

    fn invalid(&self, at: usize) -> Error {
        Error::json(at.min(self.text.len()))
    }

    fn byte(&self, at: usize) -> Result<u8, Error> {
        self.text.get(at).copied().ok_or_else(|| self.invalid(at))
    }

    fn scan(&self, bytes: usize) {
        self.scanned.set(self.scanned.get().saturating_add(bytes));
    }

    /// The first byte at or after `at` that is not blank space.
    fn ws(&self, mut at: usize) -> usize {
        let start = at;
        while matches!(self.text.get(at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            at += 1;
        }
        self.scan(at - start);
        at
    }

    /// After `byte`, blank space skipped, or an error.
    fn expect(&self, at: usize, byte: u8) -> Result<usize, Error> {
        let at = self.ws(at);
        if self.byte(at)? == byte {
            Ok(at + 1)
        } else {
            Err(self.invalid(at))
        }
    }

    /// The closing quote of the string opening at `at`, and whether the
    /// string holds an escape.
    #[inline]
    fn string_end(&self, at: usize) -> Result<(usize, bool), Error> {
        let text = self.text;
        let mut i = at + 1;
        let mut escaped = false;
        // The bytes between quotes and backslashes are skipped, not read.
        // Most strings are short, and escapes come close together: up to
        // SHORT bytes after the start or an escape are looked at one by one,
        // the rest searched by `memchr2`, with SIMD.
        'string: loop {
            for _ in 0..SHORT {
                match text.get(i) {
                    Some(b'"') => break 'string,
                    Some(b'\\') => {
                        escaped = true;
                        i += 2;
                        continue 'string;
                    }
                    Some(_) => i += 1,
                    None => return Err(self.invalid(at)),
                }
            }
            match quote_or_backslash(text, i) {
                Some(p) => i = p,
                None => return Err(self.invalid(at)),
            }
        }
        self.scan(i + 1 - at);
        Ok((i, escaped))
    }

    /// Where the number starting at `at` ends.
    fn number_end(&self, at: usize) -> usize {
        let mut i = at;
        while matches!(
            self.text.get(i),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        ) {
            i += 1;
        }
        self.scan(i - at);
        i
    }

    /// Where the value starting at `at` ends: scanned, not checked, but for
    /// its first byte.
    fn value_end(&self, at: usize) -> Result<usize, Error> {
        match self.byte(at)? {
            b'"' => Ok(self.string_end(at)?.0 + 1),
            b'{' | b'[' => {
                let mut depth = 0_usize;
                let mut i = at;
                loop {
                    match self.text.get(i) {
                        Some(b'"') => {
                            i = self.string_end(i)?.0;
                        }
                        Some(b'{' | b'[') => depth += 1,
                        Some(b'}' | b']') => {
                            depth -= 1;
                            if depth == 0 {
                                self.scan(i + 1 - at);
                                return Ok(i + 1);
                            }
                        }
                        Some(_) => {}
                        None => return Err(self.invalid(at)),
                    }
                    i += 1;
                }
            }
            b't' => self.literal(at, b"true"),
            b'f' => self.literal(at, b"false"),
            b'n' => self.literal(at, b"null"),
            b'-' | b'0'..=b'9' => Ok(self.number_end(at)),
            _ => Err(self.invalid(at)),
        }
    }

    fn literal(&self, at: usize, word: &[u8]) -> Result<usize, Error> {
        if self.text[at..].starts_with(word) {
            Ok(at + word.len())
        } else {
            Err(self.invalid(at))
        }
    }

    /// The text of the string whose content is `start..end`, checked and
    /// unescaped.
    fn text_of(&self, start: usize, end: usize, escaped: bool) -> Result<Cow<'d, str>, Error> {
        let bytes = &self.text[start..end];
        if !escaped {
            if let Some(i) = control(bytes) {
                return Err(self.invalid(start + i));
            }
            return std::str::from_utf8(bytes)
                .map(Cow::Borrowed)
                .map_err(|e| self.invalid(start + e.valid_up_to()));
        }
        let mut out = String::with_capacity(bytes.len());
        let mut i = start;
        while i < end {
            // A run of plain bytes, then an escape.
            let run = memchr::memchr(b'\\', &self.text[i..end]).map_or(end, |p| i + p);
            let plain = &self.text[i..run];
            if let Some(p) = control(plain) {
                return Err(self.invalid(i + p));
            }
            out.push_str(
                std::str::from_utf8(plain).map_err(|e| self.invalid(i + e.valid_up_to()))?,
            );
            if run == end {
                break;
            }
            let (c, next) = self.escape(run, end)?;
            out.push(c);
            i = next;
        }
        Ok(Cow::Owned(out))
    }

    /// The character the escape at `at` (a backslash) stands for, and what
    /// follows it.
    fn escape(&self, at: usize, end: usize) -> Result<(char, usize), Error> {
        let e = *self
            .text
            .get(at + 1)
            .filter(|_| at + 1 < end)
            .ok_or_else(|| self.invalid(at))?;
        let c = match e {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4(at + 2, end)?;
                return match high {
                    0xD800..=0xDBFF => {
                        if self.text.get(at + 6..at + 8) != Some(b"\\u") {
                            return Err(self.invalid(at));
                        }
                        let low = self.hex4(at + 8, end)?;
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return Err(self.invalid(at));
                        }
                        let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                        let c = char::from_u32(code).ok_or_else(|| self.invalid(at))?;
                        Ok((c, at + 12))
                    }
                    0xDC00..=0xDFFF => Err(self.invalid(at)),
                    _ => {
                        let c = char::from_u32(high).ok_or_else(|| self.invalid(at))?;
                        Ok((c, at + 6))
                    }
                };
            }
            _ => return Err(self.invalid(at)),
        };
        Ok((c, at + 2))
    }

    fn hex4(&self, at: usize, end: usize) -> Result<u32, Error> {
        let digits = self
            .text
            .get(at..at + 4)
            .filter(|d| at + 4 <= end && d.iter().all(u8::is_ascii_hexdigit))
            .ok_or_else(|| self.invalid(at))?;
        let text = std::str::from_utf8(digits).map_err(|_| self.invalid(at))?;
        u32::from_str_radix(text, 16).map_err(|_| self.invalid(at))
    }

    /// The members of the object at `at`, in order: name and value.
    fn members(&self, at: usize) -> Result<Vec<(Name, usize)>, Error> {
        let mut out = Vec::new();
        let mut i = self.ws(at + 1);
        if self.byte(i)? == b'}' {
            return Ok(out);
        }
        loop {
            if self.byte(i)? != b'"' {
                return Err(self.invalid(i));
            }
            let (end, escaped) = self.string_end(i)?;
            let name = Name {
                start: i + 1,
                end,
                escaped,
            };
            let value = self.ws(self.expect(end + 1, b':')?);
            let after = self.ws(self.value_end(value)?);
            out.push((name, value));
            match self.byte(after)? {
                b',' => i = self.ws(after + 1),
                b'}' => return Ok(out),
                _ => return Err(self.invalid(after)),
            }
        }
    }

    /// Whether `name` is `wanted`.
    fn name_is(&self, name: Name, wanted: &str) -> Result<bool, Error> {
        if name.escaped {
            Ok(self.text_of(name.start, name.end, true)? == wanted)
        } else {
            Ok(&self.text[name.start..name.end] == wanted.as_bytes())
        }
    }
}

/// The children of a node of JSON text.
pub(crate) enum RawChildren<'r, 'd> {
    Array {
        doc: &'r RawDoc<'d>,
        at: usize,
        index: usize,
        done: bool,
    },
    Object(std::vec::IntoIter<(Name, usize)>),
    None,
}

impl Iterator for RawChildren<'_, '_> {
    type Item = Result<(Link<Name>, usize), Error>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            RawChildren::Array {
                doc,
                at,
                index,
                done,
            } => {
                if *done {
                    return None;
                }
                let element = *at;
                let step = (|| {
                    let after = doc.ws(doc.value_end(element)?);
                    match doc.byte(after)? {
                        b',' => Ok((doc.ws(after + 1), false)),
                        b']' => Ok((after, true)),
                        _ => Err(doc.invalid(after)),
                    }
                })();
                match step {
                    Ok((next, last)) => {
                        *at = next;
                        *done = last;
                        let i = *index;
                        *index += 1;
                        Some(Ok((Link::Index(i), element)))
                    }
                    Err(e) => {
                        *done = true;
                        Some(Err(e))
                    }
                }
            }
            RawChildren::Object(members) => members.next().map(|(n, v)| Ok((Link::Name(n), v))),
            RawChildren::None => None,
        }
    }
}

impl<'r, 'd> Doc<'d> for &'r RawDoc<'d> {
    type Node = usize;
    type Name = Name;
    type Children = RawChildren<'r, 'd>;

    fn root(&self) -> Result<usize, Error> {
        let at = self.ws(0);
        // The root at least starts a value.
        self.kind(at)?;
        Ok(at)
    }

    fn kind(&self, n: usize) -> Result<Kind, Error> {
        Ok(match self.byte(n)? {
            b'{' => Kind::Object,
            b'[' => Kind::Array,
            b'"' => Kind::String,
            b'-' | b'0'..=b'9' => Kind::Number,
            b't' => {
                self.literal(n, b"true")?;
                Kind::Bool(true)
            }
            b'f' => {
                self.literal(n, b"false")?;
                Kind::Bool(false)
            }
            b'n' => {
                self.literal(n, b"null")?;
                Kind::Null
            }
            _ => return Err(self.invalid(n)),
        })
    }

    /// As `serde_json` reads it: an integer within `i64` or `u64` exactly,
    /// any other number as the nearest double.
    fn number(&self, n: usize) -> Result<Num, Error> {
        let end = self.number_end(n);
        let token = &self.text[n..end];
        let text = std::str::from_utf8(token).map_err(|_| self.invalid(n))?;
        if !is_json_number(token) {
            return Err(self.invalid(n));
        }
        if !token.iter().any(|b| matches!(b, b'.' | b'e' | b'E')) {
            if let Ok(i) = text.parse::<i64>() {
                return Ok(Num::Int(i128::from(i)));
            }
            if let Ok(u) = text.parse::<u64>() {
                return Ok(Num::Int(i128::from(u)));
            }
        }
        text.parse::<f64>()
            .map(Num::Float)
            .map_err(|_| self.invalid(n))
    }

    fn string(&self, n: usize) -> Result<Cow<'d, str>, Error> {
        let (end, escaped) = self.string_end(n)?;
        self.text_of(n + 1, end, escaped)
    }

    fn name(&self, name: Name) -> Result<Cow<'d, str>, Error> {
        self.text_of(name.start, name.end, name.escaped)
    }

    fn children(&self, n: usize) -> Result<RawChildren<'r, 'd>, Error> {
        Ok(match self.byte(n)? {
            b'[' => {
                let at = self.ws(n + 1);
                RawChildren::Array {
                    doc: self,
                    at,
                    index: 0,
                    done: self.byte(at)? == b']',
                }
            }
            b'{' => {
                // Of members with the same name, the last one, as serde_json
                // keeps it.
                let members = self.members(n)?;
                let mut last: HashMap<Cow<'d, str>, usize> = HashMap::with_capacity(members.len());
                for (i, (name, _)) in members.iter().enumerate() {
                    last.insert(self.name(*name)?, i);
                }
                let distinct: Vec<(Name, usize)> = if last.len() == members.len() {
                    members
                } else {
                    let mut keep = vec![false; members.len()];
                    for &i in last.values() {
                        keep[i] = true;
                    }
                    members
                        .into_iter()
                        .zip(keep)
                        .filter_map(|(m, k)| k.then_some(m))
                        .collect()
                };
                RawChildren::Object(distinct.into_iter())
            }
            _ => RawChildren::None,
        })
    }

    fn len(&self, n: usize) -> Result<usize, Error> {
        let mut len = 0;
        for child in self.children(n)? {
            child?;
            len += 1;
        }
        Ok(len)
    }

    fn member(&self, n: usize, name: &str) -> Result<Option<(Name, usize)>, Error> {
        if self.byte(n)? != b'{' {
            return Ok(None);
        }
        // The last member with that name.
        let mut found = None;
        for (member, value) in self.members(n)? {
            if self.name_is(member, name)? {
                found = Some((member, value));
            }
        }
        Ok(found)
    }

    fn element(&self, n: usize, index: i64) -> Result<Option<(usize, usize)>, Error> {
        if self.byte(n)? != b'[' {
            return Ok(None);
        }
        let i = if index >= 0 {
            usize::try_from(index).ok()
        } else {
            position(index, self.len(n)?)
        };
        let Some(i) = i else {
            return Ok(None);
        };
        for child in self.children(n)? {
            let (link, v) = child?;
            if matches!(link, Link::Index(j) if j == i) {
                return Ok(Some((i, v)));
            }
        }
        Ok(None)
    }

    fn cost(&self) -> u64 {
        let bytes = self.scanned.get();
        self.scanned.set(bytes % BYTES_PER_STEP);
        u64::try_from(bytes / BYTES_PER_STEP).unwrap_or(u64::MAX)
    }
}

/// The first quote or backslash at or after `from`, searched with SIMD.
/// Kept out of line, so that the byte loop calling it stays small.
#[inline(never)]
fn quote_or_backslash(text: &[u8], from: usize) -> Option<usize> {
    let rest = text.get(from..)?;
    memchr::memchr2(b'"', b'\\', rest).map(|p| from + p)
}

/// The first control character (below 0x20) of `bytes`, which a JSON
/// string may not hold unescaped.
fn control(bytes: &[u8]) -> Option<usize> {
    // Blocks of bytes checked without branching, then from the block with
    // one, byte by byte.
    let (blocks, _) = bytes.as_chunks::<BLOCK>();
    let at = blocks
        .iter()
        .take_while(|block| block.iter().fold(0, |any, &b| any | u8::from(b < 0x20)) == 0)
        .count()
        * BLOCK;
    bytes[at..].iter().position(|&b| b < 0x20).map(|p| at + p)
}

/// Whether `token` is a number as JSON writes it.
fn is_json_number(token: &[u8]) -> bool {
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while token.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - start
    };
    if token.get(i) == Some(&b'-') {
        i += 1;
    }
    match token.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if token.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    }
    if matches!(token.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(token.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == token.len()
}

#[cfg(test)]
#[allow(clippy::many_single_char_names)]
mod tests {
    use super::*;

    fn doc(text: &str) -> RawDoc<'_> {
        RawDoc::new(text.as_bytes())
    }

    #[test]
    fn reads_values() {
        let d = doc(r#" { "a" : [1, -2.5e1, "x\u00e9\n", true, null, {"b": []}], "a\u0062": 2 } "#);
        let r = &d;
        let root = r.root().unwrap();
        assert_eq!(r.kind(root).unwrap(), Kind::Object);
        assert_eq!(r.len(root).unwrap(), 2);
        let (_, a) = r.member(root, "a").unwrap().unwrap();
        assert_eq!(r.len(a).unwrap(), 6);
        let kinds: Vec<Kind> = r
            .children(a)
            .unwrap()
            .map(|c| r.kind(c.unwrap().1).unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                Kind::Number,
                Kind::Number,
                Kind::String,
                Kind::Bool(true),
                Kind::Null,
                Kind::Object
            ]
        );
        let (_, s) = r.element(a, 2).unwrap().unwrap();
        assert_eq!(r.string(s).unwrap(), "xé\n");
        let (_, n) = r.element(a, -5).unwrap().unwrap();
        assert_eq!(r.number(n).unwrap(), Num::Float(-25.0));
        // An escaped name.
        let (_, ab) = r.member(root, "ab").unwrap().unwrap();
        assert_eq!(r.number(ab).unwrap(), Num::Int(2));
        assert!(r.member(root, "c").unwrap().is_none());
    }

    #[test]
    fn keeps_the_last_of_duplicate_names() {
        let d = doc(r#"{"a": 1, "b": 2, "a": 3}"#);
        let r = &d;
        let root = r.root().unwrap();
        assert_eq!(r.len(root).unwrap(), 2);
        let (_, a) = r.member(root, "a").unwrap().unwrap();
        assert_eq!(r.number(a).unwrap(), Num::Int(3));
    }

    #[test]
    fn reads_numbers_as_serde_json() {
        for (text, num) in [
            ("0", Num::Int(0)),
            ("-9223372036854775808", Num::Int(i128::from(i64::MIN))),
            ("18446744073709551615", Num::Int(i128::from(u64::MAX))),
            (
                "18446744073709551616",
                Num::Float(18_446_744_073_709_551_616.0),
            ),
            ("1E2", Num::Float(100.0)),
        ] {
            assert_eq!((&doc(text)).number(0).unwrap(), num, "{text}");
        }
        for text in ["01", "1.", "-", "+1", ".5", "1e", "--1", "1-2"] {
            assert!((&doc(text)).number(0).is_err(), "{text}");
        }
    }

    #[test]
    fn refuses_what_it_reads_wrong() {
        for (text, read) in [
            ("", "root"),
            ("   ", "root"),
            ("[1, 2", "len"),
            (r#"{"a" 1}"#, "len"),
            (r#"{"a": 1,}"#, "len"),
            (r#""\x""#, "string"),
            (r#""\ud800""#, "string"),
            ("\"a\u{1}\"", "string"),
            ("tru", "kind"),
            ("@", "kind"),
        ] {
            let d = doc(text);
            let r = &d;
            let result = r.root().and_then(|root| match read {
                "len" => r.len(root).map(|_| ()),
                "string" => r.string(root).map(|_| ()),
                "kind" => r.kind(root).map(|_| ()),
                _ => Ok(()),
            });
            assert!(result.is_err(), "{text:?}");
        }
        // Invalid UTF-8 in a string read.
        let bytes = b"\"\xff\"";
        assert!((&RawDoc::new(bytes)).string(0).is_err());
    }

    #[test]
    fn counts_the_bytes_scanned() {
        let text = format!("[{}0]", "\"x\",".repeat(1000));
        let d = doc(&text);
        let r = &d;
        assert_eq!(r.len(0).unwrap(), 1001);
        // The 1000 strings of 3 bytes, at least.
        assert!(r.cost() >= 3000 / 64);
        assert_eq!(r.cost(), 0);
    }
}

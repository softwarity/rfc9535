//! The grammar of RFC 9535 §2, with the well-typedness rules of §2.4.3.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ast::{
    Call, CmpOp, Func, Literal, Logical, Operand, Pattern, Query, Segment, Selector, Type,
};
use crate::error::{Error, ErrorKind};
use crate::iregexp;
use crate::limits::Limits;
use crate::num::Num;

/// Indices and slice bounds: the integers exactly representable in a double
/// (I-JSON), ±(2^53 - 1).
const MAX_INT: i64 = (1 << 53) - 1;

/// Parses a whole query (`$...`).
pub(crate) fn parse(source: &str, limits: &Limits) -> Result<Query, Error> {
    if source.len() > limits.max_query_length() {
        return Err(Error::at(
            ErrorKind::TooLong,
            limits.max_query_length(),
            format!("query longer than {} bytes", limits.max_query_length()),
        ));
    }
    let mut p = Parser {
        s: source,
        i: 0,
        depth: 0,
        limits,
        regexes: HashMap::new(),
    };
    if !p.eat('$') {
        return Err(p.syntax("a query starts with '$'"));
    }
    let query = p.query(true)?;
    if p.i != source.len() {
        return Err(p.syntax("unexpected character"));
    }
    Ok(query)
}

struct Parser<'s, 'l> {
    s: &'s str,
    i: usize,
    depth: u32,
    limits: &'l Limits,
    /// The patterns of `match` and `search` compiled so far, so that a
    /// pattern repeated in the query is compiled once; at most
    /// [`Limits::max_regexes`] of them.
    regexes: HashMap<(String, bool), Pattern>,
}

fn name_first(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c as u32 >= 0x80
}

impl Parser<'_, '_> {
    fn syntax(&self, msg: &str) -> Error {
        Error::at(ErrorKind::Syntax, self.i, msg)
    }

    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn eat_str(&mut self, t: &str) -> bool {
        if self.s[self.i..].starts_with(t) {
            self.i += t.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.syntax(&format!("expected '{c}'")))
        }
    }

    /// Skips blank space (space, tab, line feed, carriage return); true if
    /// there was some.
    fn blank(&mut self) -> bool {
        let start = self.i;
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.i += 1;
        }
        self.i > start
    }

    fn enter(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > self.limits.max_nesting() {
            return Err(Error::at(
                ErrorKind::TooDeep,
                self.i,
                format!("nested deeper than {}", self.limits.max_nesting()),
            ));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    /// The segments after `$` or `@`, and whether they make a singular
    /// query.
    fn query(&mut self, absolute: bool) -> Result<Query, Error> {
        let mut segments = Vec::new();
        let mut singular = true;
        loop {
            let save = self.i;
            self.blank();
            if !matches!(self.peek(), Some('.' | '[')) {
                self.i = save;
                break;
            }
            let (segment, tight) = self.segment()?;
            singular &= tight
                && !segment.descendant
                && segment.selectors.len() == 1
                && matches!(segment.selectors[0], Selector::Name(_) | Selector::Index(_));
            segments.push(segment);
        }
        Ok(Query {
            absolute,
            segments,
            singular,
        })
    }

    /// A segment, and whether it has no blank space inside its brackets.
    fn segment(&mut self) -> Result<(Segment, bool), Error> {
        if self.eat_str("..") {
            let selectors = match self.peek() {
                Some('[') => self.bracketed()?.0,
                Some('*') => {
                    self.i += 1;
                    vec![Selector::Wildcard]
                }
                Some(c) if name_first(c) => vec![Selector::Name(self.shorthand())],
                _ => return Err(self.syntax("expected a name, '*' or '[' after '..'")),
            };
            let segment = Segment {
                descendant: true,
                selectors,
            };
            return Ok((segment, false));
        }
        if self.eat('.') {
            let selector = match self.peek() {
                Some('*') => {
                    self.i += 1;
                    Selector::Wildcard
                }
                Some(c) if name_first(c) => Selector::Name(self.shorthand()),
                _ => return Err(self.syntax("expected a name or '*' after '.'")),
            };
            let segment = Segment {
                descendant: false,
                selectors: vec![selector],
            };
            return Ok((segment, true));
        }
        let (selectors, tight) = self.bracketed()?;
        let segment = Segment {
            descendant: false,
            selectors,
        };
        Ok((segment, tight))
    }

    /// A member name shorthand, its first character checked.
    fn shorthand(&mut self) -> Box<str> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if name_first(c) || c.is_ascii_digit() {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
        self.s[start..self.i].into()
    }

    /// A bracketed selection, and whether it has no blank space inside.
    fn bracketed(&mut self) -> Result<(Vec<Selector>, bool), Error> {
        self.expect('[')?;
        let mut tight = !self.blank();
        let mut out = vec![self.selector()?];
        loop {
            tight &= !self.blank();
            if self.eat(']') {
                return Ok((out, tight));
            }
            if !self.eat(',') {
                return Err(self.syntax("expected ',' or ']'"));
            }
            tight = false;
            self.blank();
            out.push(self.selector()?);
        }
    }

    // The functions of filter expressions recurse with the nesting of the
    // query. What is not on that path (other selectors, literals, error
    // messages) is kept in functions of their own, out of the recursive
    // frames: unoptimized builds give every local of a function a slot of
    // its own, whichever branch uses it.

    fn selector(&mut self) -> Result<Selector, Error> {
        if self.eat('?') {
            self.blank();
            self.enter()?;
            let e = self.or()?;
            self.leave();
            return Ok(Selector::Filter(e));
        }
        self.other_selector()
    }

    #[inline(never)]
    fn other_selector(&mut self) -> Result<Selector, Error> {
        match self.peek() {
            Some(q @ ('\'' | '"')) => Ok(Selector::Name(self.string(q)?.into())),
            Some('*') => {
                self.i += 1;
                Ok(Selector::Wildcard)
            }
            _ => {
                let start = self.int()?;
                let save = self.i;
                self.blank();
                if !self.eat(':') {
                    self.i = save;
                    return start
                        .map(Selector::Index)
                        .ok_or_else(|| self.syntax("expected a selector"));
                }
                self.blank();
                let end = self.int()?;
                let save = self.i;
                self.blank();
                let step = if self.eat(':') {
                    let save = self.i;
                    self.blank();
                    let step = self.int()?;
                    if step.is_none() {
                        self.i = save;
                    }
                    step
                } else {
                    self.i = save;
                    None
                };
                Ok(Selector::Slice { start, end, step })
            }
        }
    }

    /// An integer as indices and slices write them: no leading zero, no
    /// `-0`, within ±(2^53 - 1). `None` if there is none here.
    fn int(&mut self) -> Result<Option<i64>, Error> {
        let start = self.i;
        let negative = self.eat('-');
        let digits = self.i;
        while matches!(self.peek(), Some('0'..='9')) {
            self.i += 1;
        }
        let text = &self.s[digits..self.i];
        if text.is_empty() {
            if negative {
                return Err(self.syntax("expected digits after '-'"));
            }
            return Ok(None);
        }
        if (text.len() > 1 && text.starts_with('0')) || (negative && text == "0") {
            self.i = start;
            return Err(self.syntax("an integer has no leading zero and is not -0"));
        }
        let n: i64 = match text.parse() {
            Ok(n) if n <= MAX_INT => n,
            _ => {
                self.i = start;
                return Err(self.syntax("integer out of the range ±(2^53 - 1)"));
            }
        };
        Ok(Some(if negative { -n } else { n }))
    }

    /// A string literal, its quote `q` next.
    fn string(&mut self, q: char) -> Result<String, Error> {
        let open = self.i;
        let unterminated = || Error::at(ErrorKind::Syntax, open, "unterminated string");
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(unterminated());
            };
            match c {
                c if c == q => {
                    self.i += 1;
                    return Ok(out);
                }
                '\\' => {
                    self.i += 1;
                    let Some(e) = self.peek() else {
                        return Err(unterminated());
                    };
                    let c = match e {
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '/' => '/',
                        '\\' => '\\',
                        e if e == q => e,
                        'u' => {
                            self.i += 1;
                            out.push(self.unicode_escape()?);
                            continue;
                        }
                        _ => return Err(self.syntax("invalid escape")),
                    };
                    self.i += 1;
                    out.push(c);
                }
                c if (c as u32) < 0x20 => {
                    return Err(self.syntax("control character in a string"));
                }
                c => {
                    self.i += c.len_utf8();
                    out.push(c);
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let h = self
            .s
            .get(self.i..self.i + 4)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| self.syntax("expected 4 hexadecimal digits"))?;
        let code =
            u32::from_str_radix(h, 16).map_err(|_| self.syntax("expected 4 hexadecimal digits"))?;
        self.i += 4;
        Ok(code)
    }

    /// After `\u`: a character, or a surrogate pair `\uD8xx\uDCxx`.
    fn unicode_escape(&mut self) -> Result<char, Error> {
        let start = self.i;
        let high = self.hex4()?;
        let code = match high {
            0xD800..=0xDBFF => {
                if !self.eat_str("\\u") {
                    return Err(self.syntax("a high surrogate without its low surrogate"));
                }
                let low = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return Err(Error::at(
                        ErrorKind::Syntax,
                        self.i - 4,
                        "a high surrogate without its low surrogate",
                    ));
                }
                0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
            }
            0xDC00..=0xDFFF => {
                return Err(Error::at(ErrorKind::Syntax, start, "a low surrogate alone"));
            }
            c => c,
        };
        char::from_u32(code).ok_or_else(|| self.syntax("invalid character"))
    }

    // Filter expressions.

    fn or(&mut self) -> Result<Logical, Error> {
        let mut items = vec![self.and()?];
        loop {
            let save = self.i;
            self.blank();
            if !self.eat_str("||") {
                self.i = save;
                break;
            }
            self.blank();
            items.push(self.and()?);
        }
        Ok(if items.len() == 1 {
            items.swap_remove(0)
        } else {
            Logical::Or(items)
        })
    }

    fn and(&mut self) -> Result<Logical, Error> {
        let mut items = vec![self.basic()?];
        loop {
            let save = self.i;
            self.blank();
            if !self.eat_str("&&") {
                self.i = save;
                break;
            }
            self.blank();
            items.push(self.basic()?);
        }
        Ok(if items.len() == 1 {
            items.swap_remove(0)
        } else {
            Logical::And(items)
        })
    }

    /// A parenthesized expression, a comparison or a test, possibly
    /// negated.
    fn basic(&mut self) -> Result<Logical, Error> {
        if self.eat('!') {
            // Not a level of nesting of its own: what follows it, a
            // parenthesized expression or a function call, counts.
            self.blank();
            let start = self.i;
            let e = if self.peek() == Some('(') {
                self.paren()?
            } else {
                let operand = self.operand()?;
                negatable(operand, start)?
            };
            return Ok(Logical::Not(Box::new(e)));
        }
        if self.peek() == Some('(') {
            return self.paren();
        }
        let start = self.i;
        let left = self.operand()?;
        let save = self.i;
        self.blank();
        let Some(op) = self.op() else {
            self.i = save;
            return negatable(left, start);
        };
        self.blank();
        let right_at = self.i;
        let right = self.operand()?;
        comparison(op, left, start, right, right_at)
    }

    fn paren(&mut self) -> Result<Logical, Error> {
        self.expect('(')?;
        self.enter()?;
        self.blank();
        let e = self.or()?;
        self.blank();
        self.expect(')')?;
        self.leave();
        Ok(e)
    }

    fn op(&mut self) -> Option<CmpOp> {
        for (t, op) in [
            ("==", CmpOp::Eq),
            ("!=", CmpOp::Ne),
            ("<=", CmpOp::Le),
            (">=", CmpOp::Ge),
            ("<", CmpOp::Lt),
            (">", CmpOp::Gt),
        ] {
            if self.eat_str(t) {
                return Some(op);
            }
        }
        None
    }

    /// A literal, a query or a function call.
    fn operand(&mut self) -> Result<Operand, Error> {
        match self.peek() {
            Some('@') => {
                self.i += 1;
                Ok(Operand::Query(self.query(false)?))
            }
            Some('$') => {
                self.i += 1;
                Ok(Operand::Query(self.query(true)?))
            }
            Some('a'..='z') if !self.keyword_next() => Ok(Operand::Call(self.call()?)),
            _ => Ok(Operand::Literal(self.literal()?)),
        }
    }

    /// Whether `true`, `false` or `null` is next, as a word.
    fn keyword_next(&self) -> bool {
        ["true", "false", "null"].iter().any(|word| {
            self.s[self.i..].starts_with(word)
                && !self.s[self.i + word.len()..].starts_with(|c: char| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '('
                })
        })
    }

    #[inline(never)]
    fn literal(&mut self) -> Result<Literal, Error> {
        match self.peek() {
            Some(q @ ('\'' | '"')) => Ok(Literal::String(self.string(q)?.into())),
            Some('-' | '0'..='9') => self.number(),
            _ => {
                for (word, literal) in [
                    ("true", Literal::Bool(true)),
                    ("false", Literal::Bool(false)),
                    ("null", Literal::Null),
                ] {
                    if self.eat_str(word) {
                        return Ok(literal);
                    }
                }
                Err(self.syntax("expected a query, a literal or a function"))
            }
        }
    }

    /// A number literal: `-0` is allowed, a fraction and an exponent too.
    fn number(&mut self) -> Result<Literal, Error> {
        let start = self.i;
        self.eat('-');
        let int = self.i;
        while matches!(self.peek(), Some('0'..='9')) {
            self.i += 1;
        }
        let digits = &self.s[int..self.i];
        if digits.is_empty() || (digits.len() > 1 && digits.starts_with('0')) {
            return Err(Error::at(ErrorKind::Syntax, start, "invalid number"));
        }
        let mut exact = true;
        if self.eat('.') {
            exact = false;
            let f = self.i;
            while matches!(self.peek(), Some('0'..='9')) {
                self.i += 1;
            }
            if self.i == f {
                return Err(self.syntax("expected digits after '.'"));
            }
        }
        if self.eat('e') || self.eat('E') {
            exact = false;
            if !self.eat('+') {
                self.eat('-');
            }
            let f = self.i;
            while matches!(self.peek(), Some('0'..='9')) {
                self.i += 1;
            }
            if self.i == f {
                return Err(self.syntax("expected digits in the exponent"));
            }
        }
        let text = &self.s[start..self.i];
        if exact && let Ok(n) = text.parse::<i128>() {
            return Ok(Literal::Number(Num::Int(n)));
        }
        // Beyond the range of a double, a literal is infinite, which still
        // compares as it should with every number of a document.
        match text.parse::<f64>() {
            Ok(f) => Ok(Literal::Number(Num::Float(f))),
            Err(_) => Err(Error::at(ErrorKind::Syntax, start, "invalid number")),
        }
    }

    fn call(&mut self) -> Result<Call, Error> {
        let start = self.i;
        let func = self.function_name()?;
        self.enter()?;
        self.blank();
        let mut args = Vec::new();
        let mut positions = Vec::new();
        if !self.eat(')') {
            loop {
                positions.push(self.i);
                args.push(self.argument()?);
                self.blank();
                if self.eat(')') {
                    break;
                }
                if !self.eat(',') {
                    return Err(self.syntax("expected ',' or ')'"));
                }
                self.blank();
            }
        }
        self.leave();
        self.typed_call(func, start, args, &positions)
    }

    /// A function name and its `(`.
    #[inline(never)]
    fn function_name(&mut self) -> Result<Func, Error> {
        let start = self.i;
        while matches!(self.peek(), Some('a'..='z' | '0'..='9' | '_')) {
            self.i += 1;
        }
        let name = &self.s[start..self.i];
        if self.peek() != Some('(') {
            return Err(Error::at(
                ErrorKind::Syntax,
                start,
                "expected a query, a literal or a function",
            ));
        }
        let Some(func) = Func::named(name) else {
            return Err(Error::at(
                ErrorKind::UnknownFunction,
                start,
                format!("unknown function {name}()"),
            ));
        };
        self.i += 1;
        Ok(func)
    }

    /// The call of `func` (written at `start`) with `args`, checked for
    /// well-typedness, its literal pattern compiled.
    #[inline(never)]
    fn typed_call(
        &mut self,
        func: Func,
        start: usize,
        args: Vec<Operand>,
        positions: &[usize],
    ) -> Result<Call, Error> {
        let name = func.name();
        let params = func.params();
        if args.len() != params.len() {
            return Err(Error::at(
                ErrorKind::ArgumentCount,
                start,
                format!(
                    "{name}() takes {} argument{}, not {}",
                    params.len(),
                    if params.len() == 1 { "" } else { "s" },
                    args.len()
                ),
            ));
        }
        for ((arg, param), at) in args.iter().zip(params).zip(positions) {
            let fits = match (param, arg) {
                (Type::Value, Operand::Literal(_)) | (Type::Nodes, Operand::Query(_)) => true,
                (Type::Value, Operand::Query(q)) => q.singular,
                (t, Operand::Call(c)) => c.func.result() == *t,
                _ => false,
            };
            if !fits {
                let expected = match param {
                    Type::Value => {
                        "a value: a literal, a singular query or a function returning a value"
                    }
                    Type::Nodes => "a query",
                    Type::Logical => "a logical expression",
                };
                return Err(Error::at(
                    ErrorKind::Type,
                    *at,
                    format!("argument of {name}() must be {expected}"),
                ));
            }
        }
        let pattern = match (func, args.get(1)) {
            (Func::Match | Func::Search, Some(Operand::Literal(Literal::String(p)))) => {
                self.regex(p, func == Func::Match, positions[1])?
            }
            _ => Pattern::Dynamic,
        };
        Ok(Call {
            func,
            args,
            pattern,
        })
    }

    /// A function argument. A logical expression other than a query or a
    /// function call is grammatical, but no function of RFC 9535 takes a
    /// `LogicalType`, so it is refused as ill-typed.
    fn argument(&mut self) -> Result<Operand, Error> {
        let start = self.i;
        if matches!(self.peek(), Some('!' | '(')) {
            self.or()?;
            return Err(Error::at(
                ErrorKind::Type,
                start,
                "no function takes a logical expression",
            ));
        }
        let arg = self.operand()?;
        let save = self.i;
        self.blank();
        if self.op().is_some() || self.eat_str("&&") || self.eat_str("||") {
            return Err(Error::at(
                ErrorKind::Type,
                start,
                "no function takes a logical expression",
            ));
        }
        self.i = save;
        Ok(arg)
    }

    /// The pattern of `match` (`whole`) or `search`, written at `at`.
    fn regex(&mut self, pattern: &str, whole: bool, at: usize) -> Result<Pattern, Error> {
        let key = (pattern.to_owned(), whole);
        if let Some(p) = self.regexes.get(&key) {
            return Ok(p.clone());
        }
        // Each costs up to `max_regex_size` of memory and the time to
        // compile it: how many a query may hold is bounded.
        if self.regexes.len() >= self.limits.max_regexes() {
            return Err(Error::at(
                ErrorKind::TooManyRegexes,
                at,
                format!(
                    "more than {} distinct regular expressions",
                    self.limits.max_regexes()
                ),
            ));
        }
        let p = match iregexp::compile(pattern, whole, self.limits.max_regex_size()) {
            Some(re) => Pattern::Compiled(Arc::new(re)),
            None => Pattern::Invalid,
        };
        self.regexes.insert(key, p.clone());
        Ok(p)
    }
}

/// An operand standing alone as a test: a query, or a function returning
/// a logical value.
#[inline(never)]
fn negatable(o: Operand, at: usize) -> Result<Logical, Error> {
    match o {
        Operand::Query(q) => Ok(Logical::Exists(q)),
        Operand::Call(c) if c.func.result() == Type::Logical => Ok(Logical::Test(c)),
        Operand::Call(c) => Err(Error::at(
            ErrorKind::Type,
            at,
            format!("the value {}() returns must be compared", c.func.name()),
        )),
        Operand::Literal(_) => Err(Error::at(ErrorKind::Type, at, "a literal must be compared")),
    }
}

#[inline(never)]
fn comparison(
    op: CmpOp,
    left: Operand,
    left_at: usize,
    right: Operand,
    right_at: usize,
) -> Result<Logical, Error> {
    Ok(Logical::Compare(
        op,
        comparable(left, left_at)?,
        comparable(right, right_at)?,
    ))
}

/// An operand of a comparison: a literal, a singular query, or a function
/// returning a value.
fn comparable(o: Operand, at: usize) -> Result<Operand, Error> {
    match o {
        Operand::Literal(_) => Ok(o),
        Operand::Query(q) if q.singular => Ok(Operand::Query(q)),
        Operand::Query(_) => Err(Error::at(
            ErrorKind::Type,
            at,
            "only a singular query can be compared",
        )),
        Operand::Call(c) if c.func.result() == Type::Value => Ok(Operand::Call(c)),
        Operand::Call(c) => Err(Error::at(
            ErrorKind::Type,
            at,
            format!(
                "{}() returns a logical value, which cannot be compared",
                c.func.name()
            ),
        )),
    }
}

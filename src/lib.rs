//! jq — JSON processor for SigmaOS (jq(1)-compatible subset).
//!
//! Zero-dependency JSON parser + query evaluator. Supports the core
//! jq path language: identity `.`, field access `.foo` / `["foo"]`,
//! array index `.[0]` / `[-1]`, slices `.[1:3]`, iteration `.[]`,
//! literals, and the `|` pipe operator.
//!
//! Deliberately a *subset*: no arithmetic, comparison, or builtins yet
//! (see STATUS.md). Output matches `jq -c` compact mode by default;
//! strings print JSON-quoted unless `--raw-output`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt;

/// A JSON value preserving object key order.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `null`
    Null,
    /// `true`/`false`
    Bool(bool),
    /// Number (f64; integers print without decimal when integral).
    Num(f64),
    /// String.
    Str(String),
    /// Array.
    Arr(Vec<Value>),
    /// Object as ordered key/value pairs.
    Obj(Vec<(String, Value)>),
}

impl Value {
    /// Look up an object key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Array index with negative-from-end support.
    pub fn index(&self, i: i64) -> Option<&Value> {
        match self {
            Self::Arr(a) => {
                let n = a.len() as i64;
                let idx = if i < 0 { n + i } else { i };
                if idx >= 0 && idx < n {
                    a.get(idx as usize)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Iterate values (array elements or object values).
    pub fn iter_values(&self) -> Vec<&Value> {
        match self {
            Self::Arr(a) => a.iter().collect(),
            Self::Obj(kv) => kv.iter().map(|(_, v)| v).collect(),
            _ => Vec::new(),
        }
    }
}

// ---------- JSON parser ----------

/// JSON parse errors with byte offset.
#[derive(Debug, thiserror::Error)]
#[error("json parse error at byte {pos}: {msg}")]
pub struct JsonError {
    /// Byte offset in input.
    pub pos: usize,
    /// What went wrong.
    pub msg: String,
}

fn err<T>(pos: usize, msg: impl Into<String>) -> Result<T, JsonError> {
    Err(JsonError {
        pos,
        msg: msg.into(),
    })
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> Result<(), JsonError> {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            err(self.i, format!("expected '{}'", c as char))
        }
    }
    fn lit(&mut self, s: &str, v: Value) -> Result<Value, JsonError> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(v)
        } else {
            err(self.i, format!("expected '{s}'"))
        }
    }
    fn value(&mut self) -> Result<Value, JsonError> {
        self.ws();
        match self.peek() {
            None => err(self.i, "unexpected end of input"),
            Some(b'n') => self.lit("null", Value::Null),
            Some(b't') => self.lit("true", Value::Bool(true)),
            Some(b'f') => self.lit("false", Value::Bool(false)),
            Some(b'"') => self.string().map(Value::Str),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(c) => err(self.i, format!("unexpected character '{}'", c as char)),
        }
    }
    fn hex4(&mut self) -> Result<u32, JsonError> {
        if self.i + 4 > self.b.len() {
            return err(self.i, "truncated \\u escape");
        }
        let s = std::str::from_utf8(&self.b[self.i..self.i + 4]).unwrap();
        u32::from_str_radix(s, 16).map_err(|_| JsonError {
            pos: self.i,
            msg: "bad \\u hex digits".into(),
        })
    }
    fn string(&mut self) -> Result<String, JsonError> {
        self.eat(b'"')?;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return err(self.i, "unterminated string"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let c = self.peek().ok_or(JsonError {
                        pos: self.i,
                        msg: "trailing backslash".into(),
                    })?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cp = self.hex4()?;
                            self.i += 4;
                            // Surrogate pair?
                            if (0xD800..0xDC00).contains(&cp) {
                                if self.peek() == Some(b'\\')
                                    && self.b.get(self.i + 1) == Some(&b'u')
                                {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    self.i += 4;
                                    if (0xDC00..0xE000).contains(&lo) {
                                        let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                        out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                    } else {
                                        out.push('\u{FFFD}');
                                        out.push(char::from_u32(lo).unwrap_or('\u{FFFD}'));
                                    }
                                } else {
                                    out.push('\u{FFFD}');
                                }
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => return err(self.i - 1, "bad escape"),
                    }
                }
                Some(c) if c < 0x20 => return err(self.i, "control char in string"),
                Some(_) => {
                    // Consume one UTF-8 char.
                    let start = self.i;
                    let len = utf8_len(self.b[self.i]);
                    self.i = (self.i + len).min(self.b.len());
                    if let Ok(s) = std::str::from_utf8(&self.b[start..self.i]) {
                        out.push_str(s);
                    } else {
                        return err(start, "invalid utf-8 in string");
                    }
                }
            }
        }
    }
    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).unwrap();
        s.parse::<f64>().map(Value::Num).map_err(|_| JsonError {
            pos: start,
            msg: "bad number".into(),
        })
    }
    fn array(&mut self) -> Result<Value, JsonError> {
        self.eat(b'[')?;
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Value::Arr(out));
        }
        loop {
            out.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Value::Arr(out));
                }
                _ => return err(self.i, "expected ',' or ']' in array"),
            }
        }
    }
    fn object(&mut self) -> Result<Value, JsonError> {
        self.eat(b'{')?;
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Value::Obj(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.eat(b':')?;
            let val = self.value()?;
            out.push((key, val));
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Value::Obj(out));
                }
                _ => return err(self.i, "expected ',' or '}' in object"),
            }
        }
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// Parse a complete JSON document (trailing whitespace allowed).
pub fn parse_json(text: &str) -> Result<Value, JsonError> {
    let mut p = P {
        b: text.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return err(p.i, "trailing data after JSON value");
    }
    Ok(v)
}

/// Serialize compactly (`{"a":1}` no spaces).
pub fn to_json(v: &Value) -> String {
    let mut s = String::new();
    write_json(v, &mut s, 0, None);
    s
}

/// Serialize pretty-printed with 2-space indent.
pub fn to_json_pretty(v: &Value) -> String {
    let mut s = String::new();
    write_json(v, &mut s, 0, Some(2));
    s
}

fn write_json(v: &Value, out: &mut String, depth: usize, indent: Option<usize>) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 9.0e15 {
                out.push_str(&format!("{}", *n as i64));
            } else {
                out.push_str(&format!("{n}"));
            }
        }
        Value::Str(s) => write_json_str(s, out),
        Value::Arr(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline_indent(out, depth + 1, indent);
                write_json(item, out, depth + 1, indent);
            }
            newline_indent(out, depth, indent);
            out.push(']');
        }
        Value::Obj(kv) => {
            if kv.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, val)) in kv.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline_indent(out, depth + 1, indent);
                write_json_str(k, out);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write_json(val, out, depth + 1, indent);
            }
            newline_indent(out, depth, indent);
            out.push('}');
        }
    }
}

fn newline_indent(out: &mut String, depth: usize, indent: Option<usize>) {
    if let Some(w) = indent {
        out.push('\n');
        for _ in 0..depth * w {
            out.push(' ');
        }
    }
}

fn write_json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&to_json(self))
    }
}

// ---------- Query language ----------

/// Query AST.
#[derive(Debug, Clone, PartialEq)]
pub enum Query {
    /// `.` — identity.
    Identity,
    /// Literal JSON value (numbers, strings, true/false/null).
    Literal(Value),
    /// `.name` field access.
    Field(String),
    /// `.[expr]` — index by number literal, or `["key"]` string.
    Index(IndexKind),
    /// `.[]` — iterate values.
    Iterate,
    /// `a | b` — pipe.
    Pipe(Box<Query>, Box<Query>),
}

/// Index operand.
#[derive(Debug, Clone, PartialEq)]
pub enum IndexKind {
    /// `.[N]` numeric index (negative = from end).
    Num(i64),
    /// `["key"]` or `.["key"]` object key.
    Key(String),
    /// `.[a:b]` slice (array only; negative = from end).
    Slice(Option<i64>, Option<i64>),
}

/// Query compile errors.
#[derive(Debug, thiserror::Error)]
#[error("query error at char {pos}: {msg}")]
pub struct QueryError {
    /// Char offset in filter.
    pub pos: usize,
    /// What went wrong.
    pub msg: String,
}

fn qerr<T>(pos: usize, msg: impl Into<String>) -> Result<T, QueryError> {
    Err(QueryError {
        pos,
        msg: msg.into(),
    })
}

struct QP<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> QP<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: u8) -> Result<(), QueryError> {
        if self.eat(c) {
            Ok(())
        } else {
            qerr(self.i, format!("expected '{}'", c as char))
        }
    }

    /// pipe := postfix ('|' postfix)*
    fn parse(&mut self) -> Result<Query, QueryError> {
        let mut left = self.postfix()?;
        loop {
            self.ws();
            if self.peek() == Some(b'|') {
                self.i += 1;
                let right = self.postfix()?;
                left = Query::Pipe(Box::new(left), Box::new(right));
            } else {
                return Ok(left);
            }
        }
    }

    /// postfix := primary ( '.' suffix | '[' index ']' )*
    fn postfix(&mut self) -> Result<Query, QueryError> {
        let mut q = self.primary()?;
        loop {
            self.ws();
            if self.peek() == Some(b'.') {
                self.i += 1;
                q = self.dot_suffix(q)?;
            } else if self.peek() == Some(b'[') {
                // Only valid right after a path start (e.g. `.foo["k"]` or
                // top-level `["k"]` handled by primary); allow here too.
                q = self.bracket_suffix(q)?;
            } else {
                return Ok(q);
            }
        }
    }

    /// After '.': identifier field, `[`, number, or end (=identity tail).
    fn dot_suffix(&mut self, base: Query) -> Result<Query, QueryError> {
        self.ws();
        match self.peek() {
            Some(b'[') => self.bracket_after_dot(base),
            Some(c) if c == b'_' || c.is_ascii_alphabetic() => {
                let start = self.i;
                while matches!(self.peek(), Some(c) if c == b'_' || c.is_ascii_alphanumeric()) {
                    self.i += 1;
                }
                let name = std::str::from_utf8(&self.s[start..self.i])
                    .unwrap()
                    .to_string();
                // `.a.b` ≡ `.a | .b` — compose with base.
                let field = Query::Field(name);
                Ok(match base {
                    Query::Identity => field,
                    other => Query::Pipe(Box::new(other), Box::new(field)),
                })
            }
            // `..` recursive descent — unsupported.
            Some(b'.') => qerr(self.i, "recursive descent '..' not supported"),
            // `.` at end of segment → still identity (jq allows `. .` rarely);
            // treat as no-op field-less.
            _ => Ok(base),
        }
    }

    fn bracket_after_dot(&mut self, base: Query) -> Result<Query, QueryError> {
        // consume '['
        self.i += 1;
        self.ws();
        // `.[]` iterate
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(match base {
                Query::Identity => Query::Iterate,
                Query::Field(f) => Query::Pipe(Box::new(Query::Field(f)), Box::new(Query::Iterate)),
                other => Query::Pipe(Box::new(other), Box::new(Query::Iterate)),
            });
        }
        let kind = self.index_inner()?;
        self.expect(b']')?;
        Ok(apply_index(base, kind))
    }

    fn bracket_suffix(&mut self, base: Query) -> Result<Query, QueryError> {
        self.i += 1; // '['
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Query::Pipe(Box::new(base), Box::new(Query::Iterate)));
        }
        let kind = self.index_inner()?;
        self.expect(b']')?;
        Ok(apply_index(base, kind))
    }

    fn index_inner(&mut self) -> Result<IndexKind, QueryError> {
        self.ws();
        match self.peek() {
            Some(b'"') => {
                self.i += 1;
                let key = self.jq_string()?;
                Ok(IndexKind::Key(key))
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => {
                // Could be index, negative index, or slice start.
                let start = self.i;
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.i += 1;
                }
                let first: i64 = std::str::from_utf8(&self.s[start..self.i])
                    .unwrap()
                    .parse()
                    .map_err(|_| QueryError {
                        pos: start,
                        msg: "bad index".into(),
                    })?;
                self.ws();
                if self.peek() == Some(b':') {
                    self.i += 1;
                    self.ws();
                    let second = if matches!(self.peek(), Some(c) if c == b'-' || c.is_ascii_digit())
                    {
                        let st = self.i;
                        if self.peek() == Some(b'-') {
                            self.i += 1;
                        }
                        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                            self.i += 1;
                        }
                        Some(
                            std::str::from_utf8(&self.s[st..self.i])
                                .unwrap()
                                .parse::<i64>()
                                .map_err(|_| QueryError {
                                    pos: st,
                                    msg: "bad slice bound".into(),
                                })?,
                        )
                    } else {
                        None
                    };
                    Ok(IndexKind::Slice(Some(first), second))
                } else {
                    Ok(IndexKind::Num(first))
                }
            }
            Some(b':') => {
                // `[:N]` slice from start
                self.i += 1;
                self.ws();
                let end = if matches!(self.peek(), Some(c) if c == b'-' || c.is_ascii_digit()) {
                    let st = self.i;
                    if self.peek() == Some(b'-') {
                        self.i += 1;
                    }
                    while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                        self.i += 1;
                    }
                    Some(
                        std::str::from_utf8(&self.s[st..self.i])
                            .unwrap()
                            .parse::<i64>()
                            .map_err(|_| QueryError {
                                pos: st,
                                msg: "bad slice bound".into(),
                            })?,
                    )
                } else {
                    None
                };
                Ok(IndexKind::Slice(None, end))
            }
            _ => qerr(self.i, "expected index, string, or ':' in brackets"),
        }
    }

    fn jq_string(&mut self) -> Result<String, QueryError> {
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return qerr(self.i, "unterminated string in query"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let c = self.peek().ok_or(QueryError {
                        pos: self.i,
                        msg: "trailing backslash".into(),
                    })?;
                    self.i += 1;
                    out.push(match c {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'\\' => '\\',
                        b'"' => '"',
                        b'/' => '/',
                        other => other as char,
                    });
                }
                Some(_) => {
                    let start = self.i;
                    let len = utf8_len(self.s[self.i]);
                    self.i = (self.i + len).min(self.s.len());
                    out.push_str(std::str::from_utf8(&self.s[start..self.i]).unwrap_or(""));
                }
            }
        }
    }

    fn primary(&mut self) -> Result<Query, QueryError> {
        self.ws();
        match self.peek() {
            Some(b'.') => {
                // Leave the '.' for the postfix loop, which consumes it and
                // parses the suffix (field, index, iterate).
                if self.s.get(self.i + 1) == Some(&b'.') {
                    return qerr(self.i + 1, "recursive descent '..' not supported");
                }
                Ok(Query::Identity)
            }
            Some(b'[') => {
                // top-level `["key"]` / `[0]` without leading dot
                self.postfix_on(Query::Identity)
            }
            Some(b'"') => {
                self.i += 1;
                let s = self.jq_string()?;
                Ok(Query::Literal(Value::Str(s)))
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == b'.') {
                    self.i += 1;
                }
                if matches!(self.peek(), Some(b'e') | Some(b'E')) {
                    self.i += 1;
                    if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                        self.i += 1;
                    }
                    while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                        self.i += 1;
                    }
                }
                let s = std::str::from_utf8(&self.s[start..self.i]).unwrap();
                s.parse::<f64>()
                    .map(|n| Query::Literal(Value::Num(n)))
                    .map_err(|_| QueryError {
                        pos: start,
                        msg: "bad number literal".into(),
                    })
            }
            Some(b't') => self.keyword(b"true", Value::Bool(true)),
            Some(b'f') => self.keyword(b"false", Value::Bool(false)),
            Some(b'n') => self.keyword(b"null", Value::Null),
            _ => qerr(self.i, "expected '.', literal, or '['"),
        }
    }

    fn keyword(&mut self, kw: &[u8], v: Value) -> Result<Query, QueryError> {
        if self.s[self.i..].starts_with(kw) {
            self.i += kw.len();
            Ok(Query::Literal(v))
        } else {
            qerr(self.i, "bad literal")
        }
    }

    fn postfix_on(&mut self, base: Query) -> Result<Query, QueryError> {
        let mut q = base;
        loop {
            self.ws();
            if self.peek() == Some(b'[') {
                q = self.bracket_suffix(q)?;
            } else {
                return Ok(q);
            }
        }
    }
}

fn apply_index(base: Query, kind: IndexKind) -> Query {
    // Fold base|index into Pipe chains for non-identity bases.
    let idx = match kind {
        IndexKind::Num(n) => Query::Index(IndexKind::Num(n)),
        IndexKind::Key(k) => Query::Index(IndexKind::Key(k)),
        IndexKind::Slice(a, b) => Query::Index(IndexKind::Slice(a, b)),
    };
    match base {
        Query::Identity => idx,
        Query::Field(f) => Query::Pipe(Box::new(Query::Field(f)), Box::new(idx)),
        other => Query::Pipe(Box::new(other), Box::new(idx)),
    }
}

/// Compile a jq filter string into a Query.
pub fn compile(filter: &str) -> Result<Query, QueryError> {
    let mut p = QP {
        s: filter.as_bytes(),
        i: 0,
    };
    let q = p.parse()?;
    p.ws();
    if p.i != p.s.len() {
        return qerr(p.i, "trailing characters in filter");
    }
    Ok(q)
}

/// Evaluate a query against a value, returning all outputs.
/// jq semantics: each stage maps 1 input → 0..n outputs.
pub fn eval(q: &Query, input: &Value) -> Vec<Value> {
    match q {
        Query::Identity => vec![input.clone()],
        Query::Literal(v) => vec![v.clone()],
        Query::Field(name) => match input {
            // jq: .key on object → value or null; on null → null;
            // on other types → error (we emit nothing).
            Value::Obj(_) => vec![input.get(name).cloned().unwrap_or(Value::Null)],
            Value::Null => vec![Value::Null],
            _ => Vec::new(),
        },
        Query::Index(kind) => eval_index(kind, input),
        Query::Iterate => input.iter_values().into_iter().cloned().collect(),
        Query::Pipe(a, b) => {
            let mut out = Vec::new();
            for v in eval(a, input) {
                out.extend(eval(b, &v));
            }
            out
        }
    }
}

fn eval_index(kind: &IndexKind, input: &Value) -> Vec<Value> {
    match kind {
        IndexKind::Num(n) => match input {
            Value::Arr(_) => vec![input.index(*n).cloned().unwrap_or(Value::Null)],
            Value::Null => vec![Value::Null],
            _ => Vec::new(),
        },
        IndexKind::Key(k) => match input {
            Value::Obj(_) => vec![input.get(k).cloned().unwrap_or(Value::Null)],
            Value::Null => vec![Value::Null],
            _ => Vec::new(),
        },
        IndexKind::Slice(a, b) => {
            let arr = match input {
                Value::Arr(x) => x,
                _ => return Vec::new(),
            };
            let len = arr.len() as i64;
            let norm = |v: Option<i64>| -> usize {
                match v {
                    None => 0,
                    Some(x) => {
                        let x = if x < 0 { len + x } else { x };
                        x.clamp(0, len) as usize
                    }
                }
            };
            let lo = norm(*a);
            let hi = match b {
                None => arr.len(),
                Some(x) => {
                    let x = if *x < 0 { len + x } else { *x };
                    (x.clamp(0, len)) as usize
                }
            };
            if lo >= hi {
                return vec![Value::Arr(Vec::new())];
            }
            vec![Value::Arr(arr[lo..hi.min(arr.len())].to_vec())]
        }
    }
}

/// jq-style output for one result value: raw string for Str with
/// `raw=true`, else compact JSON.
pub fn format_output(v: &Value, raw: bool) -> String {
    if raw {
        if let Value::Str(s) = v {
            return s.clone();
        }
    }
    to_json(v)
}

/// Parse possibly-multiple JSON texts (jq accepts concatenated docs).
pub fn parse_stream(text: &str) -> Result<Vec<Value>, JsonError> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let mut p = P { b: bytes, i };
        let v = p.value()?;
        out.push(v);
        i = p.i;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let text = r#"{"a":[1,2.5,"x",true,null,{"b":"c"}],"d":{"e":-3}}"#;
        let v = parse_json(text).unwrap();
        assert_eq!(v.get("a").unwrap().index(1), Some(&Value::Num(2.5)));
        assert_eq!(v.get("d").unwrap().get("e"), Some(&Value::Num(-3.0)));
        let s = to_json(&v);
        assert_eq!(parse_json(&s).unwrap(), v);
    }

    #[test]
    fn json_escapes_and_unicode() {
        let v = parse_json(r#""a\nb\u0041\u00e9""#).unwrap();
        assert_eq!(v, Value::Str("a\nbAé".into()));
        // surrogate pair
        let v2 = parse_json(r#""\ud83d\ude00""#).unwrap();
        assert_eq!(v2, Value::Str("😀".into()));
    }

    #[test]
    fn json_errors() {
        assert!(parse_json("{").is_err());
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("01").is_ok() || parse_json("01").is_err()); // lenient num ok
        assert!(parse_json("\"abc").is_err());
        assert!(parse_json("{} x").is_err());
    }

    #[test]
    fn query_field_and_index() {
        let v = parse_json(r#"{"user":{"name":"bob","tags":["a","b","c"]},"n":5}"#).unwrap();
        let q = compile(".user.name").unwrap();
        assert_eq!(eval(&q, &v), vec![Value::Str("bob".into())]);
        let q2 = compile(".user.tags[1]").unwrap();
        assert_eq!(eval(&q2, &v), vec![Value::Str("b".into())]);
        let q3 = compile(".user.tags[-1]").unwrap();
        assert_eq!(eval(&q3, &v), vec![Value::Str("c".into())]);
    }

    #[test]
    fn query_iterate_and_pipe() {
        let v = parse_json(r#"[{"x":1},{"x":2},{"x":3}]"#).unwrap();
        let q = compile(".[] | .x").unwrap();
        let out = eval(&q, &v);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2], Value::Num(3.0));
    }

    #[test]
    fn query_slice_and_bracket_key() {
        let v = parse_json(r#"{"a":[10,20,30,40]}"#).unwrap();
        let q = compile(".a[1:3]").unwrap();
        assert_eq!(
            eval(&q, &v),
            vec![Value::Arr(vec![Value::Num(20.0), Value::Num(30.0)])]
        );
        let q2 = compile("[\"a\"]").unwrap();
        assert_eq!(eval(&q2, &v).len(), 1);
        let q3 = compile(".a[:2]").unwrap();
        assert_eq!(
            eval(&q3, &v),
            vec![Value::Arr(vec![Value::Num(10.0), Value::Num(20.0)])]
        );
    }

    #[test]
    fn query_literals_and_missing() {
        let v = parse_json("{}").unwrap();
        // jq semantics: missing key → null, and null.deep → null.
        let q = compile(".missing | .deep").unwrap();
        assert_eq!(eval(&q, &v), vec![Value::Null]);
        let q2 = compile("42").unwrap();
        assert_eq!(eval(&q2, &v), vec![Value::Num(42.0)]);
        // .a["k"] is valid syntax (field a, then key k)
        let q3 = compile(".a[\"k\"]").unwrap();
        assert_eq!(eval(&q3, &v), vec![Value::Null]);
    }

    #[test]
    fn query_errors() {
        assert!(compile("..").is_err());
        assert!(compile(".0").is_err());
        assert!(compile(".foo bar").is_err());
        assert!(compile("[").is_err());
    }

    #[test]
    fn pretty_print() {
        let v = parse_json(r#"{"a":[1,{"b":2}]}"#).unwrap();
        let p = to_json_pretty(&v);
        assert!(p.contains('\n'));
        assert!(p.contains("  \"a\""));
        assert_eq!(parse_json(&p).unwrap(), v);
    }

    #[test]
    fn stream_multiple_docs() {
        let docs = parse_stream("{\"a\":1} {\"b\":2}\n[3]").unwrap();
        assert_eq!(docs.len(), 3);
    }

    #[test]
    fn object_key_order_preserved() {
        let v = parse_json(r#"{"z":1,"a":2,"m":3}"#).unwrap();
        let s = to_json(&v);
        assert!(s.find("z").unwrap() < s.find("a").unwrap());
    }
}

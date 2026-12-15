//! Template parsing.
//!
//! Template scanning reproduces `re.compile("{([^}]+)}").finditer(uri)`;
//! expression parsing reproduces `URIVariable.parse()`.
//!
//! Layout: a `Parsed` owns one copy of the text plus flat vectors of
//! expressions and variables, which refer to the text by byte ranges. Parsing
//! a template therefore costs a handful of allocations in total, not several
//! per variable.

use std::ops::Range;

use pyo3::exceptions::PyIndexError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyString;

use crate::operator::Op;

/// One `varspec` of an expression.
pub struct VarSpec {
    /// Byte range of the name in `Parsed::text`.
    name: Range<u32>,
    /// Interned Python string for fast dict lookups. Created on first use.
    name_py: PyOnceLock<Py<PyString>>,
    pub explode: bool,
    /// `None` when no `:N` modifier was given. Values outside the `i64` range
    /// are clamped. Slicing gives the same result.
    pub prefix: Option<i64>,
    /// The exact Python int when it did not fit in `i64`.
    pub prefix_big: Option<Py<PyAny>>,
}

impl VarSpec {
    fn clone_shifted(&self, py: Python<'_>, shift: u32) -> VarSpec {
        let name_py = PyOnceLock::new();
        if let Some(n) = self.name_py.get(py) {
            let _ = name_py.set(py, n.clone_ref(py));
        }
        VarSpec {
            name: self.name.start - shift..self.name.end - shift,
            name_py,
            explode: self.explode,
            prefix: self.prefix,
            prefix_big: self.prefix_big.as_ref().map(|p| p.clone_ref(py)),
        }
    }
}

/// A parsed expression: the content between `{` and `}`.
pub struct ExprSpec {
    /// Byte range of the expression body (without braces) in the text.
    body: Range<u32>,
    pub op: Op,
    /// Range of this expression's variables in `Parsed::vars`.
    vars: Range<u32>,
    /// Ordered `name -> default` mapping (an extension from an early draft).
    /// Empty, and so unallocated, for nearly every template.
    defaults: Vec<(String, Py<PyString>)>,
}

/// Parsed text: a whole template, or a single `URIVariable`.
pub struct Parsed {
    pub text: String,
    pub exprs: Vec<ExprSpec>,
    vars: Vec<VarSpec>,
}

/// A borrowed view of one expression, used by expansion.
#[derive(Clone, Copy)]
pub struct ExprView<'a> {
    text: &'a str,
    spec: &'a ExprSpec,
    /// This expression's variables only.
    vars: &'a [VarSpec],
}

impl<'a> ExprView<'a> {
    #[inline]
    pub fn op(&self) -> Op {
        self.spec.op
    }
    #[inline]
    pub fn original(&self) -> &'a str {
        &self.text[self.spec.body.start as usize..self.spec.body.end as usize]
    }
    #[inline]
    pub fn vars(&self) -> &'a [VarSpec] {
        self.vars
    }
    #[inline]
    pub fn name(&self, v: &VarSpec) -> &'a str {
        &self.text[v.name.start as usize..v.name.end as usize]
    }
    #[inline]
    pub fn name_py(&self, py: Python<'_>, v: &'a VarSpec) -> &'a Py<PyString> {
        v.name_py.get_or_init(py, || PyString::intern(py, self.name(v)).unbind())
    }
    #[inline]
    pub fn has_defaults(&self) -> bool {
        !self.spec.defaults.is_empty()
    }
    pub fn default_for(&self, name: &str) -> Option<&'a Py<PyString>> {
        self.spec.defaults.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    pub fn defaults(&self) -> &'a [(String, Py<PyString>)] {
        &self.spec.defaults
    }
}

/// A piece of a template: literal text, or an expression.
#[derive(Debug, Clone, Copy)]
pub enum Segment {
    /// Byte range of literal text in the URI.
    Lit(usize, usize),
    /// Byte range of the whole `{...}` match, plus the index of the variable
    /// whose expansion replaces it (`None` if no variable has that text).
    Expr { start: usize, end: usize, var: Option<usize> },
}

/// Find the next `{...}` match at or after `i`, using the rules of the
/// regex `{([^}]+)}`. Returns `(start, end)` of the whole match.
#[inline]
pub fn next_match(b: &[u8], mut i: usize) -> Option<(usize, usize)> {
    while i < b.len() {
        if b[i] == b'{' {
            match b[i + 1..].iter().position(|&c| c == b'}') {
                None => return None, // no `}` anywhere after this point
                Some(0) => {}        // "{}": the regex needs at least one char
                Some(off) => return Some((i, i + off + 2)),
            }
        }
        i += 1;
    }
    None
}

/// Every `{...}` match in `uri`.
pub fn scan_template(uri: &str) -> Vec<(usize, usize)> {
    let b = uri.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some((s, e)) = next_match(b, i) {
        out.push((s, e));
        i = e;
    }
    out
}

/// Build segments for `uri` given the expressions' original texts, mapping
/// each match to the *last* variable with the same text. This mirrors
/// upstream's `dict.update` keyed by `URIVariable.original`.
pub fn build_segments(uri: &str, matches: &[(usize, usize)], originals: &[&str]) -> Vec<Segment> {
    let mut segs = Vec::with_capacity(matches.len() * 2 + 1);
    let mut last = 0;
    for &(s, e) in matches {
        if s > last {
            segs.push(Segment::Lit(last, s));
        }
        let text = &uri[s + 1..e - 1];
        let var = originals.iter().rposition(|o| *o == text);
        segs.push(Segment::Expr { start: s, end: e, var });
        last = e;
    }
    if last < uri.len() {
        segs.push(Segment::Lit(last, uri.len()));
    }
    segs
}

/// Python's `int(s, 10)`, clamped to `i64`, plus the exact int if clamped.
fn parse_prefix(py: Python<'_>, s: &str) -> PyResult<(i64, Option<Py<PyAny>>)> {
    if !s.is_empty() && s.len() <= 18 && s.bytes().all(|c| c.is_ascii_digit()) {
        return Ok((s.parse::<i64>().unwrap(), None));
    }
    // Slow path: whitespace, signs, underscores, non-ASCII digits, huge
    // numbers, invalid input. Let Python decide and raise ValueError.
    let v = py.get_type::<pyo3::types::PyInt>().call1((s, 10))?;
    match v.extract::<i64>() {
        Ok(n) => Ok((n, None)),
        Err(_) => {
            let positive = v.gt(0)?;
            Ok((if positive { i64::MAX } else { i64::MIN }, Some(v.unbind())))
        }
    }
}

/// `URIVariable.parse()` for the body at `text[start..end]`: sets the
/// operator, appends variables to `vars` and records defaults.
fn parse_body(
    py: Python<'_>,
    text: &str,
    start: usize,
    end: usize,
    op: &mut Op,
    vars: &mut Vec<VarSpec>,
    defaults: &mut Vec<(String, Py<PyString>)>,
) -> PyResult<()> {
    let body = &text[start..end];
    let first = body
        .chars()
        .next()
        .ok_or_else(|| PyIndexError::new_err("string index out of range"))?;
    let mut pos = start;
    if let Some(o) = Op::from_char(first) {
        *op = o;
        pos += first.len_utf8();
    }

    loop {
        // One comma-separated item: text[pos..item_end].
        let item_end = text[pos..end].find(',').map(|i| pos + i).unwrap_or(end);
        let item = &text[pos..item_end];

        let (name_part, default_val) = match item.find('=') {
            Some(i) => (&item[..i], Some(&item[i + 1..])),
            None => (item, None),
        };
        let explode = name_part.ends_with('*');
        let mut name = name_part.trim_end_matches('*');

        let mut prefix = None;
        let mut prefix_big = None;
        if let Some(i) = name.find(':') {
            let (value, big) = parse_prefix(py, &name[i + 1..])?;
            prefix = Some(value);
            prefix_big = big;
            name = &name[..i];
        }

        if let Some(d) = default_val {
            if !d.is_empty() {
                let d_py = PyString::new(py, d).unbind();
                if let Some(slot) = defaults.iter_mut().find(|(k, _)| k == name) {
                    slot.1 = d_py;
                } else {
                    defaults.push((name.to_owned(), d_py));
                }
            }
        }

        let name_start = pos as u32;
        vars.push(VarSpec {
            name: name_start..name_start + name.len() as u32,
            name_py: PyOnceLock::new(),
            explode,
            prefix,
            prefix_big,
        });

        if item_end >= end {
            break;
        }
        pos = item_end + 1;
    }
    Ok(())
}

impl Parsed {
    /// Parse a whole template.
    pub fn template(py: Python<'_>, uri: &str) -> PyResult<Parsed> {
        let mut p = Parsed { text: uri.to_owned(), exprs: Vec::new(), vars: Vec::new() };
        let b = uri.as_bytes();
        let mut i = 0;
        while let Some((s, e)) = next_match(b, i) {
            let first_var = p.vars.len() as u32;
            let mut op = Op::Default;
            let mut defaults = Vec::new();
            parse_body(py, uri, s + 1, e - 1, &mut op, &mut p.vars, &mut defaults)?;
            p.exprs.push(ExprSpec {
                body: (s + 1) as u32..(e - 1) as u32,
                op,
                vars: first_var..p.vars.len() as u32,
                defaults,
            });
            i = e;
        }
        Ok(p)
    }

    /// Parse a single expression body (`URIVariable(var)`).
    pub fn single(py: Python<'_>, body: &str) -> PyResult<Parsed> {
        let mut p = Parsed { text: body.to_owned(), exprs: Vec::with_capacity(1), vars: Vec::new() };
        let mut op = Op::Default;
        let mut defaults = Vec::new();
        parse_body(py, body, 0, body.len(), &mut op, &mut p.vars, &mut defaults)?;
        p.exprs.push(ExprSpec { body: 0..body.len() as u32, op, vars: 0..p.vars.len() as u32, defaults });
        Ok(p)
    }

    /// `URIVariable.parse()` called again: appends to the variables, as
    /// upstream does. Only valid for `single` parses.
    pub fn reparse_single(&mut self, py: Python<'_>) -> PyResult<()> {
        let e = &mut self.exprs[0];
        parse_body(py, &self.text, 0, self.text.len(), &mut e.op, &mut self.vars, &mut e.defaults)?;
        e.vars.end = self.vars.len() as u32;
        Ok(())
    }

    #[inline]
    pub fn view(&self, i: usize) -> ExprView<'_> {
        let spec = &self.exprs[i];
        ExprView { text: &self.text, spec, vars: &self.vars[spec.vars.start as usize..spec.vars.end as usize] }
    }

    /// Copy expression `i` into a standalone `single` parse.
    pub fn extract(&self, py: Python<'_>, i: usize) -> Parsed {
        let spec = &self.exprs[i];
        let shift = spec.body.start;
        let vars: Vec<VarSpec> = self.vars[spec.vars.start as usize..spec.vars.end as usize]
            .iter()
            .map(|v| v.clone_shifted(py, shift))
            .collect();
        let n = vars.len() as u32;
        Parsed {
            text: self.view(i).original().to_owned(),
            exprs: vec![ExprSpec {
                body: 0..spec.body.end - shift,
                op: spec.op,
                vars: 0..n,
                defaults: spec.defaults.iter().map(|(k, v)| (k.clone(), v.clone_ref(py))).collect(),
            }],
            vars,
        }
    }

    /// `(start, end)` of the whole `{...}` match of expression `i`.
    #[inline]
    pub fn match_range(&self, i: usize) -> (usize, usize) {
        let b = &self.exprs[i].body;
        (b.start as usize - 1, b.end as usize + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanning_matches_regex() {
        assert_eq!(scan_template("a{b}c"), vec![(1, 4)]);
        assert_eq!(scan_template("{}{a}"), vec![(2, 5)]);
        assert_eq!(scan_template("{{a}"), vec![(0, 4)]);
        assert_eq!(scan_template("{a"), vec![]);
        assert_eq!(scan_template("}{a}}"), vec![(1, 4)]);
        assert_eq!(scan_template("{a}{b}"), vec![(0, 3), (3, 6)]);
    }
}

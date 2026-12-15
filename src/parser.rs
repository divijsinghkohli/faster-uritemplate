//! Template parsing.
//!
//! `scan_template` reproduces `re.compile("{([^}]+)}").finditer(uri)`.
//! `parse_expression` reproduces `URIVariable.parse()`.

use pyo3::exceptions::PyIndexError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyString;

use crate::operator::Op;

/// One `varspec` of an expression.
pub struct VarSpec {
    pub name: String,
    /// Interned Python string for fast dict lookups (hash cached, identity
    /// matches interned dict keys). Created on first use, so compiling a
    /// template does not pay for it.
    name_py: PyOnceLock<Py<PyString>>,
    pub explode: bool,
    /// `None` when no `:N` modifier was given. Values outside the `i64` range
    /// are clamped. Slicing gives the same result.
    pub prefix: Option<i64>,
    /// The exact Python int when it did not fit in `i64` (shown by
    /// `URIVariable.variables`).
    pub prefix_big: Option<Py<PyAny>>,
}

impl VarSpec {
    #[inline]
    pub fn name_py<'a>(&'a self, py: Python<'_>) -> &'a Py<PyString> {
        self.name_py.get_or_init(py, || PyString::intern(py, &self.name).unbind())
    }

    fn clone_ref(&self, py: Python<'_>) -> VarSpec {
        let name_py = PyOnceLock::new();
        if let Some(n) = self.name_py.get(py) {
            let _ = name_py.set(py, n.clone_ref(py));
        }
        VarSpec {
            name: self.name.clone(),
            name_py,
            explode: self.explode,
            prefix: self.prefix,
            prefix_big: self.prefix_big.as_ref().map(|p| p.clone_ref(py)),
        }
    }
}

/// A parsed expression: the content between `{` and `}`.
pub struct ExprSpec {
    pub original: String,
    pub op: Op,
    pub vars: Vec<VarSpec>,
    /// Ordered `name -> default` mapping (an extension from an early draft).
    pub defaults: Vec<(String, Py<PyString>)>,
}

impl ExprSpec {
    pub fn default_for(&self, name: &str) -> Option<&Py<PyString>> {
        self.defaults.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    pub fn clone_ref(&self, py: Python<'_>) -> ExprSpec {
        ExprSpec {
            original: self.original.clone(),
            op: self.op,
            vars: self.vars.iter().map(|v| v.clone_ref(py)).collect(),
            defaults: self
                .defaults
                .iter()
                .map(|(k, v)| (k.clone(), v.clone_ref(py)))
                .collect(),
        }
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

/// Find every `{...}` match. Returns `(start, end)` byte ranges of whole
/// matches, including braces. Equivalent to the regex `{([^}]+)}`.
pub fn scan_template(uri: &str) -> Vec<(usize, usize)> {
    let b = uri.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            match memchr_close(b, i + 1) {
                None => break, // no `}` anywhere after this point: no more matches
                Some(j) if j > i + 1 => {
                    out.push((i, j + 1));
                    i = j + 1;
                    continue;
                }
                Some(_) => {} // "{}": the regex needs at least one char
            }
        }
        i += 1;
    }
    out
}

#[inline]
fn memchr_close(b: &[u8], from: usize) -> Option<usize> {
    b[from..].iter().position(|&c| c == b'}').map(|p| p + from)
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
    let int_type = py.get_type::<pyo3::types::PyInt>();
    let v = int_type.call1((s, 10))?;
    match v.extract::<i64>() {
        Ok(n) => Ok((n, None)),
        Err(_) => {
            let positive = v.gt(0)?;
            Ok((if positive { i64::MAX } else { i64::MIN }, Some(v.unbind())))
        }
    }
}

/// `URIVariable(var)`: parse one expression body.
pub fn parse_expression(py: Python<'_>, original: &str) -> PyResult<ExprSpec> {
    let mut spec = ExprSpec {
        original: original.to_owned(),
        op: Op::Default,
        vars: Vec::with_capacity(4),
        defaults: Vec::new(),
    };
    parse_into(py, &mut spec)?;
    Ok(spec)
}

/// `URIVariable.parse()`: appends to the existing variables, as upstream does.
pub fn parse_into(py: Python<'_>, spec: &mut ExprSpec) -> PyResult<()> {
    // Borrow the text without copying it, and put it back afterwards.
    let original = std::mem::take(&mut spec.original);
    let result = parse_body(py, spec, &original);
    spec.original = original;
    result
}

fn parse_body(py: Python<'_>, spec: &mut ExprSpec, original: &str) -> PyResult<()> {
    let first = original
        .chars()
        .next()
        .ok_or_else(|| PyIndexError::new_err("string index out of range"))?;
    let mut var_list = original;
    if let Some(op) = Op::from_char(first) {
        spec.op = op;
        var_list = &original[first.len_utf8()..];
    }

    for var in var_list.split(',') {
        let (mut name, default_val) = match var.split_once('=') {
            Some((n, d)) => (n, Some(d)),
            None => (var, None),
        };
        let explode = name.ends_with('*');
        name = name.trim_end_matches('*');

        let mut prefix = None;
        let mut prefix_big = None;
        if let Some((n, p)) = name.split_once(':') {
            name = n;
            let (value, big) = parse_prefix(py, p)?;
            prefix = Some(value);
            prefix_big = big;
        }

        if let Some(d) = default_val {
            if !d.is_empty() {
                let d_py = PyString::new(py, d).unbind();
                if let Some(slot) = spec.defaults.iter_mut().find(|(k, _)| k == name) {
                    slot.1 = d_py;
                } else {
                    spec.defaults.push((name.to_owned(), d_py));
                }
            }
        }

        spec.vars.push(VarSpec {
            name: name.to_owned(),
            name_py: PyOnceLock::new(),
            explode,
            prefix,
            prefix_big,
        });
    }
    Ok(())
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

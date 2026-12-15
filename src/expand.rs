//! Variable expansion: a line-by-line equivalent of uritemplate's
//! `URIVariable._string_expansion`, `_label_path_expansion`,
//! `_semi_path_expansion`, `_query_expansion` and `URIVariable.expand`,
//! including their quirks (which values are filtered, how `None` and
//! empty containers behave, and sorted dict keys).
//!
//! Every writer appends to `out` and returns `Ok(true)` when the Python
//! version would return a string, or `Ok(false)` when it would return `None`.
//! On `false` the caller truncates `out` back to where it was.

use std::borrow::Cow;
use std::fmt::Write as _;

use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyBytes, PyComplex, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

use crate::operator::Op;
use crate::parser::ExprView;
use crate::quote::{has_pct_escape, quote_into, SafeSet};

// ---------------------------------------------------------------------------
// Python helpers
// ---------------------------------------------------------------------------

static MUTABLE_MAPPING: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
static SORTED: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
static SLICE: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

fn builtin<'py>(py: Python<'py>, cell: &'static PyOnceLock<Py<PyAny>>, name: &str) -> PyResult<Bound<'py, PyAny>> {
    Ok(cell
        .get_or_try_init(py, || -> PyResult<_> { Ok(py.import("builtins")?.getattr(name)?.unbind()) })?
        .bind(py)
        .clone())
}

/// Iterate a value the way `for v in value` does, with index-based fast
/// paths for exact lists and tuples (no iterator object).
pub enum Items<'py> {
    List(Bound<'py, PyList>, usize),
    Tuple(Bound<'py, PyTuple>, usize),
    Iter(Bound<'py, pyo3::types::PyIterator>),
}

impl<'py> Iterator for Items<'py> {
    type Item = PyResult<Bound<'py, PyAny>>;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Items::List(l, i) => {
                if *i < l.len() {
                    *i += 1;
                    Some(l.get_item(*i - 1))
                } else {
                    None
                }
            }
            Items::Tuple(t, i) => {
                if *i < t.len() {
                    *i += 1;
                    Some(t.get_item(*i - 1))
                } else {
                    None
                }
            }
            Items::Iter(it) => it.next(),
        }
    }
}

#[inline]
pub fn iter_items<'py>(v: &Bound<'py, PyAny>) -> PyResult<Items<'py>> {
    if v.is_exact_instance_of::<PyList>() {
        return Ok(Items::List(v.cast::<PyList>().unwrap().clone(), 0));
    }
    if v.is_exact_instance_of::<PyTuple>() {
        return Ok(Items::Tuple(v.cast::<PyTuple>().unwrap().clone(), 0));
    }
    Ok(Items::Iter(v.try_iter()?))
}

/// Append the decimal form of `n` (what `str(n)` gives).
#[inline]
fn push_i64(out: &mut String, n: i64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut m = n.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (m % 10) as u8;
        m /= 10;
        if m == 0 {
            break;
        }
    }
    if n < 0 {
        out.push('-');
    }
    // SAFETY: ASCII digits only.
    out.push_str(unsafe { std::str::from_utf8_unchecked(&buf[i..]) });
}

/// `list_test`: `isinstance(value, (list, tuple))`.
#[inline]
pub fn list_test(v: &Bound<'_, PyAny>) -> bool {
    v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>()
}

/// `dict_test`: `isinstance(value, (dict, collections.abc.MutableMapping))`.
pub fn dict_test(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    if v.is_instance_of::<PyDict>() {
        return Ok(true);
    }
    // Common scalar types can never be mappings, so skip the ABC check for them.
    if v.is_exact_instance_of::<PyString>()
        || v.is_exact_instance_of::<PyInt>()
        || v.is_exact_instance_of::<PyBool>()
        || v.is_exact_instance_of::<PyFloat>()
        || v.is_exact_instance_of::<PyBytes>()
        || v.is_none()
    {
        return Ok(false);
    }
    let py = v.py();
    let mm = MUTABLE_MAPPING
        .get_or_try_init(py, || -> PyResult<_> {
            Ok(py.import("collections.abc")?.getattr("MutableMapping")?.unbind())
        })?
        .bind(py);
    v.is_instance(mm)
}

/// `is_list_of_tuples(value)[0]`.
pub fn is_list_of_tuples(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    // Same evaluation order as upstream: `not value` first (may raise).
    if !v.is_truthy()? || !list_test(v) {
        return Ok(false);
    }
    for item in iter_items(v)? {
        let item = item?;
        if !item.is_instance_of::<PyTuple>() || item.len()? != 2 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `(k, v)` pairs for the dict branch: the list of tuples as given, or
/// `sorted(value.items())`.
fn items<'py>(v: &Bound<'py, PyAny>, tuples: bool) -> PyResult<Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    let mut out = Vec::new();
    if tuples {
        for item in iter_items(v)? {
            let item = item?;
            out.push((item.get_item(0)?, item.get_item(1)?));
        }
        return Ok(out);
    }
    if let Ok(d) = v.cast::<PyDict>() {
        if d.is_exact_instance_of::<PyDict>() {
            let mut all_str = true;
            for (k, val) in d.iter() {
                all_str &= k.is_exact_instance_of::<PyString>();
                out.push((k, val));
            }
            if all_str && out.iter().all(|(k, _)| k.cast::<PyString>().unwrap().to_str().is_ok()) {
                // Python compares str by code point, which is the same as
                // comparing UTF-8 bytes. Keys are unique, so values are never
                // compared.
                out.sort_unstable_by(|a, b| {
                    let ka = a.0.cast::<PyString>().unwrap().to_str().unwrap();
                    let kb = b.0.cast::<PyString>().unwrap().to_str().unwrap();
                    ka.cmp(kb)
                });
                return Ok(out);
            }
            out.clear();
        }
    }
    // General case: exactly what upstream does.
    let py = v.py();
    let sorted = builtin(py, &SORTED, "sorted")?.call1((v.call_method0("items")?,))?;
    for item in iter_items(&sorted)? {
        let item = item?;
        out.push((item.get_item(0)?, item.get_item(1)?));
    }
    Ok(out)
}

/// `text[:prefix]` with Python slice semantics (code points, negative ok).
#[inline]
fn str_prefix(text: &str, p: i64) -> &str {
    if p == 0 {
        return text;
    }
    let n = if p > 0 {
        if text.is_ascii() {
            return &text[..(p as usize).min(text.len())];
        }
        p as usize
    } else {
        let count = text.chars().count() as i64;
        (count + p).max(0) as usize
    };
    let end = text.char_indices().nth(n).map(|(i, _)| i).unwrap_or(text.len());
    &text[..end]
}

/// For a `str` value, its (prefix-truncated) text without creating a new
/// Python object. `None` for other types, which use `apply_prefix`.
#[inline]
fn str_scalar<'a>(v: &'a Bound<'_, PyAny>, prefix: Option<i64>) -> Option<&'a str> {
    let s = v.cast::<PyString>().ok()?;
    let text = s.to_str().ok()?;
    Some(str_prefix(text, prefix.unwrap_or(0)))
}

/// `Operator.quote` for text already known to be a `str`.
#[inline]
fn op_quote_str(op: Op, text: &str, out: &mut String) {
    if op.keeps_encoded() {
        if has_pct_escape(text.as_bytes()) {
            out.push_str(text);
        } else {
            quote_into(out, text.as_bytes(), SafeSet::RESERVED);
        }
    } else {
        quote_into(out, text.as_bytes(), SafeSet::EMPTY);
    }
}

/// The scalar branch shared by all expansions:
/// `self.operator.quote(value[:prefix] if prefix else value)`.
#[inline]
fn quote_scalar(op: Op, v: &Bound<'_, PyAny>, prefix: Option<i64>, out: &mut String) -> PyResult<()> {
    if let Some(text) = str_scalar(v, prefix) {
        op_quote_str(op, text, out);
        return Ok(());
    }
    match apply_prefix(v, prefix)? {
        Some(p) => op_quote_into(op, &p, out),
        None => op_quote_into(op, v, out),
    }
}

/// `value[:prefix] if prefix else value`. Returns `None` when nothing changes.
fn apply_prefix<'py>(v: &Bound<'py, PyAny>, prefix: Option<i64>) -> PyResult<Option<Bound<'py, PyAny>>> {
    let p = match prefix {
        Some(p) if p != 0 => p,
        _ => return Ok(None),
    };
    if let Ok(s) = v.cast::<PyString>() {
        if let Ok(text) = s.to_str() {
            let n = if p > 0 {
                p as usize
            } else {
                let count = text.chars().count() as i64;
                (count + p).max(0) as usize
            };
            let end = text.char_indices().nth(n).map(|(i, _)| i).unwrap_or(text.len());
            if end == text.len() {
                return Ok(Some(v.clone()));
            }
            return Ok(Some(PyString::new(v.py(), &text[..end]).into_any()));
        }
    }
    let py = v.py();
    let slice = builtin(py, &SLICE, "slice")?.call1((py.None(), p))?;
    Ok(Some(v.get_item(slice)?))
}

/// The text `Operator.quote` works with: `str` as-is, `bytes` decoded
/// (UTF-8, strict), anything else through `str()`.
fn op_text<'a>(v: &'a Bound<'_, PyAny>) -> PyResult<Cow<'a, str>> {
    if let Ok(s) = v.cast::<PyString>() {
        return s.to_cow();
    }
    if v.is_exact_instance_of::<PyInt>() {
        if let Ok(n) = v.extract::<i64>() {
            let mut s = String::new();
            let _ = write!(s, "{n}");
            return Ok(Cow::Owned(s));
        }
    }
    if v.is_exact_instance_of::<PyBool>() {
        return Ok(Cow::Borrowed(if v.is_truthy()? { "True" } else { "False" }));
    }
    if v.is_none() {
        return Ok(Cow::Borrowed("None"));
    }
    if let Ok(b) = v.cast::<PyBytes>() {
        return match std::str::from_utf8(b.as_bytes()) {
            Ok(s) => Ok(Cow::Owned(s.to_owned())),
            Err(_) => {
                // Raise the same UnicodeDecodeError Python would.
                v.call_method0("decode")?;
                unreachable!("decode succeeded on invalid UTF-8")
            }
        };
    }
    let s = v.str()?;
    Ok(Cow::Owned(s.to_cow()?.into_owned()))
}

/// `Operator.quote(value)`.
#[inline]
pub fn op_quote_into(op: Op, v: &Bound<'_, PyAny>, out: &mut String) -> PyResult<()> {
    // Digits and '-' never need encoding, under any operator.
    if v.is_exact_instance_of::<PyInt>() {
        if let Ok(n) = v.extract::<i64>() {
            push_i64(out, n);
            return Ok(());
        }
    }
    let text = op_text(v)?;
    op_quote_str(op, &text, out);
    Ok(())
}

/// Module-level `quote(value, safe)`: `bytes` are quoted raw, `str` is
/// UTF-8 encoded (strict), anything else goes through `str()`.
pub fn mod_quote_into(v: &Bound<'_, PyAny>, safe: SafeSet, out: &mut String) -> PyResult<()> {
    if v.is_exact_instance_of::<PyInt>() {
        if let Ok(n) = v.extract::<i64>() {
            push_i64(out, n);
            return Ok(());
        }
    }
    if let Ok(b) = v.cast::<PyBytes>() {
        quote_into(out, b.as_bytes(), safe);
        return Ok(());
    }
    let text = op_text(v)?;
    quote_into(out, text.as_bytes(), safe);
    Ok(())
}

// ---------------------------------------------------------------------------
// The four expansion algorithms
// ---------------------------------------------------------------------------

enum Shape {
    List,
    Items(bool), // bool: is a list of tuples
    Scalar,
}

#[inline]
fn shape(v: &Bound<'_, PyAny>) -> PyResult<Shape> {
    if v.is_instance_of::<PyString>() {
        return Ok(Shape::Scalar);
    }
    let tuples = is_list_of_tuples(v)?;
    if list_test(v) && !tuples {
        return Ok(Shape::List);
    }
    if tuples || dict_test(v)? {
        return Ok(Shape::Items(tuples));
    }
    Ok(Shape::Scalar)
}

/// `_string_expansion`: default, `+`, `#` and the reserved operators.
pub fn string_expansion(op: Op, _name: &str, v: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>, out: &mut String) -> PyResult<bool> {
    if v.is_none() {
        return Ok(false);
    }
    match shape(v)? {
        Shape::List => {
            for (i, item) in iter_items(v)?.enumerate() {
                if i > 0 {
                    out.push(',');
                }
                op_quote_into(op, &item?, out)?;
            }
        }
        Shape::Items(tuples) => {
            let kv_sep = if explode { '=' } else { ',' };
            for (i, (k, val)) in items(v, tuples)?.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                op_quote_into(op, k, out)?;
                out.push(kv_sep);
                op_quote_into(op, val, out)?;
            }
        }
        Shape::Scalar => quote_scalar(op, v, prefix, out)?,
    }
    Ok(true)
}

/// `_label_path_expansion`: `.` and `/`.
pub fn label_path_expansion(op: Op, _name: &str, v: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>, out: &mut String) -> PyResult<bool> {
    let mut join = op.separator();
    let safe = op.reserved_safe();
    if v.is_none() {
        return Ok(false);
    }
    let scalar_number = v.is_instance_of::<PyString>()
        || v.is_instance_of::<PyInt>()
        || v.is_instance_of::<PyFloat>()
        || v.is_instance_of::<PyComplex>();
    if !scalar_number && v.len()? == 0 {
        return Ok(false);
    }
    match shape(v)? {
        Shape::List => {
            if !explode {
                join = ",";
            }
            let mut n = 0;
            for item in iter_items(v)? {
                let item = item?;
                if item.is_none() {
                    continue;
                }
                if n > 0 {
                    out.push_str(join);
                }
                op_quote_into(op, &item, out)?;
                n += 1;
            }
            Ok(n > 0)
        }
        Shape::Items(tuples) => {
            let kv_sep = if explode { '=' } else { ',' };
            if !explode {
                join = ",";
            }
            let mut n = 0;
            for (k, val) in items(v, tuples)? {
                if val.is_none() {
                    continue;
                }
                if n > 0 {
                    out.push_str(join);
                }
                mod_quote_into(&k, safe, out)?;
                out.push(kv_sep);
                op_quote_into(op, &val, out)?;
                n += 1;
            }
            Ok(n > 0)
        }
        Shape::Scalar => {
            quote_scalar(op, v, prefix, out)?;
            Ok(true)
        }
    }
}

/// `_semi_path_expansion`: `;`.
pub fn semi_path_expansion(op: Op, name: &str, v: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>, out: &mut String) -> PyResult<bool> {
    let join = op.separator();
    let safe = op.reserved_safe();
    if v.is_none() {
        return Ok(false);
    }
    match shape(v)? {
        Shape::List => {
            if explode {
                let mut n = 0;
                for item in iter_items(v)? {
                    let item = item?;
                    if item.is_none() {
                        continue;
                    }
                    if n > 0 {
                        out.push_str(join);
                    }
                    out.push_str(name);
                    out.push('=');
                    mod_quote_into(&item, safe, out)?;
                    n += 1;
                }
                Ok(n > 0)
            } else {
                out.push_str(name);
                out.push('=');
                for (i, item) in iter_items(v)?.enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    mod_quote_into(&item?, safe, out)?;
                }
                Ok(true)
            }
        }
        Shape::Items(tuples) => {
            let pairs = items(v, tuples)?;
            if explode {
                let mut n = 0;
                for (k, val) in pairs {
                    if val.is_none() {
                        continue;
                    }
                    if n > 0 {
                        out.push_str(join);
                    }
                    mod_quote_into(&k, safe, out)?;
                    out.push('=');
                    op_quote_into(op, &val, out)?;
                    n += 1;
                }
            } else {
                out.push_str(name);
                out.push('=');
                let mut n = 0;
                for (k, val) in pairs {
                    if val.is_none() {
                        continue;
                    }
                    if n > 0 {
                        out.push(',');
                    }
                    mod_quote_into(&k, safe, out)?;
                    out.push(',');
                    op_quote_into(op, &val, out)?;
                    n += 1;
                }
            }
            Ok(true)
        }
        Shape::Scalar => {
            if let Some(text) = str_scalar(v, prefix) {
                out.push_str(name);
                if !text.is_empty() {
                    out.push('=');
                    op_quote_str(op, text, out);
                }
                return Ok(true);
            }
            let sliced = apply_prefix(v, prefix)?;
            let val = sliced.as_ref().unwrap_or(v);
            out.push_str(name);
            if val.is_truthy()? {
                out.push('=');
                op_quote_into(op, val, out)?;
            }
            Ok(true)
        }
    }
}

/// `_query_expansion`: `?` and `&`.
pub fn query_expansion(op: Op, name: &str, v: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>, out: &mut String) -> PyResult<bool> {
    if v.is_none() {
        return Ok(false);
    }
    let safe = op.reserved_safe();
    let join = op.separator();
    match shape(v)? {
        Shape::List => {
            if !v.is_truthy()? {
                return Ok(false);
            }
            if explode {
                for (i, item) in iter_items(v)?.enumerate() {
                    if i > 0 {
                        out.push_str(join);
                    }
                    out.push_str(name);
                    out.push('=');
                    op_quote_into(op, &item?, out)?;
                }
            } else {
                out.push_str(name);
                out.push('=');
                for (i, item) in iter_items(v)?.enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    op_quote_into(op, &item?, out)?;
                }
            }
            Ok(true)
        }
        Shape::Items(tuples) => {
            if !v.is_truthy()? {
                return Ok(false);
            }
            let pairs = items(v, tuples)?;
            if explode {
                for (i, (k, val)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(join);
                    }
                    mod_quote_into(k, safe, out)?;
                    out.push('=');
                    op_quote_into(op, val, out)?;
                }
            } else {
                out.push_str(name);
                out.push('=');
                for (i, (k, val)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    mod_quote_into(k, safe, out)?;
                    out.push(',');
                    op_quote_into(op, val, out)?;
                }
            }
            Ok(true)
        }
        Shape::Scalar => {
            out.push_str(name);
            out.push('=');
            if v.is_truthy()? {
                quote_scalar(op, v, prefix, out)?;
            }
            Ok(true)
        }
    }
}

pub type ExpansionFn = fn(Op, &str, &Bound<'_, PyAny>, bool, Option<i64>, &mut String) -> PyResult<bool>;

/// The dispatch in `URIVariable.expand`.
#[inline]
pub fn expansion_for(op: Op) -> ExpansionFn {
    match op {
        Op::PathSegment | Op::LabelWithDotPrefix => label_path_expansion,
        Op::FormStyleQuery | Op::FormStyleQueryContinuation => query_expansion,
        Op::PathStyleParameter => semi_path_expansion,
        _ => string_expansion,
    }
}

// ---------------------------------------------------------------------------
// Variable lookup and whole-expression expansion
// ---------------------------------------------------------------------------

/// Where variable values come from.
pub enum Lookup<'a, 'py> {
    /// Fast path: keyword overrides first, then the positional dict. This is
    /// equivalent to upstream's `var_dict.copy(); update(kwargs); get(name)`
    /// without copying.
    Dicts { kw: Option<&'a Bound<'py, PyDict>>, vd: Option<&'a Bound<'py, PyDict>> },
    /// Any other mapping: call its `.get(name, None)`, as upstream does.
    Generic(Bound<'py, PyAny>),
}

impl<'a, 'py> Lookup<'a, 'py> {
    #[inline]
    pub fn get(&self, py: Python<'py>, name: &Py<PyString>) -> PyResult<Option<Bound<'py, PyAny>>> {
        match self {
            Lookup::Dicts { kw, vd } => {
                let key = name.bind(py);
                if let Some(kw) = kw {
                    if let Some(v) = kw.get_item(key)? {
                        return Ok(Some(v));
                    }
                }
                if let Some(vd) = vd {
                    return vd.get_item(key);
                }
                Ok(None)
            }
            Lookup::Generic(obj) => {
                let v = obj.call_method1("get", (name.bind(py), py.None()))?;
                Ok(if v.is_none() { None } else { Some(v) })
            }
        }
    }

    /// Build the lookup for `URITemplate.expand(var_dict, **kwargs)`,
    /// reproducing `_merge` (including its errors for odd `var_dict` types).
    pub fn merged(py: Python<'py>, var_dict: Option<&'a Bound<'py, PyAny>>, kwargs: Option<&'a Bound<'py, PyDict>>) -> PyResult<Lookup<'a, 'py>> {
        if let Some(vd) = var_dict {
            if let Ok(d) = vd.cast::<PyDict>() {
                if !d.is_empty() {
                    return Ok(Lookup::Dicts { kw: kwargs, vd: Some(d) });
                }
            } else if vd.is_truthy()? {
                let copy = vd.call_method0("copy")?;
                let kw = match kwargs {
                    Some(k) => k.clone(),
                    None => PyDict::new(py),
                };
                copy.call_method1("update", (kw,))?;
                return Ok(Lookup::Generic(copy));
            }
        }
        Ok(Lookup::Dicts { kw: kwargs, vd: None })
    }
}

/// `URIVariable.expand()` for one expression, appending the expansion
/// (possibly empty) to `out`.
#[inline]
pub fn expand_expr(py: Python<'_>, spec: ExprView<'_>, lookup: &Lookup<'_, '_>, out: &mut String) -> PyResult<()> {
    let op = spec.op();
    let f = expansion_for(op);
    let mut count = 0usize;
    for var in spec.vars() {
        let name = spec.name(var);
        let mut value = lookup.get(py, spec.name_py(py, var))?;
        if spec.has_defaults() {
            let falsy = match &value {
                None => true,
                Some(v) => !v.is_truthy()?,
            };
            if falsy {
                let ne_empty = match &value {
                    None => true,
                    Some(v) => v.ne("")?,
                };
                if ne_empty {
                    if let Some(d) = spec.default_for(name) {
                        value = Some(d.bind(py).clone().into_any());
                    }
                }
            }
        } else if let Some(v) = &value {
            // Upstream always evaluates `not value`, which may raise for odd
            // objects (e.g. numpy arrays), even with no defaults.
            if !(v.is_instance_of::<PyString>() || v.is_instance_of::<PyInt>() || v.is_instance_of::<PyList>() || v.is_instance_of::<PyDict>()) {
                if !v.is_truthy()? {
                    v.ne("")?;
                }
            }
        }
        let value = match value {
            None => continue,
            Some(v) if v.is_none() => continue,
            Some(v) => v,
        };
        let mark = out.len();
        out.push_str(if count == 0 { op.variable_prefix() } else { op.separator() });
        if f(op, name, &value, var.explode, var.prefix, out)? {
            count += 1;
        } else {
            out.truncate(mark);
        }
    }
    Ok(())
}

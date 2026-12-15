//! faster_uritemplate._core: the Rust implementation of `uritemplate`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::exceptions::{PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBytes, PyDict, PyList, PyString, PyTuple};

mod expand;
mod operator;
mod parser;
mod quote;

use expand::{expand_expr, Lookup};
use operator::Op;
use parser::{build_segments, scan_template, ExprView, Parsed, Segment};
use quote::SafeSet;

// ---------------------------------------------------------------------------
// Compiled templates and the one-shot cache
// ---------------------------------------------------------------------------

/// A parsed template. Immutable and shareable.
struct Compiled {
    p: Parsed,
    /// `variable_names` as Python strings, built on first use.
    names_py: PyOnceLock<Py<PyList>>,
}

impl Compiled {
    fn new(py: Python<'_>, uri: &str) -> PyResult<Compiled> {
        Ok(Compiled { p: Parsed::template(py, uri)?, names_py: PyOnceLock::new() })
    }

    fn names_py<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let list = self.names_py.get_or_try_init(py, || -> PyResult<_> {
            // Variable names in order of first appearance.
            let mut names: Vec<&str> = Vec::new();
            for i in 0..self.p.exprs.len() {
                let view = self.p.view(i);
                for v in view.vars() {
                    let n = view.name(v);
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
            Ok(PyList::new(py, names)?.unbind())
        })?;
        Ok(list.bind(py).clone())
    }
}

/// FxHash (as used in rustc): much faster than SipHash for short keys.
/// The cache is never exposed to untrusted hashing, so HashDoS is not a concern.
#[derive(Default, Clone, Copy)]
struct FxHasher(u64);

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0xf1357aea2e62a9c5;
        let mut h = self.0;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            h = (h.rotate_left(5) ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(K);
        }
        for &b in chunks.remainder() {
            h = (h.rotate_left(5) ^ b as u64).wrapping_mul(K);
        }
        self.0 = h;
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

type FxBuild = std::hash::BuildHasherDefault<FxHasher>;

const CACHE_LIMIT: usize = 1024;
static CACHE: OnceLock<Mutex<HashMap<String, Arc<Compiled>, FxBuild>>> = OnceLock::new();

/// Parse `uri`, reusing a previous parse of the same string. Parsing is pure,
/// so the cache cannot change results. Only the module-level one-shot
/// functions use it; `URITemplate(uri)` always parses.
fn compiled_cached(py: Python<'_>, uri: &str) -> PyResult<Arc<Compiled>> {
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::default()));
    if let Some(c) = cache.lock().unwrap().get(uri) {
        return Ok(c.clone());
    }
    let c = Arc::new(Compiled::new(py, uri)?);
    let mut map = cache.lock().unwrap();
    if map.len() >= CACHE_LIMIT {
        map.clear();
    }
    map.insert(uri.to_owned(), c.clone());
    Ok(c)
}

/// Render a template whose text is unchanged since parsing: expressions are
/// visited in order and literals are copied from between them.
/// `replace` selects partial-expansion behaviour.
#[inline]
fn render_parsed<'s>(
    py: Python<'_>,
    p: &Parsed,
    view_at: impl Fn(usize) -> ExprView<'s>,
    lookup: &Lookup<'_, '_>,
    replace: bool,
) -> PyResult<String> {
    let text = p.text.as_str();
    let mut out = String::with_capacity(text.len() + 32);
    let mut last = 0;
    for i in 0..p.exprs.len() {
        let (start, end) = p.match_range(i);
        out.push_str(&text[last..start]);
        let mark = out.len();
        expand_expr(py, view_at(i), lookup, &mut out)?;
        if replace && out.len() == mark {
            out.push_str(&text[start..end]);
        }
        last = end;
    }
    out.push_str(&text[last..]);
    Ok(out)
}

/// Render using explicit segments (after `uri` or `variables` was reassigned).
fn render_segments<'s>(
    py: Python<'_>,
    uri: &str,
    segments: &[Segment],
    view_at: impl Fn(usize) -> ExprView<'s>,
    lookup: &Lookup<'_, '_>,
    replace: bool,
) -> PyResult<String> {
    let mut out = String::with_capacity(uri.len() + 32);
    for seg in segments {
        match *seg {
            Segment::Lit(s, e) => out.push_str(&uri[s..e]),
            Segment::Expr { start, end, var } => {
                let mark = out.len();
                if let Some(i) = var {
                    expand_expr(py, view_at(i), lookup, &mut out)?;
                }
                if replace && out.len() == mark {
                    out.push_str(&uri[start..end]);
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Lazily imported Python-side classes
// ---------------------------------------------------------------------------

static OPERATOR_CLS: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
static ORDERED_SET_CLS: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

fn operator_member<'py>(py: Python<'py>, op: Op) -> PyResult<Bound<'py, PyAny>> {
    let cls = OPERATOR_CLS.get_or_try_init(py, || -> PyResult<_> {
        Ok(py.import("faster_uritemplate.variable")?.getattr("Operator")?.unbind())
    })?;
    cls.bind(py).call1((op.value(),))
}

fn ordered_set<'py>(py: Python<'py>, names: Bound<'py, PyList>) -> PyResult<Bound<'py, PyAny>> {
    let cls = ORDERED_SET_CLS.get_or_try_init(py, || -> PyResult<_> {
        Ok(py.import("faster_uritemplate.orderedset")?.getattr("OrderedSet")?.unbind())
    })?;
    cls.bind(py).call1((names,))
}

fn op_from_object(obj: &Bound<'_, PyAny>) -> PyResult<Op> {
    let value = obj.getattr("value")?;
    let s: String = value.extract()?;
    Op::from_value(&s).ok_or_else(|| PyValueError::new_err(format!("{s:?} is not a valid Operator")))
}

fn op_from_value(s: &str) -> PyResult<Op> {
    Op::from_value(s).ok_or_else(|| PyValueError::new_err(format!("{s:?} is not a valid Operator")))
}

// ---------------------------------------------------------------------------
// URIVariable
// ---------------------------------------------------------------------------

#[pyclass(module = "faster_uritemplate.variable", name = "URIVariable", subclass)]
struct URIVariable {
    p: Parsed,
}

impl URIVariable {
    #[inline]
    fn view(&self) -> ExprView<'_> {
        self.p.view(0)
    }

    fn private(&self, f: expand::ExpansionFn, name: &str, value: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>) -> PyResult<Option<String>> {
        let mut out = String::new();
        Ok(if f(self.view().op(), name, value, explode, prefix, &mut out)? { Some(out) } else { None })
    }
}

#[pymethods]
impl URIVariable {
    #[new]
    fn new(py: Python<'_>, var: &str) -> PyResult<Self> {
        Ok(URIVariable { p: Parsed::single(py, var)? })
    }

    #[getter]
    fn original(&self) -> &str {
        &self.p.text
    }

    #[getter]
    fn operator<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        operator_member(py, self.view().op())
    }

    #[setter]
    fn set_operator(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.p.exprs[0].op = op_from_object(value)?;
        Ok(())
    }

    /// `[(name, {"explode": bool, "prefix": int | None}), ...]`
    #[getter]
    fn variables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let view = self.view();
        let list = PyList::empty(py);
        for v in view.vars() {
            let opts = PyDict::new(py);
            opts.set_item("explode", v.explode)?;
            match &v.prefix_big {
                Some(big) => opts.set_item("prefix", big.bind(py))?,
                None => opts.set_item("prefix", v.prefix)?,
            }
            let name = view.name_py(py, v).bind(py).clone().into_any();
            list.append(PyTuple::new(py, [name, opts.into_any()])?)?;
        }
        Ok(list)
    }

    #[getter]
    fn variable_names(&self) -> Vec<&str> {
        let view = self.view();
        view.vars().iter().map(|v| view.name(v)).collect()
    }

    #[getter]
    fn defaults<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        for (k, v) in self.view().defaults() {
            d.set_item(k, v.bind(py))?;
        }
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!("URIVariable({})", self.p.text)
    }

    fn __str__(&self) -> &str {
        &self.p.text
    }

    fn parse(&mut self, py: Python<'_>) -> PyResult<()> {
        self.p.reparse_single(py)
    }

    #[pyo3(signature = (var_dict = None))]
    fn expand<'py>(&self, py: Python<'py>, var_dict: Option<&Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        let original = self.p.text.as_str();
        let vd = match var_dict {
            None => {
                result.set_item(original, original)?;
                return Ok(result);
            }
            Some(v) => v,
        };
        let lookup = match vd.cast::<PyDict>() {
            Ok(d) => Lookup::Dicts { kw: None, vd: Some(d) },
            Err(_) => Lookup::Generic(vd.clone()),
        };
        let mut out = String::new();
        expand_expr(py, self.view(), &lookup, &mut out)?;
        result.set_item(original, out)?;
        Ok(result)
    }

    fn _query_expansion(&self, name: &str, value: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>) -> PyResult<Option<String>> {
        self.private(expand::query_expansion, name, value, explode, prefix)
    }

    fn _label_path_expansion(&self, name: &str, value: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>) -> PyResult<Option<String>> {
        self.private(expand::label_path_expansion, name, value, explode, prefix)
    }

    fn _semi_path_expansion(&self, name: &str, value: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>) -> PyResult<Option<String>> {
        self.private(expand::semi_path_expansion, name, value, explode, prefix)
    }

    fn _string_expansion(&self, name: &str, value: &Bound<'_, PyAny>, explode: bool, prefix: Option<i64>) -> PyResult<Option<String>> {
        self.private(expand::string_expansion, name, value, explode, prefix)
    }
}

// ---------------------------------------------------------------------------
// URITemplate
// ---------------------------------------------------------------------------

#[pyclass(module = "faster_uritemplate.template", name = "URITemplate", subclass)]
struct URITemplate {
    uri: Py<PyString>,
    compiled: Arc<Compiled>,
    /// Set once `.variables` has been accessed (or assigned). From then on,
    /// expansion reads these objects, so mutations such as changing a
    /// variable's `operator` take effect, as they do upstream.
    objs: Option<Vec<Py<URIVariable>>>,
    /// Set after `uri` or `variables` is reassigned: the current text and
    /// its segments, mapped onto the current variables.
    overridden: Option<(String, Vec<Segment>)>,
    names: Option<Py<PyAny>>,
}

impl URITemplate {
    fn from_compiled(py: Python<'_>, uri: &str, compiled: Arc<Compiled>) -> Self {
        URITemplate { uri: PyString::new(py, uri).unbind(), compiled, objs: None, overridden: None, names: None }
    }

    #[inline]
    fn text(&self) -> &str {
        match &self.overridden {
            Some((t, _)) => t,
            None => &self.compiled.p.text,
        }
    }

    fn expand_with(&self, py: Python<'_>, lookup: &Lookup<'_, '_>, replace: bool) -> PyResult<String> {
        let p = &self.compiled.p;
        match (&self.objs, &self.overridden) {
            (None, None) => {
                if p.exprs.is_empty() {
                    return Ok(p.text.clone());
                }
                render_parsed(py, p, |i| p.view(i), lookup, replace)
            }
            (None, Some((text, segs))) => {
                if p.exprs.is_empty() {
                    return Ok(text.clone());
                }
                render_segments(py, text, segs, |i| p.view(i), lookup, replace)
            }
            (Some(objs), ov) => {
                if objs.is_empty() {
                    return Ok(self.text().to_owned());
                }
                let refs: Vec<PyRef<'_, URIVariable>> = objs.iter().map(|o| o.borrow(py)).collect();
                match ov {
                    None => render_parsed(py, p, |i| refs[i].view(), lookup, replace),
                    Some((text, segs)) => render_segments(py, text, segs, |i| refs[i].view(), lookup, replace),
                }
            }
        }
    }

    /// Recompute segments for the current text against the current variables.
    fn resegment(&mut self, py: Python<'_>, text: String) {
        let matches = scan_template(&text);
        let segs = match &self.objs {
            None => {
                let p = &self.compiled.p;
                let originals: Vec<&str> = (0..p.exprs.len()).map(|i| p.view(i).original()).collect();
                build_segments(&text, &matches, &originals)
            }
            Some(objs) => {
                let refs: Vec<PyRef<'_, URIVariable>> = objs.iter().map(|o| o.borrow(py)).collect();
                let originals: Vec<&str> = refs.iter().map(|r| r.p.text.as_str()).collect();
                build_segments(&text, &matches, &originals)
            }
        };
        self.overridden = Some((text, segs));
    }
}

#[pymethods]
impl URITemplate {
    #[new]
    fn new(py: Python<'_>, uri: &Bound<'_, PyString>) -> PyResult<Self> {
        let compiled = Arc::new(Compiled::new(py, &uri.to_cow()?)?);
        Ok(URITemplate { uri: uri.clone().unbind(), compiled, objs: None, overridden: None, names: None })
    }

    #[getter]
    fn uri(&self, py: Python<'_>) -> Py<PyString> {
        self.uri.clone_ref(py)
    }

    #[setter]
    fn set_uri(&mut self, py: Python<'_>, value: &Bound<'_, PyString>) -> PyResult<()> {
        let text = value.to_cow()?.into_owned();
        self.uri = value.clone().unbind();
        self.resegment(py, text);
        Ok(())
    }

    #[getter]
    fn variables<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        if self.objs.is_none() {
            let p = &self.compiled.p;
            let mut objs = Vec::with_capacity(p.exprs.len());
            for i in 0..p.exprs.len() {
                objs.push(Py::new(py, URIVariable { p: p.extract(py, i) })?);
            }
            self.objs = Some(objs);
            // With duplicate expressions, upstream substitutes the expansion
            // of the *last* variable with that text. They only differ once a
            // variable is mutated, which needs these objects, so map now.
            let n = p.exprs.len();
            let has_dupes = (0..n).any(|i| (i + 1..n).any(|j| p.view(i).original() == p.view(j).original()));
            if has_dupes && self.overridden.is_none() {
                let text = self.text().to_owned();
                self.resegment(py, text);
            }
        }
        PyList::new(py, self.objs.as_ref().unwrap().iter().map(|o| o.clone_ref(py)))
    }

    #[setter]
    fn set_variables(&mut self, py: Python<'_>, value: Vec<Py<URIVariable>>) -> PyResult<()> {
        self.objs = Some(value);
        let text = self.text().to_owned();
        self.resegment(py, text);
        Ok(())
    }

    #[getter]
    fn variable_names(&mut self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if self.names.is_none() {
            let set = ordered_set(py, self.compiled.names_py(py)?)?;
            self.names = Some(set.unbind());
        }
        Ok(self.names.as_ref().unwrap().clone_ref(py))
    }

    #[setter]
    fn set_variable_names(&mut self, value: Py<PyAny>) {
        self.names = Some(value);
    }

    fn __repr__(&self) -> String {
        format!("URITemplate(\"{}\")", self.text())
    }

    fn __str__(&self, py: Python<'_>) -> Py<PyString> {
        self.uri.clone_ref(py)
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> Py<PyAny> {
        match other.cast::<URITemplate>() {
            Ok(o) => {
                let eq = o.borrow().text() == self.text();
                eq.into_pyobject(py).unwrap().to_owned().into_any().unbind()
            }
            Err(_) => py.NotImplemented(),
        }
    }

    fn __hash__(&self, py: Python<'_>) -> PyResult<isize> {
        self.uri.bind(py).hash()
    }

    #[pyo3(signature = (var_dict, replace))]
    fn _expand(&self, py: Python<'_>, var_dict: &Bound<'_, PyAny>, replace: bool) -> PyResult<String> {
        let lookup = match var_dict.cast::<PyDict>() {
            Ok(d) => Lookup::Dicts { kw: None, vd: Some(d) },
            Err(_) => Lookup::Generic(var_dict.clone()),
        };
        self.expand_with(py, &lookup, replace)
    }

    #[pyo3(signature = (var_dict = None, **kwargs))]
    fn expand(&self, py: Python<'_>, var_dict: Option<&Bound<'_, PyAny>>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
        let lookup = Lookup::merged(py, var_dict, kwargs)?;
        self.expand_with(py, &lookup, false)
    }

    #[pyo3(signature = (var_dict = None, **kwargs))]
    fn partial(&self, py: Python<'_>, var_dict: Option<&Bound<'_, PyAny>>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<URITemplate> {
        let lookup = Lookup::merged(py, var_dict, kwargs)?;
        let s = self.expand_with(py, &lookup, true)?;
        let compiled = compiled_cached(py, &s)?;
        Ok(URITemplate::from_compiled(py, &s, compiled))
    }
}

// ---------------------------------------------------------------------------
// OrderedSet storage
// ---------------------------------------------------------------------------

/// Storage and core methods for `OrderedSet`. The Python subclass adds the
/// `collections.abc.MutableSet` mixins, as upstream's class does.
#[pyclass(module = "faster_uritemplate.orderedset", name = "OrderedSetBase", subclass)]
struct OrderedSetBase {
    map: Py<PyDict>,
}

#[pymethods]
impl OrderedSetBase {
    #[new]
    #[pyo3(signature = (iterable = None))]
    fn new(py: Python<'_>, iterable: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let map = PyDict::new(py);
        if let Some(it) = iterable {
            for item in it.try_iter()? {
                map.set_item(item?, py.None())?;
            }
        }
        Ok(OrderedSetBase { map: map.unbind() })
    }

    fn __len__(&self, py: Python<'_>) -> usize {
        self.map.bind(py).len()
    }

    fn __contains__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<bool> {
        self.map.bind(py).contains(key)
    }

    fn add(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<()> {
        let m = self.map.bind(py);
        if !m.contains(key)? {
            m.set_item(key, py.None())?;
        }
        Ok(())
    }

    fn discard(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<()> {
        let m = self.map.bind(py);
        if m.contains(key)? {
            m.del_item(key)?;
        }
        Ok(())
    }

    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        // Iterate over a snapshot, so the set may be changed while iterating.
        Ok(self.map.bind(py).keys().into_any().try_iter()?.into_any())
    }

    fn __reversed__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let keys = self.map.bind(py).keys();
        keys.reverse()?;
        Ok(keys.into_any().try_iter()?.into_any())
    }

    #[pyo3(signature = (last = true))]
    fn pop<'py>(&self, py: Python<'py>, last: bool) -> PyResult<Bound<'py, PyAny>> {
        let m = self.map.bind(py);
        let keys = m.keys();
        if keys.is_empty() {
            return Err(PyKeyError::new_err("set is empty"));
        }
        let key = if last { keys.get_item(keys.len() - 1)? } else { keys.get_item(0)? };
        m.del_item(&key)?;
        Ok(key)
    }

    fn __repr__(slf: &Bound<'_, Self>) -> PyResult<String> {
        let py = slf.py();
        let name = slf.get_type().name()?;
        let keys = slf.borrow().map.bind(py).keys();
        if keys.is_empty() {
            Ok(format!("{name}()"))
        } else {
            Ok(format!("{name}({})", keys.repr()?))
        }
    }

    fn __str__(slf: &Bound<'_, Self>) -> PyResult<String> {
        Self::__repr__(slf)
    }

    fn __eq__(slf: &Bound<'_, Self>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let py = slf.py();
        let mine = slf.borrow().map.bind(py).keys();
        if let Ok(o) = other.cast::<OrderedSetBase>() {
            let theirs = o.borrow().map.bind(py).keys();
            return Ok(mine.len() == theirs.len() && mine.eq(theirs)?);
        }
        // Upstream: `not self.isdisjoint(other)`.
        let map = slf.borrow().map.clone_ref(py);
        for value in other.try_iter()? {
            if map.bind(py).contains(value?)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// ---------------------------------------------------------------------------
// Module-level functions
// ---------------------------------------------------------------------------

/// `uritemplate.expand(uri, var_dict=None, **kwargs)`.
#[pyfunction]
#[pyo3(name = "expand", signature = (uri, var_dict = None, **kwargs))]
fn api_expand(py: Python<'_>, uri: &Bound<'_, PyString>, var_dict: Option<&Bound<'_, PyAny>>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
    let c = compiled_cached(py, &uri.to_cow()?)?;
    let lookup = Lookup::merged(py, var_dict, kwargs)?;
    let p = &c.p;
    if p.exprs.is_empty() {
        return Ok(p.text.clone());
    }
    render_parsed(py, p, |i| p.view(i), &lookup, false)
}

/// `uritemplate.partial(uri, var_dict=None, **kwargs)`.
#[pyfunction]
#[pyo3(name = "partial", signature = (uri, var_dict = None, **kwargs))]
fn api_partial(py: Python<'_>, uri: &Bound<'_, PyString>, var_dict: Option<&Bound<'_, PyAny>>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<URITemplate> {
    let c = compiled_cached(py, &uri.to_cow()?)?;
    let lookup = Lookup::merged(py, var_dict, kwargs)?;
    let p = &c.p;
    let out = if p.exprs.is_empty() {
        p.text.clone()
    } else {
        render_parsed(py, p, |i| p.view(i), &lookup, true)?
    };
    let oc = compiled_cached(py, &out)?;
    Ok(URITemplate::from_compiled(py, &out, oc))
}

/// `uritemplate.variables(uri)`.
#[pyfunction]
#[pyo3(name = "variables")]
fn api_variables<'py>(py: Python<'py>, uri: &Bound<'py, PyString>) -> PyResult<Bound<'py, PyAny>> {
    let c = compiled_cached(py, &uri.to_cow()?)?;
    ordered_set(py, c.names_py(py)?)
}

/// `uritemplate.variable.quote(value, safe)`.
#[pyfunction]
#[pyo3(name = "quote")]
fn py_quote(value: &Bound<'_, PyAny>, safe: &Bound<'_, PyAny>) -> PyResult<String> {
    let safe_set = if let Ok(b) = safe.cast::<PyBytes>() {
        SafeSet::from_bytes(b.as_bytes())
    } else {
        SafeSet::from_bytes(safe.cast::<PyString>()?.to_cow()?.as_bytes())
    };
    let mut out = String::new();
    expand::mod_quote_into(value, safe_set, &mut out)?;
    Ok(out)
}

#[pyfunction]
fn is_list_of_tuples<'py>(py: Python<'py>, value: &Bound<'py, PyAny>) -> PyResult<(bool, Bound<'py, PyAny>)> {
    if !value.is_truthy()? {
        return Ok((false, py.None().into_bound(py)));
    }
    if expand::is_list_of_tuples(value)? {
        Ok((true, value.clone()))
    } else {
        Ok((false, py.None().into_bound(py)))
    }
}

#[pyfunction]
fn list_test(value: &Bound<'_, PyAny>) -> bool {
    expand::list_test(value)
}

#[pyfunction]
fn dict_test(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    expand::dict_test(value)
}

#[pyfunction]
#[pyo3(name = "_encode", signature = (value, encoding = "utf-8"))]
fn encode<'py>(value: &Bound<'py, PyAny>, encoding: &str) -> PyResult<Bound<'py, PyAny>> {
    if value.is_instance_of::<PyString>() {
        value.call_method1("encode", (encoding,))
    } else {
        Ok(value.clone())
    }
}

// Operator methods, called by the `Operator` enum in variable.py.

#[pyfunction]
fn op_reserved_characters(value: &str) -> PyResult<&'static str> {
    Ok(op_from_value(value)?.reserved_characters())
}

#[pyfunction]
fn op_expansion_separator(value: &str) -> PyResult<&'static str> {
    Ok(op_from_value(value)?.separator())
}

#[pyfunction]
fn op_variable_prefix(value: &str) -> PyResult<&'static str> {
    Ok(op_from_value(value)?.variable_prefix())
}

#[pyfunction]
fn op_quote(op: &str, value: &Bound<'_, PyAny>) -> PyResult<String> {
    let mut out = String::new();
    expand::op_quote_into(op_from_value(op)?, value, &mut out)?;
    Ok(out)
}

#[pyfunction]
fn op_from_string(s: &str) -> &'static str {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Op::from_char(c).map(Op::value).unwrap_or(""),
        _ => "",
    }
}

#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<URITemplate>()?;
    m.add_class::<URIVariable>()?;
    m.add_class::<OrderedSetBase>()?;
    m.add_function(wrap_pyfunction!(api_expand, m)?)?;
    m.add_function(wrap_pyfunction!(api_partial, m)?)?;
    m.add_function(wrap_pyfunction!(api_variables, m)?)?;
    m.add_function(wrap_pyfunction!(py_quote, m)?)?;
    m.add_function(wrap_pyfunction!(is_list_of_tuples, m)?)?;
    m.add_function(wrap_pyfunction!(list_test, m)?)?;
    m.add_function(wrap_pyfunction!(dict_test, m)?)?;
    m.add_function(wrap_pyfunction!(encode, m)?)?;
    m.add_function(wrap_pyfunction!(op_reserved_characters, m)?)?;
    m.add_function(wrap_pyfunction!(op_expansion_separator, m)?)?;
    m.add_function(wrap_pyfunction!(op_variable_prefix, m)?)?;
    m.add_function(wrap_pyfunction!(op_quote, m)?)?;
    m.add_function(wrap_pyfunction!(op_from_string, m)?)?;
    Ok(())
}

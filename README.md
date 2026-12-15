# faster-uritemplate

A ground-up Rust rewrite of the Python package [`uritemplate`](https://github.com/python-hyper/uritemplate)
(RFC 6570 URI Templates), exposed to Python with the exact same API.

```python
# before
from uritemplate import URITemplate, expand
# after
from faster_uritemplate import URITemplate, expand
```

> Status: work in progress. See the commit history for each step.

## Why `uritemplate`?

### What it is
`uritemplate` is the reference Python implementation of
[RFC 6570](https://www.rfc-editor.org/rfc/rfc6570). It turns templates such as

```
https://api.github.com/repos/{owner}/{repo}/issues{/number}{?state,labels}
```

into concrete URLs. It supports all eight operators (`+ # . / ; ? &`), prefix
modifiers (`{var:3}`), explode (`{list*}`), lists, dicts and partial expansion.

### How commonly it is used
- About **135.6 million downloads per month** on PyPI (pypistats.org, December 2026).
- It is a dependency of `google-api-python-client` (every Google API discovery
  client), `PyGithub`, and many other REST and hypermedia clients. Most Python
  programs that call a Google or GitHub API go through it.

### Why it is slow
It is pure Python and regex-driven, and it allocates one object per variable.
A single `expand()` of a small template costs about **10 µs**, roughly **75×**
the cost of an equivalent `str.format` call. Compiling a template costs about 4 µs.

### No faster version already exists (verified 2026-12-14)
- **GitHub:** a repository search for `uritemplate` across all non-Python
  languages turned up Rust crates (`rust-uritemplate`, `uri-template`, `datta`).
  None of them has Python bindings. Searches for "uritemplate rust" and
  "uritemplate fast" returned nothing.
- **PyPI:** about 18 likely names were probed (`uritemplate-rs`, `fast-uritemplate`,
  `faster-uritemplate`, `ruritemplate`, `puritemplate`, `curitemplate`, …).
  None exist. The only alternatives, `uri-template` and `std-uritemplate`, are
  pure Python and have different APIs.
- **Web search:** no Rust, C or Cython port was found.

Candidates rejected because a fast port already exists:

- `sqlparse` has four Rust ports, all from Oct–Dec 2026.
- `python-dateutil`, `tabulate`, `idna`, `isodate`, `pyasn1`, `pycparser`,
  `Pygments`, `Babel`, `packaging`, `pathspec`, `jmespath`, `croniter`,
  `python-multipart`, `Markdown`, `pypdf` and `jsonpath-ng` are all taken as well.

## Benchmarks

The standard benchmark lives in `bench/`. It uses [pyperf](https://pyperf.readthedocs.io/),
which runs many worker processes, calibrates loop counts and reports mean ±
standard deviation. Every workload uses fixed inputs from `bench/workloads.py`:
real GitHub and Google API templates plus all RFC 6570 operator examples.
Both implementations run in the same environment.

```sh
make bench   # runs both implementations, then writes the table below
```

<!-- BENCH:START -->
Machine: arm, macOS-15.6.1-arm64-arm-64bit-Mach-O, Python 3.13.9 (64-bit). Each number is the pyperf mean ± standard deviation across worker processes.

| Workload | uritemplate 4.2.0 |
|---|---:|
| **compile**: `URITemplate(t)`, per template, 50-template corpus | 2.08 µs ± 29 ns |
| **expand_corpus**: `t.expand(vars)`, per template, 50-template corpus | 5.42 µs ± 77 ns |
| **expand_level1**: `t.expand()` simple `{var}` template | 4.70 µs ± 53 ns |
| **expand_level4**: `t.expand()` all operators, explode, prefix, lists, dicts | 25.30 µs ± 254 ns |
| **expand_oneshot**: `expand(tpl, **vars)` compile + expand (typical usage) | 14.94 µs ± 216 ns |
| **partial**: `t.partial(vars)` with missing variables | 6.20 µs ± 69 ns |
| **variables**: `variables(t)`, per template, 50-template corpus | 2.95 µs ± 30 ns |
| **bulk_100k**: 100,000 one-shot expansions (whole batch) | 1106.31 ms ± 9.01 ms |
<!-- BENCH:END -->

## License
Dual-licensed under BSD-3-Clause or Apache-2.0, the same as upstream. See `NOTICE`.

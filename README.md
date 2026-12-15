# faster-uritemplate

[![CI](https://github.com/divijsinghkohli/faster-uritemplate/actions/workflows/ci.yml/badge.svg)](https://github.com/divijsinghkohli/faster-uritemplate/actions/workflows/ci.yml)
[![PyPI](https://img.shields.io/pypi/v/faster-uritemplate)](https://pypi.org/project/faster-uritemplate/)

A ground-up Rust rewrite of the Python package [`uritemplate`](https://github.com/python-hyper/uritemplate)
(RFC 6570 URI Templates), exposed to Python with the exact same API.

```python
# before
from uritemplate import URITemplate, expand
# after
from faster_uritemplate import URITemplate, expand
```

**Result: 10.7× to 44.5× faster than `uritemplate` 4.2.0 on every benchmarked
operation**, with identical output, verified by upstream's own test suite,
the RFC 6570 conformance suite and differential fuzzing (see below).

## Install

```sh
pip install faster-uritemplate
```

Pre-built wheels for Linux (x86_64, aarch64; glibc and musl), macOS (Intel and
Apple Silicon) and Windows, CPython 3.9 to 3.15. No Rust toolchain needed.

### Speeding up libraries that use `uritemplate`
Most code reaches `uritemplate` through another library such as
`google-api-python-client` or `PyGithub`. To make them use the Rust version
without touching their code, call `patch()` once at startup, **before**
importing them:

```python
import faster_uritemplate
faster_uritemplate.patch()   # `import uritemplate` now loads faster_uritemplate

from googleapiclient.discovery import build  # uses the Rust version
```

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

| Workload | uritemplate 4.2.0 | faster_uritemplate | Speedup |
|---|---:|---:|---:|
| **compile**: `URITemplate(t)`, per template, 50-template corpus | 2.25 µs ± 73 ns | 210 ns ± 3 ns | **10.7×** |
| **expand_corpus**: `t.expand(vars)`, per template, 50-template corpus | 5.73 µs ± 151 ns | 188 ns ± 3 ns | **30.4×** |
| **expand_level1**: `t.expand()` simple `{var}` template | 4.80 µs ± 155 ns | 141 ns ± 7 ns | **34.2×** |
| **expand_level4**: `t.expand()` all operators, explode, prefix, lists, dicts | 25.38 µs ± 209 ns | 750 ns ± 13 ns | **33.9×** |
| **expand_oneshot**: `expand(tpl, **vars)` compile + expand (typical usage) | 14.84 µs ± 138 ns | 564 ns ± 16 ns | **26.3×** |
| **partial**: `t.partial(vars)` with missing variables | 6.17 µs ± 70 ns | 207 ns ± 8 ns | **29.7×** |
| **variables**: `variables(t)`, per template, 50-template corpus | 3.18 µs ± 155 ns | 145 ns ± 2 ns | **21.9×** |
| **bulk_100k**: 100,000 one-shot expansions (whole batch) | 1126.93 ms ± 46.68 ms | 25.32 ms ± 757.87 µs | **44.5×** |
<!-- BENCH:END -->

### Notes on the numbers
- **One-shot calls use a cache.** The module-level `expand()`, `partial()` and
  `variables()` keep a small cache of parsed templates (up to 1,024 entries).
  Parsing has no side effects, so the cache cannot change results.
  `expand_oneshot` and `bulk_100k` reflect that, and real clients such as
  PyGithub and google-api-python-client call `expand()` on the same templates
  over and over.
- **`compile` always parses.** `URITemplate(t)` never uses the cache, so that
  row measures the parser itself.
- **The Python call is part of every timing.** At these sizes the fixed cost of
  calling from Python (argument parsing, building the `**kwargs` dict, creating
  the result `str`) is a large share of the remaining time.

## Correctness

The rewrite has to behave exactly like the original, quirks included. That
covers which values become `None` versus empty, sorted dict keys, defaults,
`%XX` passthrough for `+`/`#`, `int()` parsing of `:N` prefixes, and the
exceptions raised for bad input. Three suites check this, and each one is first
run against the original package (`UT_IMPL=uritemplate`) to show the tests
themselves are right:

1. **Upstream's test suite** (`tests/upstream/`): uritemplate 4.2.0's own
   tests, vendored with only the import changed.
2. **RFC 6570 conformance**: the official
   [uritemplate-test](https://github.com/uri-templates/uritemplate-test)
   fixtures. `tests/test_differential.py` runs every section of every file,
   including the negative tests that upstream never runs, through both
   implementations and compares the results.
3. **Differential fuzzing**: [Hypothesis](https://hypothesis.works/) generates
   templates (all 13 operators, prefixes, explode, defaults, malformed braces,
   arbitrary Unicode) and values (str, bytes, int, bool, float, None, lists,
   tuples, dicts, lists of pairs, non-str keys). It asserts identical results,
   or identical exception types, for `expand`, `partial`, `variables`, `str`,
   `repr`, `hash`, every `URIVariable` method, `Operator` methods and `quote`.
   `tests/test_edge_cases.py` adds targeted cases: generic mappings, mutating
   `variables[i].operator`, reassigning `uri`, odd prefixes and the full
   `OrderedSet` API.

```sh
make test                                  # 1,243 tests
FUZZ_EXAMPLES=25000 make test              # longer fuzzing campaign
UT_IMPL=uritemplate .venv/bin/python -m pytest tests   # validate tests on the original
```

## How it works

| Upstream (pure Python) | faster_uritemplate (Rust, `src/`) |
|---|---|
| `re.finditer("{([^}]+)}")` + one `URIVariable` object per expression | One pass over the bytes (`parser.rs`). One text buffer plus flat expression and variable arrays, with names stored as byte ranges. |
| `urllib.parse.quote` per value | A 128-bit "safe" bitmap with fast copying of safe runs (`quote.rs`) |
| A dict of expansions, then `re.sub` | Expansions written straight into one output `String` (`lib.rs`) |
| `sorted(d.items())`, f-strings, `str.join` | In-place sorting of `str` keys, integers formatted without allocation, lists iterated by index (`expand.rs`) |

Every public name of `uritemplate` exists in `faster_uritemplate` with the same
behaviour: `URITemplate`, `expand`, `partial`, `variables`, and the
`variable`, `template`, `orderedset` and `api` modules. The Python package only
declares the `Operator` enum and type aliases, and every method delegates to
Rust.

**Known differences.** Both are unreachable in normal use:
- Strings containing lone surrogates (`"\ud800"`) passed to `+` or `#`
  expressions together with an existing `%XX` escape raise
  `UnicodeEncodeError`. Upstream returns a string Python cannot encode.
- Mutating the *lists* returned by `URITemplate.variables` or
  `URIVariable.variables` (appending or removing items) does not change the
  template. Mutating the objects in them, such as `.operator`, does.

## Building from source

```sh
python -m venv .venv && .venv/bin/pip install -r requirements-dev.txt
make dev        # builds the extension (needs a Rust toolchain: https://rustup.rs)
make test       # Python suites
make test-rust  # Rust unit tests
make bench      # benchmark both implementations and update the table above
```

## License
Dual-licensed under BSD-3-Clause or Apache-2.0, the same as upstream. See `NOTICE`.

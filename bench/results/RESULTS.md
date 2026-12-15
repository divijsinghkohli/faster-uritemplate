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

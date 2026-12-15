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

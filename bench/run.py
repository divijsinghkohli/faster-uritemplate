"""Standard benchmark for uritemplate implementations.

Usage:
    python bench/run.py --impl uritemplate        -o bench/results/uritemplate.json
    python bench/run.py --impl faster_uritemplate -o bench/results/faster_uritemplate.json

pyperf spawns worker processes, calibrates loop counts, and records mean and
standard deviation. Every timing is reported per operation:
- compile/variables: one template from the corpus
- expand*: one expansion
- bulk_100k: the whole 100,000-expansion batch
"""

import importlib
import os
import sys

import pyperf

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import workloads as W  # noqa: E402


def make_benchmarks(mod):
    URITemplate = mod.URITemplate
    expand = mod.expand
    variables = mod.variables
    corpus = W.CORPUS
    n_corpus = len(corpus)

    def bench_compile(loops):
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            for t in corpus:
                URITemplate(t)
        return pyperf.perf_counter() - t0

    def bench_expand_corpus(loops):
        templates = [URITemplate(t) for t in corpus]
        v = W.CORPUS_VARS
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            for t in templates:
                t.expand(v)
        return pyperf.perf_counter() - t0

    def bench_expand_level1(loops):
        t = URITemplate(W.LEVEL1_TEMPLATE)
        v = W.LEVEL1_VARS
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            t.expand(v)
        return pyperf.perf_counter() - t0

    def bench_expand_level4(loops):
        t = URITemplate(W.LEVEL4_TEMPLATE)
        v = W.LEVEL4_VARS
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            t.expand(v)
        return pyperf.perf_counter() - t0

    def bench_expand_oneshot(loops):
        tpl = W.ONESHOT_TEMPLATE
        v = W.ONESHOT_VARS
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            expand(tpl, **v)
        return pyperf.perf_counter() - t0

    def bench_partial(loops):
        t = URITemplate(W.PARTIAL_TEMPLATE)
        v = W.PARTIAL_VARS
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            t.partial(v)
        return pyperf.perf_counter() - t0

    def bench_variables(loops):
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            for t in corpus:
                variables(t)
        return pyperf.perf_counter() - t0

    bulk_vars = [
        {"owner": f"owner{i % 97}", "repo": f"repo-{i % 89}", "number": i,
         "page": i % 10, "per_page": 100}
        for i in range(W.BULK_N)
    ]

    def bench_bulk(loops):
        tpl = W.BULK_TEMPLATE
        t0 = pyperf.perf_counter()
        for _ in range(loops):
            for v in bulk_vars:
                expand(tpl, v)
        return pyperf.perf_counter() - t0

    return [
        ("compile", bench_compile, n_corpus),
        ("expand_corpus", bench_expand_corpus, n_corpus),
        ("expand_level1", bench_expand_level1, 1),
        ("expand_level4", bench_expand_level4, 1),
        ("expand_oneshot", bench_expand_oneshot, 1),
        ("partial", bench_partial, 1),
        ("variables", bench_variables, n_corpus),
        ("bulk_100k", bench_bulk, 1),
    ]


def add_cmdline_args(cmd, args):
    cmd.extend(("--impl", args.impl))


def main():
    runner = pyperf.Runner(add_cmdline_args=add_cmdline_args)
    runner.argparser.add_argument(
        "--impl", default="uritemplate",
        choices=["uritemplate", "faster_uritemplate"],
    )
    args = runner.parse_args()
    mod = importlib.import_module(args.impl)
    runner.metadata["impl"] = args.impl
    runner.metadata["impl_version"] = getattr(mod, "__version__", "?")
    for name, func, inner in make_benchmarks(mod):
        runner.bench_time_func(f"{name}", func, inner_loops=inner)


if __name__ == "__main__":
    main()

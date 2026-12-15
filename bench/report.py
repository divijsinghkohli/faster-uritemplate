"""Build a comparison table from pyperf result files.

Usage:
    python bench/report.py [--readme]

Reads bench/results/uritemplate.json and, if it exists,
bench/results/faster_uritemplate.json. Writes bench/results/RESULTS.md and,
with --readme, also updates the block between the BENCH markers in README.md.
"""

import os
import platform
import sys

import pyperf

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RESULTS = os.path.join(HERE, "results")
START, END = "<!-- BENCH:START -->", "<!-- BENCH:END -->"

DESCRIPTIONS = {
    "compile": "`URITemplate(t)`, per template, 50-template corpus",
    "expand_corpus": "`t.expand(vars)`, per template, 50-template corpus",
    "expand_level1": "`t.expand()` simple `{var}` template",
    "expand_level4": "`t.expand()` all operators, explode, prefix, lists, dicts",
    "expand_oneshot": "`expand(tpl, **vars)` compile + expand (typical usage)",
    "partial": "`t.partial(vars)` with missing variables",
    "variables": "`variables(t)`, per template, 50-template corpus",
    "bulk_100k": "100,000 one-shot expansions (whole batch)",
}


def fmt_time(seconds):
    if seconds >= 1e-3:
        return f"{seconds * 1e3:.2f} ms"
    if seconds >= 1e-6:
        return f"{seconds * 1e6:.2f} µs"
    return f"{seconds * 1e9:.0f} ns"


def load(name):
    path = os.path.join(RESULTS, f"{name}.json")
    if not os.path.exists(path):
        return None
    return pyperf.BenchmarkSuite.load(path)


def main():
    base = load("uritemplate")
    if base is None:
        sys.exit("bench/results/uritemplate.json not found; run bench/run.py first")
    fast = load("faster_uritemplate")

    meta = base.get_benchmarks()[0].get_metadata()
    lines = [
        f"Machine: {meta.get('cpu_model_name', platform.processor())}, "
        f"{meta.get('platform', platform.platform())}, "
        f"Python {meta.get('python_version', '?')}. "
        "Each number is the pyperf mean ± standard deviation across worker processes.",
        "",
    ]
    if fast is None:
        lines += ["| Workload | uritemplate 4.2.0 |", "|---|---:|"]
    else:
        lines += [
            "| Workload | uritemplate 4.2.0 | faster_uritemplate | Speedup |",
            "|---|---:|---:|---:|",
        ]
    for b in base.get_benchmarks():
        name = b.get_name()
        row = f"| **{name}**: {DESCRIPTIONS.get(name, '')} | {fmt_time(b.mean())} ± {fmt_time(b.stdev())} |"
        if fast is not None:
            try:
                f = fast.get_benchmark(name)
            except KeyError:
                row += " n/a | n/a |"
            else:
                row += f" {fmt_time(f.mean())} ± {fmt_time(f.stdev())} | **{b.mean() / f.mean():.1f}×** |"
        lines.append(row)
    table = "\n".join(lines) + "\n"

    with open(os.path.join(RESULTS, "RESULTS.md"), "w", encoding="utf-8") as fh:
        fh.write(table)
    print(table)

    if "--readme" in sys.argv:
        readme_path = os.path.join(ROOT, "README.md")
        with open(readme_path, encoding="utf-8") as fh:
            readme = fh.read()
        if START in readme and END in readme:
            pre, rest = readme.split(START, 1)
            _, post = rest.split(END, 1)
            readme = f"{pre}{START}\n{table}{END}{post}"
            with open(readme_path, "w", encoding="utf-8") as fh:
                fh.write(readme)


if __name__ == "__main__":
    main()

PY ?= .venv/bin/python

.PHONY: dev test bench bench-baseline bench-faster report

dev:
	$(PY) -m maturin develop --release

test:
	$(PY) -m pytest -q tests

bench-baseline:
	$(PY) bench/run.py --impl uritemplate -o bench/results/uritemplate.json --quiet

bench-faster:
	$(PY) bench/run.py --impl faster_uritemplate -o bench/results/faster_uritemplate.json --quiet

report:
	$(PY) bench/report.py --readme

bench: bench-baseline bench-faster report

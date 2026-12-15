PY ?= .venv/bin/python
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/bin:$(PATH)

.PHONY: dev test bench bench-baseline bench-faster report

dev:
	env -u CONDA_PREFIX VIRTUAL_ENV=$(CURDIR)/.venv $(PY) -m maturin develop --release --uv

test:
	$(PY) -m pytest -q tests

bench-baseline:
	$(PY) bench/run.py --impl uritemplate -o bench/results/uritemplate.json --quiet

bench-faster:
	$(PY) bench/run.py --impl faster_uritemplate -o bench/results/faster_uritemplate.json --quiet

report:
	$(PY) bench/report.py --readme

bench: bench-baseline bench-faster report

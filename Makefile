PY ?= .venv/bin/python
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/bin:$(PATH)

.PHONY: dev test test-rust bench bench-baseline bench-faster report

dev:
	env -u CONDA_PREFIX VIRTUAL_ENV=$(CURDIR)/.venv $(PY) -m maturin develop --release --uv

test:
	$(PY) -m pytest -q tests

# Rust unit tests; links libpython explicitly (the extension itself must not).
PYLIBDIR = $(shell $(PY) -c "import sysconfig;print(sysconfig.get_config_var('LIBDIR'))")
PYLDVER = $(shell $(PY) -c "import sysconfig;print(sysconfig.get_config_var('LDVERSION'))")
test-rust:
	RUSTFLAGS="-C link-arg=-L$(PYLIBDIR) -C link-arg=-lpython$(PYLDVER) -C link-arg=-Wl,-rpath,$(PYLIBDIR)" \
		PYO3_PYTHON=$(CURDIR)/$(PY) cargo test --release --lib

bench-baseline:
	$(PY) bench/run.py --impl uritemplate -o bench/results/uritemplate.json --quiet

bench-faster:
	$(PY) bench/run.py --impl faster_uritemplate -o bench/results/faster_uritemplate.json --quiet

report:
	$(PY) bench/report.py --readme

bench: bench-baseline bench-faster report

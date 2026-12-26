# sDB public-source helper targets.
#
# This repository intentionally does not track downloaded Excel/PDF files or
# generated CSV files. All data output goes under data/, which is gitignored.

PYTHON ?= python3
NPM ?= npm
FRONTEND_PORT ?= 5173
SDB = cargo run --release --locked --quiet --manifest-path cli/Cargo.toml --

.PHONY: setup check check-frontend check-cli check-terms data-fetch data frontend-serve clean-data

setup:
	$(PYTHON) -m venv .venv
	. .venv/bin/activate && python -m pip install -r requirements.txt
	$(NPM) install

check: check-frontend check-cli check-terms

check-frontend:
	$(NPM) run build

check-cli:
	cargo fmt --check --manifest-path cli/Cargo.toml
	cargo clippy --locked --all-targets --manifest-path cli/Cargo.toml -- -D warnings
	cargo test --locked --manifest-path cli/Cargo.toml

check-terms:
	$(PYTHON) -m unittest discover -s scripts -p 'test_*.py'

data-fetch:
	$(SDB) fetch

data:
	$(SDB) build
	$(PYTHON) scripts/build_search_terms.py

frontend-serve:
	@echo "frontend: http://localhost:$(FRONTEND_PORT)"
	$(NPM) run dev -- --host 127.0.0.1 --port $(FRONTEND_PORT)

clean-data:
	rm -rf data

.PHONY: build test fmt lint check

build:
	stellar contract build

test:
	cargo test --workspace

fmt:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets -- -D warnings

check: fmt lint test build

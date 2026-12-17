.PHONY: fmt lint test test-integration build check
fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --locked --all-targets -- -D warnings

test:
	cargo test --locked --bins

test-integration:
	cargo test --locked --test '*'

build:
	cargo build --locked --release

check: lint test test-integration build
	./target/release/pitlane --version

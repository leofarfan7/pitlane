.PHONY: fmt lint test test-integration test-race build check
fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --locked --all-targets -- -D warnings

test:
	cargo test --locked --bins

test-integration:
	cargo test --locked --test '*'

# Bounded repeated contention between real processes.
test-race:
	cargo test --locked --test run -- --ignored --exact repeated_contention_never_overlaps

build:
	cargo build --locked --release

check: lint test test-integration build
	./target/release/pitlane --version

.PHONY: fmt lint lint-sh test test-integration test-race test-recipes build check package
# Distribution target for `make package`. Linux builds use static musl.
TARGET ?= $(shell rustc -vV | sed -n 's/^host: //p' | sed 's/-gnu$$/-musl/')
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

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
RACE_ROUNDS ?= 3
test-race:
	@set -e; i=0; while [ "$$i" -lt "$(RACE_ROUNDS)" ]; do \
		i=$$((i + 1)); echo "Process stress round $$i of $(RACE_ROUNDS)"; \
		cargo test --locked --test run -- --include-ignored; \
	done

build:
	cargo build --locked --release

check: lint test test-integration build
	./target/release/pitlane --version
	python3 tests/contract.py
	python3 tests/migration.py
	python3 tests/distribution.py

# Integration guide recipes in disposable projects. Needs make, npm, pytest,
# pytest-xdist and cargo.
test-recipes: build
	python3 tests/pytest_recipe.py target/release/pitlane

lint-sh:
	shellcheck install.sh scripts/*.sh

# Build, package, smoke-test and install-test one distribution archive.
package:
	cargo build --locked --release --target $(TARGET)
	scripts/package.sh $(TARGET) dist
	scripts/smoke-package.sh dist/$$(scripts/package.sh --stem $(TARGET)).tar.gz $(VERSION)
	scripts/test-install.sh dist v$(VERSION)

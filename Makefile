.PHONY: all build test clean

COUNT := $(shell git rev-list --count HEAD 2>/dev/null || echo 0)
VERSION ?= $(shell awk "BEGIN{printf \"%.2f\", 1.0 + 0.01 * $(COUNT)}")

all: build

build:
	GOTIMESYNC_VERSION=$(VERSION) cargo build --release --manifest-path rust/Cargo.toml
	cp rust/target/release/goTimeSync ./goTimeSync
	go build -ldflags "-s -w -X main.Version=$(VERSION)" -o goTimeSync-client .

test:
	cargo fmt --manifest-path rust/Cargo.toml -- --check
	cargo clippy --manifest-path rust/Cargo.toml --all-targets -- -D warnings
	cargo test --manifest-path rust/Cargo.toml
	go test ./...
	go vet ./...

clean:
	cargo clean --manifest-path rust/Cargo.toml
	rm -f goTimeSync goTimeSync-client

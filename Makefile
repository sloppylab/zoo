# zoo: one entry per thing you do. Rules: docs/rules/rust.md.
.PHONY: check fmt test build serve parity

check:            ## the gate: before every commit
	cargo fmt --check
	cargo clippy --release --all-targets -- -D warnings
	cargo test --release

fmt:
	cargo fmt

test:             ## one test: make test T=name
	cargo test --release $(T)

build:            ## full registry rebuild (network, ~1 h): mixed Python/Rust until the port is done
	./build.sh

serve:
	python3 -I py/serve.py 8765

parity:           ## make parity A=py.db B=rs.db T="models sql/parity/eval_results.sql"
	scripts/parity.sh $(A) $(B) $(T)

# NOVA — compilateur v0.1
# Usage : make help

NOVA   := target/debug/nova
BUILD  := cargo build -p nova-cli
FILE   ?= examples/hello.nova
OUT    ?= /tmp/nova_out

.PHONY: help all build run check test fmt clippy clean demo demo-%

help:
	@echo "Cibles :"
	@echo "  make build      compile le compilateur (cargo)"
	@echo "  make run        compile + exécute \$(FILE)"
	@echo "  make check      vérifie \$(FILE) sans générer de code"
	@echo "  make test       lance toute la suite de tests"
	@echo "  make fmt        formate le code Rust"
	@echo "  make clippy     lint Rust"
	@echo "  make demo       compile + exécute tous les exemples"
	@echo "  make demo-NAME  exécute examples/NAME.nova"
	@echo "  make clean      nettoie target/"
	@echo ""
	@echo "Exemples : $(notdir $(basename $(wildcard examples/*.nova)))"

all: build

build:
	$(BUILD)

run: build
	$(NOVA) build $(FILE) -o $(OUT) && $(OUT)

check: build
	$(NOVA) check $(FILE)

test:
	cargo test --workspace

fmt:
	cargo fmt

clippy:
	cargo clippy --workspace --all-targets

clean:
	cargo clean

demo: build
	@for f in examples/*.nova; do \
		name=$$(basename $$f .nova); \
		echo "=== $$name ==="; \
		$(NOVA) build $$f -o /tmp/nova_demo_$$name && /tmp/nova_demo_$$name; \
		echo "(exit=$$?)"; \
	done

demo-%: build
	$(NOVA) build examples/$*.nova -o /tmp/nova_demo_$* && /tmp/nova_demo_$*

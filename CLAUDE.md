# ix-module

Rust library for the IX module contract.

## Commands

```bash
make fmt            # format with rustfmt
make fmt-check      # verify formatting (CI gate)
make lint           # clippy with -D warnings
make test           # cargo test
make build          # release build
make clean          # cargo clean
make deny           # cargo deny check licenses
make docs           # build documentation with warnings treated as errors
make ci             # fmt-check + lint + test + deny + docs
```

## Safety scaffolding

- `clippy.toml` pins MSRV to `1.88` and caps cognitive complexity / arg count
- `deny.toml` allow-lists licenses and denies unknown registries/git sources
- The crate forbids unsafe code.
- `rustfmt.toml` uses a 100-character width.
- `rust-toolchain.toml` pins to stable + rustfmt + clippy.

## Layout

```
src/lib.rs             # crate root
spec/                  # requirement artifacts
```

## Engineering contracts

- For every change, including tests, documentation, and tooling, apply `/rust-style` and `/specify` alongside these repository rules.
- Apply these standards to every change, including tests, documentation, and tooling.
- Define behavior through typed contracts and domain types that make invalid or ambiguous values difficult to represent. Reuse the owning shared type at interfaces; do not duplicate a wire or persistence shape.
- State the invariants a change relies on and preserve them at module boundaries. Validate caller-controlled data and return explicit, typed failures instead of relying on panic paths or human-readable error text.
- For stateful behavior, define the states, allowed transitions, and outcomes for failure and recovery. Keep stateless behavior stateless; do not add state machinery without a stateful requirement.
- Specify and test success, invalid input, failure, boundary, and recovery behavior where applicable. Tests should assert observable behavior and setup should not mask the failure they are intended to catch.
- Keep requirements, implementation, and tests traceable. Add or update the owning spec before implementing new behavior, link tests to requirement criteria using the repository's established trace convention, and mark implementing code where supported. Do not hand-edit generated test matrices.
- Document public Rust items and keep documentation and tooling aligned with the same contracts as the implementation; do not create a second source of truth.

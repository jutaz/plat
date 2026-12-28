# plat — DXF documents in Rust, with bindings

plat is a ground-up Rust port of the Python
[ezdxf](https://github.com/mozman/ezdxf) library (this fork's `src/ezdxf`),
with native bindings. **ezdxf is the library and the source of truth** —
plat mirrors it behavior-for-behavior, and the parity suite below is what
keeps that claim honest.

- `rust/` — the port (24 crates: document model, math, fonts, render, addons).
  `rust/COVERAGE.md` maps every upstream test module to its Rust parity test
  or a documented, evidenced gap.
- `node/` — the TypeScript/Node.js binding (npm `@jutaz/plat`, napi).
- `tests/test_rust_backend/` — the parity suite: ~2,900 tests comparing the
  Rust crates against the live Python oracle through a JSON bridge.

## Staying synced with ezdxf

Upstream is the `upstream` remote (`mozman/ezdxf`, fetch-only). ezdxf keeps
evolving; pulls are manual and selective, never blind syncs:

1. `git fetch upstream` and merge or cherry-pick what you want.
2. Run the enforcers and fix what reddens:
   - full Python suite: `pytest tests`
   - parity gate: the command in `.github/workflows/rust-parity.yml`
   - `cargo test --workspace`
   - Node binding: `npm test` in `node/`
3. Record the synced upstream version here.

Currently synced to upstream **v1.5.0b1** (commit `5e3dc6c95`). The parity suite is the mechanism:
any upstream behavior change that isn't mirrored in Rust shows up as a red
parity test.

## Bindings

| Target | Package | Status |
|---|---|---|
| Node.js | `@jutaz/plat` | 0.1.0, local + CI builds, not published |
| future (e.g. WASM) | `@jutaz/plat-<platform>` | naming convention only, nothing started |

Python needs no binding: ezdxf itself is the Python API.

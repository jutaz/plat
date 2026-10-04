# dxf-node spike

Minimal Node.js binding over the Rust `dxf_doc::Drawing` (crate `rust/crates/dxf-node`, napi v3, sync only, LINE only).

## API (see `index.d.ts`)
- `loadDxf(bytes: Uint8Array): DxfDocument`, `newDxf(version?: string): DxfDocument`
- `DxfDocument`: `writeString()`, `entityCount()`, `entities(): EntityInfo[]`, `addLine(layer, start, end): handle`
- `EntityInfo { dxftype, handle, attribsJson }`
- Errors are `napi::Error` whose message is the Python exception name (`PyErr` Display, e.g. `OSError`, `DXFStructureError`).

## Build and test (from repo root, no npm)
```sh
node/spike/build.sh                  # cargo build -p dxf-node + index.d.ts + copy .so -> node/spike/dxf_node.node
node --test node/spike/spike.test.mts
```
`index.d.ts`: `napi-build` does not emit it. `napi-derive` writes JSON type fragments when `NAPI_TYPE_DEF_TMP_FOLDER` is set; `gen-dts.mts` (30 lines) assembles them, standing in for `@napi-rs/cli`. `dxf_node.node` is git-ignored.

## MVP still needs
- Owned object model: entity handles/proxies (`doc.modelspace().addLine(...)`, entity getters/setters) instead of a document-level `addLine`; today entities are looked up by handle only and the `Drawing` is owned by one JS object (no `Send` problem hit, as methods run on the JS thread).
- Error mapping: a typed error class / `code` per `PyErr` (currently `code` is always `GenericFailure`, message is the name only, no detail). Garbage input currently reports `OSError`.
- Attribs typing: replace `attribsJson` with per-entity typed objects (Vec3 tuples, enums); input validation for more entity types and dxfattribs; layouts, blocks, tables, header.
- Distribution: `@napi-rs/cli` prebuilds (linux/macOS/windows, arm64), `package.json`, release profile, generated loader `index.js`, Buffer/async file APIs.
- CI: build + `node --test` job, d.ts drift check.

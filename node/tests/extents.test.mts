import assert from "node:assert/strict";
import { test } from "node:test";
import { addon, assertBox, expected, loadFixture, reload } from "./helpers.mts";

test("per-entity extents match the oracle", () => {
  const checked = new Set<string>();
  for (const [dxftype, want] of Object.entries(expected.extents_per_type)) {
    const doc = loadFixture();
    const ents = doc.modelspace().entities();
    const keep = expected.modelspace.findLastIndex((e) => e.dxftype === dxftype);
    ents.forEach((e, i) => i !== keep && e.delete());
    assertBox(doc.extents(), want, dxftype);
    checked.add(dxftype);
  }
  assert.ok(checked.size >= 8, [...checked].join());
});

test("modelspace extents match the oracle", () => {
  const doc = loadFixture();
  assertBox(doc.extents(), expected.extents.Model, "Model");
  assertBox(doc.extents("Model"), expected.extents.Model, "Model(named)");
  assertBox(doc.modelspace().extents(), expected.extents.Model, "Model(proxy)");
});

test("paper layout extents match the oracle", () => {
  const doc = loadFixture();
  assertBox(doc.extents("Layout1"), expected.extents.Layout1, "Layout1");
  assertBox(doc.layout("Layout1").extents(), expected.extents.Layout1, "Layout1(proxy)");
});

test("empty layout gives the empty box", () => {
  const box = addon.newDxf().extents();
  assert.ok(box.min.every((v) => v === Infinity));
});

test("extents follow edits and survive a reload", () => {
  const doc = addon.newDxf();
  const msp = doc.modelspace();
  msp.addLine([-1, -2], [3, 4]);
  const far = msp.addLine([0, 0], [10, 1]);
  assertBox(doc.extents(), { min: [-1, -2, 0], max: [10, 4, 0] }, "initial");
  far.setAttrib("end", [20, 1, 0]);
  assertBox(doc.extents(), { min: [-1, -2, 0], max: [20, 4, 0] }, "edited");
  assertBox(reload(doc).extents(), { min: [-1, -2, 0], max: [20, 4, 0] }, "reloaded");
  far.delete();
  assertBox(doc.extents(), { min: [-1, -2, 0], max: [3, 4, 0] }, "deleted");
});

test("extents resolve block inserts", () => {
  const doc = addon.newDxf();
  doc.addBlock("B").addLine([0, 0], [2, 0]);
  doc.modelspace().addInsert("B", [10, 10]);
  assertBox(doc.extents(), { min: [10, 10, 0], max: [12, 10, 0] }, "insert");
});

test("unknown layout", () => {
  assert.throws(() => addon.newDxf().extents("Nope"), /^Error: KeyError:/);
});

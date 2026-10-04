import assert from "node:assert/strict";
import { test } from "node:test";
import { addon, expected, loadFixture, reload } from "./helpers.mts";

const handles = (ents: { handle: string }[]) => ents.map((e) => e.handle);

for (const [selector, want] of Object.entries(expected.query)) {
  test(`oracle selector ${selector}`, () => {
    const doc = loadFixture();
    assert.ok(want.length > 0);
    assert.deepEqual(handles(doc.query(selector)), handles(want));
    assert.deepEqual(handles(doc.modelspace().query(selector)), handles(want));
    assert.deepEqual(handles(doc.query(selector, "Model")), handles(want));
    assert.deepEqual(doc.query(selector).map((e) => e.dxftype), want.map((e) => e.dxftype));
  });
}

test("wildcard and multi-type selectors", () => {
  const doc = loadFixture();
  assert.equal(doc.query("*").length, expected.modelspace.length);
  const circlesAndLines = expected.modelspace.filter((e) => ["LINE", "CIRCLE"].includes(e.dxftype));
  assert.deepEqual(handles(doc.query("LINE CIRCLE")), handles(circlesAndLines));
});

test("queries are scoped to the layout", () => {
  const doc = loadFixture();
  assert.equal(doc.query("LINE", "Layout1").length, expected.paper.filter((e) => e.dxftype === "LINE").length);
  assert.equal(doc.layout("Layout1").query("*").length, expected.paper.length);
  assert.deepEqual(doc.query("*", "BOX").map((e) => e.dxftype), expected.block_box_types);
});

test("no match gives an empty array", () => {
  const doc = loadFixture();
  assert.deepEqual(doc.query("HATCH"), []);
  assert.deepEqual(doc.query('*[layer=="Nope"]'), []);
});

test("query results are live proxies", () => {
  const doc = loadFixture();
  const [wall] = doc.query('LINE[layer=="Walls"]');
  wall.setAttrib("layer", "Moved");
  assert.equal(doc.query('LINE[layer=="Walls"]').length, 1);
  assert.equal(doc.query('LINE[layer=="Moved"]').length, 1);
});

test("query sees entities added or deleted later, and after reload", () => {
  const doc = addon.newDxf();
  const msp = doc.modelspace();
  const a = msp.addLine([0, 0], [1, 1], { layer: "A" });
  msp.addCircle([0, 0], 1, { layer: "A" });
  assert.equal(doc.query('*[layer=="A"]').length, 2);
  a.delete();
  assert.equal(doc.query('*[layer=="A"]').length, 1);
  assert.equal(reload(doc).query("CIRCLE").length, 1);
});

test("selector and layout errors", () => {
  const doc = loadFixture();
  assert.throws(() => doc.query("LINE["), /^Error: ParseException:/);
  assert.throws(() => doc.query("[["), /^Error: ParseException:/);
  assert.throws(() => doc.query("LINE", "Nope"), /^Error: KeyError:/);
});

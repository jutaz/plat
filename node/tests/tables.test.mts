import assert from "node:assert/strict";
import { test } from "node:test";
import { addon, assertAttribsCover, expected, loadFixture, reload } from "./helpers.mts";

test("fixture layers match the oracle", () => {
  const doc = loadFixture();
  assert.deepEqual(doc.layerNames(), expected.layer_names);
  for (const [name, want] of Object.entries(expected.layers)) {
    assertAttribsCover(doc.layer(name), want, name);
  }
});

test("fixture linetype and style match the oracle", () => {
  const doc = loadFixture();
  assert.equal(doc.linetype(expected.linetype.name).description, expected.linetype.description);
  assert.ok(doc.linetypeNames().includes(expected.linetype.name));
  assert.equal(doc.style(expected.style.name).font, expected.style.font);
  assert.ok(doc.styleNames().includes(expected.style.name));
});

test("layers: add, get (case-insensitive), set, reload", () => {
  const doc = addon.newDxf();
  assert.ok(doc.layerNames().includes("0"));
  doc.addLayer("Walls", { color: 3, linetype: "Continuous", lineweight: 25 });
  assert.equal(doc.layer("walls").name, "Walls");
  assert.equal(doc.layer("Walls").color, 3);
  doc.setLayerAttrib("Walls", "color", 5);
  assert.equal(doc.tableEntry("layer", "Walls").color, 5);
  assert.equal(reload(doc).layer("Walls").color, 5);
});

test("layer errors", () => {
  const doc = addon.newDxf();
  doc.addLayer("Walls");
  assert.throws(() => doc.layer("Nope"), /^Error: DXFTableEntryError:/);
  assert.throws(() => doc.addLayer("Walls"), /^Error: DXFTableEntryError:/);
  assert.throws(() => doc.addLayer("Bad", { color: 999 }), /^Error: DXFValueError:/);
  assert.throws(() => doc.setLayerAttrib("Walls", "nope", 1), /^Error: DXFAttributeError:/);
});

test("linetypes: add, get, set, reload", () => {
  const doc = addon.newDxf();
  doc.addLinetype("DASHED", { pattern: [0.75, 0.5, -0.25], description: "Dashed" });
  assert.ok(doc.linetypeNames().includes("DASHED"));
  assert.equal(doc.linetype("dashed").description, "Dashed");
  assert.ok(doc.linetype("DASHED").pattern.length >= 3);
  doc.setLinetypeAttrib("DASHED", "description", "Changed");
  assert.equal(reload(doc).tableEntry("LTYPE", "DASHED").description, "Changed");
  assert.throws(() => doc.linetype("Nope"), /^Error: DXFTableEntryError:/);
});

test("styles: add, get, set, reload", () => {
  const doc = addon.newDxf();
  doc.addStyle("Arial", { font: "Arial.ttf", height: 2 });
  assert.equal(doc.style("arial").font, "Arial.ttf");
  doc.setStyleAttrib("Arial", "height", 3.5);
  assert.equal(reload(doc).style("Arial").height, 3.5);
  assert.throws(() => doc.addStyle("NoFont", {}), /^Error: TypeError:/);
  assert.throws(() => doc.style("Nope"), /^Error: DXFTableEntryError:/);
});

test("generic table lookup", () => {
  const doc = addon.newDxf();
  assert.equal(doc.tableEntry("APPID", "ACAD").name, "ACAD");
  assert.throws(() => doc.tableEntry("NOPE", "x"), /^Error: KeyError:/);
});

test("entities may use a freshly added layer, linetype and style", () => {
  const doc = addon.newDxf();
  doc.addLayer("L1", { color: 1 });
  doc.addLinetype("DOTS", { pattern: [0.2, 0, -0.2] });
  doc.addStyle("Mono", { font: "mono.ttf" });
  const text = doc.modelspace().addText("x", [0, 0], { layer: "L1", style: "Mono" });
  const line = doc.modelspace().addLine([0, 0], [1, 1], { layer: "L1", linetype: "DOTS" });
  const back = reload(doc);
  assert.equal(back.entity(text.handle).attribs.style, "Mono");
  assert.equal(back.entity(line.handle).attribs.linetype, "DOTS");
});

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { addon, expected, fixtureBytes, loadFixture, reload } from "./helpers.mts";

test("fixture file matches the oracle digest", () => {
  assert.equal(createHash("sha256").update(fixtureBytes).digest("hex"), expected.fixture_sha256);
});

test("load reports layouts like the oracle", () => {
  assert.deepEqual(loadFixture().layouts(), expected.layouts);
});

test("newDxf defaults to R2018 with Model and Layout1", () => {
  const doc = addon.newDxf();
  assert.deepEqual(doc.layouts(), ["Model", "Layout1"]);
  assert.equal(doc.header("$ACADVER"), "AC1032");
  assert.equal(doc.modelspace().entities().length, 0);
});

test("newDxf honours the version and rejects unknown ones", () => {
  assert.equal(addon.newDxf("R2000").header("$ACADVER"), "AC1015");
  assert.throws(() => addon.newDxf("R9"), /^Error: DXFVersionError:/);
});

test("write -> reload keeps layouts, entity counts and handles", () => {
  const doc = loadFixture();
  const again = reload(doc);
  assert.deepEqual(again.layouts(), expected.layouts);
  assert.deepEqual(
    again.modelspace().entities().map((e) => e.handle),
    expected.modelspace.map((e) => e.handle),
  );
  assert.equal(again.layout("Layout1").entities().length, expected.paper.length);
});

test("a second write -> reload cycle keeps the same entities and attribs", () => {
  const first = reload(loadFixture());
  const second = reload(first);
  const snap = (d: typeof first) => d.modelspace().entities().map((e) => [e.dxftype, e.handle, e.attribs]);
  assert.deepEqual(snap(second), snap(first));
});

test("load rejects garbage", () => {
  assert.throws(() => addon.loadDxf(new TextEncoder().encode("garbage")), /Error/);
});

test("header read, write and errors", () => {
  const doc = loadFixture();
  for (const [name, value] of Object.entries(expected.header)) {
    assert.deepEqual(doc.header(name), value, name);
  }
  doc.setHeader("$INSUNITS", 6);
  assert.equal(doc.header("$INSUNITS"), 6);
  doc.setHeader("$EXTMIN", [1.5, 2.5, 3.5]);
  assert.deepEqual(doc.header("$EXTMIN"), [1.5, 2.5, 3.5]);
  assert.equal(reload(doc).header("$INSUNITS"), 6);
  assert.throws(() => doc.header("$NOPE"), /^Error: DXFKeyError:/);
  assert.throws(() => doc.setHeader("$NOPE", 1), /^Error: DXFKeyError:/);
  assert.throws(() => doc.setHeader("$INSUNITS", "x"), /^Error: DXFValueError:/);
});

test("layout lookup, addLayout and addBlock", () => {
  const doc = addon.newDxf();
  assert.equal(doc.layout("Layout1").name, "Layout1");
  assert.throws(() => doc.layout("Nope"), /^Error: KeyError:/);
  assert.equal(doc.addLayout("Sheet2").name, "Sheet2");
  assert.deepEqual(doc.layouts(), ["Model", "Layout1", "Sheet2"]);
  assert.throws(() => doc.addLayout("Sheet2"), /^Error: DXFValueError:/);
  assert.equal(doc.addBlock("B", [1, 2]).name, "B");
  assert.throws(() => doc.addBlock("B"), /^Error: DXFTableEntryError:/);
});

test("load -> writeString is byte-identical to the oracle with fixed metadata", () => {
  const want = readFileSync(new URL("roundtrip.dxf", import.meta.url), "utf8");
  const got = loadFixture().writeString();
  assert.equal(createHash("sha256").update(got).digest("hex"), expected.roundtrip_sha256);
  assert.equal(got, want);
});

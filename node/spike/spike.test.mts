import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";
import type * as Api from "./index.d.ts";

const addon = createRequire(import.meta.url)("./dxf_node.node") as typeof Api;

const dxf = (pairs: Array<[number, string | number]>) => pairs.map(([c, v]) => `${c}\n${v}`).join("\n") + "\n";

const SAMPLE = dxf([
  [0, "SECTION"], [2, "HEADER"], [9, "$ACADVER"], [1, "AC1027"], [9, "$HANDSEED"], [5, "FFFF"], [0, "ENDSEC"],
  [0, "SECTION"], [2, "ENTITIES"],
  [0, "LINE"], [5, "A1"], [8, "walls"], [10, 0], [20, 0], [30, 0], [11, 10], [21, 0], [31, 0],
  [0, "LINE"], [5, "A2"], [8, "walls"], [10, 10], [20, 0], [30, 0], [11, 10], [21, 5], [31, 0],
  [0, "ENDSEC"],
  [0, "EOF"],
]);

const load = (text: string) => addon.loadDxf(new TextEncoder().encode(text));

test("load reports entities with types and handles", () => {
  const doc = load(SAMPLE);
  assert.equal(doc.entityCount(), 2);
  const ents = doc.entities();
  assert.deepEqual(ents.map((e) => e.dxftype), ["LINE", "LINE"]);
  assert.deepEqual(ents.map((e) => e.handle), ["A1", "A2"]);
  assert.equal(JSON.parse(ents[0].attribsJson).layer, "walls");
});

test("addLine, writeString and reload keep the new entity", () => {
  const doc = load(SAMPLE);
  const handle = doc.addLine("new", [1, 2, 3], [4, 5]);
  assert.match(handle, /^[0-9A-F]+$/);
  assert.equal(doc.entityCount(), 3);

  const reloaded = load(doc.writeString());
  assert.equal(reloaded.entityCount(), 3);
  const added = reloaded.entities().find((e) => e.handle === handle);
  assert.ok(added);
  assert.equal(added.dxftype, "LINE");
  const attribs = JSON.parse(added.attribsJson);
  assert.equal(attribs.layer, "new");
  assert.deepEqual(attribs.start, [1, 2, 3]);
  assert.deepEqual(attribs.end, [4, 5, 0]);
});

test("newDxf starts empty and round-trips", () => {
  const doc = addon.newDxf();
  assert.equal(doc.entityCount(), 0);
  doc.addLine("0", [0, 0], [1, 1]);
  assert.equal(load(doc.writeString()).entityCount(), 1);
});

test("errors carry the Python exception name", () => {
  assert.throws(() => load("garbage"), /DXFStructureError|ValueError|Error/);
  assert.throws(() => addon.newDxf().addLine("0", [1], [2, 3]), /ValueError/);
});

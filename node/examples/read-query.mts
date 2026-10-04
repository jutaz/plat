import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import type * as Dxf from "../index.d.ts";

const dxf = createRequire(import.meta.url)("../dxf_node.node") as typeof Dxf;

const doc = dxf.loadDxf(readFileSync(new URL("../tests/fixture.dxf", import.meta.url)));
const msp = doc.modelspace();

console.log("version:", doc.header("$ACADVER"));
console.log("layouts:", doc.layouts());
console.log("layers:", doc.layerNames());

const counts: Record<string, number> = {};
for (const e of msp.entities()) {
  counts[e.dxftype] = (counts[e.dxftype] ?? 0) + 1;
}
console.log("modelspace entity counts:", counts);

const walls = doc.query('LINE[layer=="Walls"]');
for (const line of walls) {
  console.log(line.handle, line.attribs.start, "->", line.attribs.end);
}
assert.ok(walls.length > 0);
assert.ok(walls.every((e) => e.dxftype === "LINE"));

assert.throws(() => doc.layout("Nope"), /^Error: KeyError:/);
console.log("read-query ok");

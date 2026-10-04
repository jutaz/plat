import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import type * as Dxf from "../index.d.ts";

const dxf = createRequire(import.meta.url)("../dxf_node.node") as typeof Dxf;

const doc = dxf.newDxf("R2018");
doc.addLayer("Walls", { color: 1 });

const msp = doc.modelspace();
msp.addLine([0, 0], [10, 0], { layer: "Walls" });
msp.addLine([10, 0], [10, 5], { layer: "Walls", color: 3 });
const circle = msp.addCircle([5, 2.5], 1.5, { layer: "Walls" });
msp.addText("hello", [0, -2], { height: 1 });

const out = "/tmp/out.dxf";
writeFileSync(out, doc.writeString());

const back = dxf.loadDxf(readFileSync(out));
assert.equal(back.query("LINE").length, 2);
assert.deepEqual(back.entity(circle.handle).attribs.center, [5, 2.5, 0]);
console.log(`wrote ${out}:`, back.modelspace().entities().map((e) => e.dxftype));
console.log("create-write ok");

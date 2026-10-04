import assert from "node:assert/strict";
import { createRequire } from "node:module";
import type * as Dxf from "../index.d.ts";

const dxf = createRequire(import.meta.url)("../dxf_node.node") as typeof Dxf;

const doc = dxf.newDxf("R2018");
doc.addLayer("Dims", { color: 1 });
const msp = doc.modelspace();

msp.addLwPolyline([[0, 0], [6, 0], [6, 4], [0, 4]], { closed: true });
msp.addHatch({
  color: 2,
  fill: { kind: "pattern", name: "ANSI31", scale: 0.5 },
  paths: [{ kind: "polyline", points: [[0, 0], [6, 0], [6, 4], [0, 4]] }],
});
const width = msp.addLinearDim([3, -2], [0, 0], [6, 0], { layer: "Dims" });
msp.addAlignedDim([6, 0], [6, 4], 1.5, { layer: "Dims" });
msp.addMultileader([[3, 2], [8, 6]], { content: { text: "Slab", charHeight: 0.5 } });

width.color = 5;
width.lineweight = 25;

const back = dxf.loadDxf(new TextEncoder().encode(doc.writeString()));
const types = back.modelspace().entities().map((e) => e.dxftype);
assert.deepEqual(types, ["LWPOLYLINE", "HATCH", "DIMENSION", "DIMENSION", "MULTILEADER"]);
assert.equal(back.entity(width.handle).color, 5);
console.log(types.join(", "));
console.log("dims-hatch-mleader ok");

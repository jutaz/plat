import assert from "node:assert/strict";
import { createRequire } from "node:module";
import type * as Dxf from "../index.d.ts";

const dxf = createRequire(import.meta.url)("../dxf_node.node") as typeof Dxf;

const doc = dxf.newDxf();
doc.addLayer("Site", { color: 5, linetype: "Continuous" });
console.log("layers:", doc.layerNames());
console.log("Site:", doc.layer("Site"));
assert.throws(() => doc.layer("Missing"), /^Error: DXFTableEntryError:/);

const msp = doc.modelspace();
msp.addLine([0, 0], [4, 3], { layer: "Site" });
msp.addCircle([10, 0], 2, { layer: "Site" });
const box = doc.extents();
console.log("extents:", box);
assert.deepEqual(box.min, [0, -2, 0]);
assert.deepEqual(box.max, [12, 3, 0]);

console.log("$ACADVER:", doc.header("$ACADVER"), "$INSUNITS:", doc.header("$INSUNITS"));
doc.setHeader("$INSUNITS", 4);
assert.equal(doc.header("$INSUNITS"), 4);
console.log("tables-extents ok");

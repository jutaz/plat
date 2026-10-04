import assert from "node:assert/strict";
import { test } from "node:test";
import { addon, assertAttribsCover, expected, loadFixture, reload } from "./helpers.mts";

test("fixture modelspace matches the oracle entity by entity", () => {
  const ents = loadFixture().modelspace().entities();
  assert.deepEqual(ents.map((e) => e.dxftype), expected.modelspace.map((e) => e.dxftype));
  assert.deepEqual(ents.map((e) => e.handle), expected.modelspace.map((e) => e.handle));
  ents.forEach((e, i) => assertAttribsCover(e.attribs, expected.modelspace[i].attribs, `${e.dxftype}#${e.handle}`));
});

test("fixture paper layout matches the oracle", () => {
  const ents = loadFixture().layout("Layout1").entities();
  assert.deepEqual(ents.map((e) => e.dxftype), expected.paper.map((e) => e.dxftype));
  ents.forEach((e, i) => assertAttribsCover(e.attribs, expected.paper[i].attribs, e.dxftype));
});

test("fixture block contents", () => {
  const doc = loadFixture();
  assert.deepEqual(doc.layout("BOX").entities().map((e) => e.dxftype), expected.block_box_types);
});

test("every builder produces the oracle's attribs", () => {
  const doc = addon.newDxf();
  const msp = doc.modelspace();
  doc.addLayer("Walls");
  doc.addBlock("BOX");
  const walls = { layer: "Walls" };
  const made = [
    msp.addLine([0, 0], [10, 0], walls),
    msp.addCircle([5, 5], 2, walls),
    msp.addArc([0, 0], 3, 10, 90, walls),
    msp.addPoint([4, 5], walls),
    msp.addEllipse([0, 10], [4, 0, 0], { ratio: 0.5 }),
    msp.addText("hello", [1, 2], { height: 2.5, layer: "Walls" }),
    msp.addMtext("multi", [3, 4], { charHeight: 1.5, layer: "Walls" }),
    msp.addLwPolyline([[0, 0], [4, 0], [4, 3]], { closed: true, layer: "Walls" }),
    msp.addSpline([[0, 0, 0], [1, 1, 0], [2, 0, 0]]),
    msp.addInsert("BOX", [20, 20]),
    msp.addSolid([[0, 0], [1, 0], [0, 1], [1, 1]]),
    msp.addTrace([[0, 0], [1, 0], [0, 1], [1, 1]]),
    msp.add3dFace([[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]),
  ];
  assert.deepEqual(made.map((e) => e.dxftype), [
    "LINE", "CIRCLE", "ARC", "POINT", "ELLIPSE", "TEXT", "MTEXT", "LWPOLYLINE", "SPLINE", "INSERT", "SOLID", "TRACE", "3DFACE",
  ]);
  assert.equal(new Set(made.map((e) => e.handle)).size, made.length);
  const line = made[0].attribs;
  assert.deepEqual([line.start, line.end, line.layer], [[0, 0, 0], [10, 0, 0], "Walls"]);
  assert.deepEqual(made[5].attribs.insert, [1, 2, 0]);
  assert.equal(made[6].attribs.text, "multi");
  assert.equal(made[7].attribs.flags, 1);
  assert.equal(made[7].attribs.points.length, 3);
  assert.equal(made[9].attribs.name, "BOX");
});

test("builder options: colour, linetype, scale", () => {
  const doc = addon.newDxf();
  doc.addLinetype("DASHED", { pattern: [0.75, 0.5, -0.25] });
  const msp = doc.modelspace();
  const line = msp.addLine([0, 0], [1, 1], { color: 3, linetype: "DASHED" });
  assert.equal(line.attribs.color, 3);
  assert.equal(line.attribs.linetype, "DASHED");
  doc.addBlock("B");
  const ins = msp.addInsert("B", [0, 0], { xscale: 2, rotation: 45 });
  assert.equal(ins.attribs.xscale, 2);
  assert.equal(ins.attribs.rotation, 45);
});

test("entities added to a paper layout and a block stay out of modelspace", () => {
  const doc = addon.newDxf();
  const block = doc.addBlock("B");
  block.addLine([0, 0], [1, 1]);
  doc.layout("Layout1").addPoint([1, 1]);
  assert.equal(doc.modelspace().entities().length, 0);
  assert.equal(doc.layout("Layout1").entities().length, 1);
  assert.equal(block.entities().length, 1);
});

test("setAttrib edits are visible through every proxy and survive a reload", () => {
  const doc = addon.newDxf();
  const line = doc.modelspace().addLine([0, 0], [3, 4]);
  line.setAttrib("layer", "Walls");
  line.setAttrib("end", [1, 2, 3]);
  const other = doc.entity(line.handle);
  assert.equal(other.attribs.layer, "Walls");
  assert.deepEqual(other.attribs.end, [1, 2, 3]);
  const again = reload(doc).entity(line.handle);
  assert.equal(again.attribs.layer, "Walls");
  assert.deepEqual(again.attribs.end, [1, 2, 3]);
});

test("setAttrib errors", () => {
  const line = addon.newDxf().modelspace().addLine([0, 0], [1, 1]);
  assert.throws(() => line.setAttrib("nope", 1), /^Error: DXFAttributeError:/);
  assert.throws(() => line.setAttrib("color", "x"), /^Error: ValueError:/);
});

test("delete removes the entity and it stays gone after reload", () => {
  const doc = addon.newDxf();
  const msp = doc.modelspace();
  const a = msp.addLine([0, 0], [1, 1]);
  const b = msp.addLine([0, 0], [2, 2]);
  a.delete();
  assert.deepEqual(msp.entities().map((e) => e.handle), [b.handle]);
  assert.throws(() => a.dxftype, /^Error: AttributeError:/);
  assert.throws(() => a.delete(), /^Error: AttributeError:/);
  assert.throws(() => reload(doc).entity(a.handle), /^Error: KeyError:/);
  assert.deepEqual(reload(doc).modelspace().entities().map((e) => e.handle), [b.handle]);
});

test("new entities survive write -> reload with their attribs", () => {
  const doc = loadFixture();
  const circle = doc.modelspace().addCircle([1, 2, 3], 4.5, { layer: "Doors", color: 2 });
  const back = reload(doc).entity(circle.handle);
  assert.equal(back.dxftype, "CIRCLE");
  assert.deepEqual(back.attribs.center, [1, 2, 3]);
  assert.equal(back.attribs.radius, 4.5);
  assert.equal(back.attribs.layer, "Doors");
  assert.equal(back.attribs.color, 2);
  assert.equal(reload(doc).modelspace().entities().length, expected.modelspace.length + 1);
});

test("argument and document errors", () => {
  const doc = addon.newDxf();
  const msp = doc.modelspace();
  assert.throws(() => msp.addLine([1], [2, 3]), /^Error: ValueError:/);
  assert.throws(() => msp.addSolid([[0, 0]]), /^Error: ValueError:/);
  assert.throws(() => doc.layout("Nope").addLine([0, 0], [1, 1]), /^Error: KeyError:/);
  assert.throws(() => doc.entity("FFFF"), /^Error: KeyError:/);
  assert.throws(() => msp.addEllipse([0, 0], [1, 0, 0], { ratio: 1.5 }), /^Error: DXFValueError:/);
  assert.throws(() => addon.newDxf("R12").modelspace().addLwPolyline([[0, 0]]), /^Error: DXFVersionError:/);
});

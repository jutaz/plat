import assert from "node:assert/strict";
import { test } from "node:test";
import { addon, assertAttribsCover, expected, loadFixture, reload } from "./helpers.mts";

const oracle = (type: string) => expected.builders.entities.filter((e) => e.dxftype === type);
const near = (a: number[], b: number[]) => a.forEach((v, i) => assert.ok(Math.abs(v - b[i]) < 1e-9, `${a} vs ${b}`));

test("fixture Builders layout matches the oracle", () => {
  const ents = loadFixture().layout(expected.builders.layout).entities();
  assert.deepEqual(ents.map((e) => e.dxftype), expected.builders.entities.map((e) => e.dxftype));
  assert.deepEqual(ents.map((e) => e.handle), expected.builders.entities.map((e) => e.handle));
  const keys = ["layer", "dimtype", "dimstyle", "text", "defpoint", "defpoint4", "color", "solid_fill", "pattern_name", "content_type"];
  ents.forEach((e, i) => {
    const want = Object.fromEntries(Object.entries(expected.builders.entities[i].attribs).filter(([k]) => keys.includes(k)));
    assertAttribsCover(e.attribs, want, `${e.dxftype}#${e.handle}`);
  });
});

function build() {
  const doc = addon.newDxf();
  doc.addLayer("Walls");
  doc.addLayer("Doors");
  const lay = doc.addLayout("Builders");
  const linear = lay.addLinearDim([3, 2], [0, 0], [6, 0], { layer: "Walls" });
  const radius = lay.addRadiusDim([0, 0], { mpoint: [3, 4] });
  const hatch = lay.addHatch({
    color: 2,
    layer: "Doors",
    paths: [{ kind: "polyline", points: [[0, 0], [4, 0], [4, 3], [0, 3]], closed: true }],
  });
  const mleader = lay.addMultileader([[5, 5], [9, 8]], { content: { text: "note" } });
  return { doc, lay, linear, radius, hatch, mleader };
}

test("builders reproduce the oracle's dims, hatch and multileader", () => {
  const { lay, linear, radius, hatch, mleader } = build();
  assert.deepEqual(lay.entities().map((e) => e.dxftype), ["DIMENSION", "DIMENSION", "HATCH", "MULTILEADER"]);
  assert.equal(new Set(lay.entities().map((e) => e.handle)).size, 4);

  const [wl, wr] = oracle("DIMENSION").map((e) => e.attribs);
  for (const [got, want] of [[linear, wl], [radius, wr]] as const) {
    assert.equal(got.attribs.dimtype, want.dimtype);
    assert.equal(got.attribs.layer, want.layer);
    assert.equal(got.attribs.text, "<>");
    assert.match(got.attribs.geometry, /^\*D\d+$/);
  }
  near(linear.attribs.defpoint, wl.defpoint);
  near(radius.attribs.defpoint4, wr.defpoint4);
  near(radius.attribs.defpoint, wr.defpoint);

  const wh = oracle("HATCH")[0].attribs;
  assertAttribsCover(hatch.attribs, { layer: wh.layer, color: wh.color, solid_fill: wh.solid_fill, pattern_name: wh.pattern_name }, "HATCH");
  assert.equal(mleader.attribs.content_type, oracle("MULTILEADER")[0].attribs.content_type);
});

test("all dimension builders return DIMENSION / ARC_DIMENSION entities", () => {
  const lay = addon.newDxf().modelspace();
  const made = [
    lay.addAlignedDim([0, 0], [3, 4], 1),
    lay.addAngularDim2L([3, 3], [[0, 0], [5, 0]], [[0, 0], [0, 5]]),
    lay.addAngularDim3P([3, 3], [0, 0], [5, 0], [0, 5]),
    lay.addAngularDimCra([0, 0], 5, 0, 90, 2),
    lay.addArcDim3P([3, 3], [0, 0], [5, 0], [0, 5]),
    lay.addArcDimCra([0, 0], 5, 0, 90, 2),
    lay.addDiameterDim([0, 0], { mpoint: [3, 4] }),
    lay.addDiameterDim2P([0, 0], [0, 4]),
    lay.addOrdinateDim([5, 3], [1, 2], 1),
  ];
  assert.deepEqual(made.map((e) => e.dxftype), [
    "DIMENSION", "DIMENSION", "DIMENSION", "DIMENSION", "ARC_DIMENSION", "ARC_DIMENSION", "DIMENSION", "DIMENSION", "DIMENSION",
  ]);
  assert.equal(made[8].attribs.dimtype, 6 | 32 | 64);
});

test("builder errors carry the oracle's kind", () => {
  const lay = addon.newDxf().modelspace();
  assert.throws(() => lay.addOrdinateDim([1, 1], [1, 1], 2), /^Error: DXFValueError:/);
  assert.throws(() => lay.addRadiusDim([0, 0]), /^Error: ValueError:/);
  assert.throws(() => lay.addMultileader([[0, 0]]), /^Error: ValueError:/);
  assert.throws(() => lay.addHatch({ fill: { kind: "bogus" } }), /^Error: ValueError:/);
});

test("pattern/gradient hatch with edge paths", () => {
  const lay = addon.newDxf().modelspace();
  const h = lay.addHatch({
    fill: { kind: "pattern", name: "ANSI31", scale: 2 },
    paths: [{ kind: "edge", edges: [{ kind: "line", start: [0, 0], end: [2, 0] }, { kind: "arc", center: [1, 0], radius: 1, startAngle: 0, endAngle: 180 }] }],
  });
  assert.equal(h.attribs.pattern_name, "ANSI31");
  const g = lay.addHatch({ fill: { kind: "gradient", name: "LINEAR" } });
  assert.equal(g.dxftype, "HATCH");
});

test("builders survive writeString -> reload", () => {
  const { doc, lay, linear, hatch, mleader } = build();
  const lay2 = reload(doc).layout("Builders");
  assert.deepEqual(lay2.entities().map((e) => e.dxftype), lay.entities().map((e) => e.dxftype));
  assert.deepEqual(lay2.entities().map((e) => e.handle), lay.entities().map((e) => e.handle));
  assert.equal(lay2.entities()[0].attribs.layer, "Walls");
  assert.deepEqual(lay2.entities()[0].attribs.defpoint, linear.attribs.defpoint);
  assert.equal(lay2.entities()[2].attribs.color, hatch.attribs.color);
  assert.equal(lay2.entities()[3].attribs.content_type, mleader.attribs.content_type);
});

test("typed attrib accessors", () => {
  const doc = addon.newDxf();
  doc.addLayer("Walls");
  const e = doc.modelspace().addLine([0, 0], [1, 1]);
  assert.deepEqual([e.layer, e.color, e.linetype, e.lineweight, e.linetypeScale, e.transparency, e.isVisible, e.trueColor], ["0", 256, "BYLAYER", -1, 1, 0, true, null]);

  e.layer = "Walls";
  e.color = 3;
  e.linetype = "DASHED";
  e.trueColor = 0xff8000;
  e.lineweight = 25;
  e.linetypeScale = 2.5;
  e.transparency = 0.5;
  e.isVisible = false;

  const back = reload(doc).entity(e.handle);
  assert.deepEqual([back.layer, back.color, back.linetype, back.trueColor, back.lineweight, back.linetypeScale, back.isVisible], ["Walls", 3, "DASHED", 0xff8000, 25, 2.5, false]);
  assert.ok(Math.abs(back.transparency - 0.5) < 0.01);
  assert.equal(back.attribs.layer, "Walls");

  e.trueColor = null;
  assert.equal(e.trueColor, null);
  assert.throws(() => { e.color = 300; }, /^Error: DXFValueError:/);
  e.linetypeScale = 0; // oracle fixer: invalid ltscale resets to the default
  assert.equal(e.linetypeScale, 1);
  e.delete();
  assert.throws(() => e.layer);
});

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import type * as Api from "../index.d.ts";

export const addon = createRequire(import.meta.url)("../dxf_node.node") as typeof Api;

const here = (name: string) => new URL(name, import.meta.url);

export const fixtureBytes = readFileSync(here("fixture.dxf"));

export interface View {
  dxftype: string;
  handle: string;
  attribs: Record<string, any>;
}

export const expected = JSON.parse(readFileSync(here("expected.json"), "utf8")) as {
  layouts: string[];
  modelspace: View[];
  paper: View[];
  block_box_types: string[];
  query: Record<string, View[]>;
  extents: Record<string, { min: number[]; max: number[] }>;
  extents_per_type: Record<string, { min: number[]; max: number[] }>;
  header: Record<string, unknown>;
  layers: Record<string, Record<string, unknown>>;
  builders: { layout: string; entities: View[] };
  layer_names: string[];
  linetype: { name: string; description: string };
  style: { name: string; font: string };
  fixture_sha256: string;
  roundtrip_sha256: string;
};

export const loadFixture = () => addon.loadDxf(fixtureBytes);
export const reload = (doc: Api.DxfDocument) => addon.loadDxf(new TextEncoder().encode(doc.writeString()));

/** Every key the oracle reports must match; the port may report extra defaults. */
export function assertAttribsCover(actual: Record<string, any>, want: Record<string, any>, label: string) {
  for (const [key, value] of Object.entries(want)) {
    assert.deepEqual(actual[key], value, `${label}.${key}`);
  }
}

export function assertBox(actual: Api.BBox, want: { min: number[]; max: number[] }, label: string) {
  for (const side of ["min", "max"] as const) {
    want[side].forEach((v, i) => {
      assert.ok(Math.abs(actual[side][i] - v) < 1e-9, `${label}.${side}[${i}]: ${actual[side][i]} vs ${v}`);
    });
  }
}

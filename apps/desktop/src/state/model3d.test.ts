import { describe, expect, it } from "vitest";

import { MODEL_MAX_TRIANGLES, inspectModel, modelFormat } from "./model3d";

function binaryStl(count: number, header = ""): Uint8Array {
  const bytes = new Uint8Array(84 + 50 * count);
  bytes.set(new TextEncoder().encode(header));
  new DataView(bytes.buffer).setUint32(80, count, true);
  return bytes;
}

const text = (value: string) => new TextEncoder().encode(value);

function glb(json: object): Uint8Array {
  const chunk = text(JSON.stringify(json));
  const bytes = new Uint8Array(20 + chunk.length);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, 0x46546c67, true);
  view.setUint32(4, 2, true);
  view.setUint32(8, bytes.length, true);
  view.setUint32(12, chunk.length, true);
  view.setUint32(16, 0x4e4f534a, true);
  bytes.set(chunk, 20);
  return bytes;
}

/** A mesh of 12 indices shown by two nodes, one of them ten times over. */
const scene = {
  asset: { version: "2.0" },
  accessors: [{ count: 12 }, { count: 10 }, { count: 30 }],
  meshes: [{ primitives: [{ indices: 0 }, { mode: 1, indices: 0 }] }, { primitives: [{ attributes: { POSITION: 2 } }] }],
  nodes: [{ mesh: 0 }, { mesh: 0, extensions: { EXT_mesh_gpu_instancing: { attributes: { TRANSLATION: 1 } } } }, { mesh: 1 }, {}],
};

describe("inspectModel", () => {
  it("counts the triangles of an STL, binary or text", () => {
    expect(inspectModel("stl", binaryStl(3))).toEqual({ triangles: 3 });
    // Some programs begin a binary file with `solid`.
    expect(inspectModel("stl", binaryStl(2, "solid part"))).toEqual({ triangles: 2 });
    const facet = "facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n";
    expect(inspectModel("stl", text(`solid part\n${facet}${facet}endsolid part\n`))).toEqual({ triangles: 2 });
  });

  it("refuses what is not a model", () => {
    for (const bytes of [new Uint8Array(0), text("<html>"), binaryStl(3).subarray(0, 100)]) {
      expect(inspectModel("stl", bytes)).toEqual({ problem: "it is not an STL file, or it is cut short" });
    }
    expect(inspectModel("stl", binaryStl(0))).toEqual({ problem: "it holds no triangles" });
    for (const bytes of [new Uint8Array(0), binaryStl(3), glb(scene).subarray(0, 40)]) {
      expect(inspectModel("glb", bytes)).toEqual({ problem: "it is not a GLB file, or it is cut short" });
    }
  });

  it("counts what a GLB draws", () => {
    expect(inspectModel("glb", glb(scene))).toEqual({ triangles: 4 + 40 + 10 });
  });

  it("never lets a model load anything", () => {
    for (const outside of [{ buffers: [{ uri: "a.bin" }] }, { images: [{ uri: "https://x.example/a.png" }] }]) {
      expect(inspectModel("glb", glb({ ...scene, ...outside }))).toEqual({ problem: "it refers to files outside it" });
    }
    const inside = { images: [{ uri: "data:image/png;base64,AAAA" }] };
    expect(inspectModel("glb", glb({ ...scene, ...inside }))).toHaveProperty("triangles");
  });

  it("names the compression it cannot read", () => {
    const problem = (extensions: object) => inspectModel("glb", glb({ ...scene, ...extensions }));
    expect(problem({ extensionsUsed: ["KHR_draco_mesh_compression"] })).toEqual({
      problem: "it is compressed with Draco, which is not supported",
    });
    expect(problem({ extensionsRequired: ["EXT_meshopt_compression"] })).toHaveProperty("problem");
    expect(problem({ extensionsRequired: ["KHR_texture_basisu"] })).toHaveProperty("problem");
    // With a plain copy beside it, Meshopt and KTX2 are passed over.
    expect(problem({ extensionsUsed: ["EXT_meshopt_compression", "KHR_texture_basisu"] })).toHaveProperty("triangles");
  });

  it("has a limit of triangles", () => {
    const many = { ...scene, accessors: [{ count: 3 * MODEL_MAX_TRIANGLES + 3 }, { count: 1 }, { count: 3 }] };
    expect(inspectModel("glb", glb(many))).toHaveProperty("problem", expect.stringContaining("triangles are more than"));
  });

  it("reads the format from the name", () => {
    expect([modelFormat("a.STL"), modelFormat("/x/b.glb"), modelFormat("c.gltf")]).toEqual(["stl", "glb", null]);
  });
});

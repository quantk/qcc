// Pure: whether an STL or GLB file is drawn, told from its bytes before anything is
// built of them. Agent output is untrusted: a model never loads anything of its own.

export type ModelFormat = "stl" | "glb";

/** A larger file is not read: it is held whole, in the window and then in the worker. */
export const MODEL_MAX_BYTES = 64 * 1024 * 1024;
/** More triangles than this are too slow to turn without a fast graphics card. */
export const MODEL_MAX_TRIANGLES = 2_000_000;

/** `problem` finishes "Model not shown: …". */
export type Inspected = { triangles: number } | { problem: string };

export function modelFormat(path: string): ModelFormat | null {
  const extension = /\.(stl|glb)$/i.exec(path)?.[1]?.toLowerCase();
  return extension === "stl" || extension === "glb" ? extension : null;
}

export function inspectModel(format: ModelFormat, bytes: Uint8Array): Inspected {
  const found = format === "stl" ? inspectStl(bytes) : inspectGlb(bytes);
  if ("problem" in found) return found;
  if (found.triangles === 0) return { problem: "it holds no triangles" };
  if (found.triangles > MODEL_MAX_TRIANGLES) {
    const millions = (count: number) => `${(count / 1e6).toFixed(1)} million`;
    return { problem: `${millions(found.triangles)} triangles are more than the ${millions(MODEL_MAX_TRIANGLES)} drawn` };
  }
  return found;
}

const viewOf = (bytes: Uint8Array) => new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

function inspectStl(bytes: Uint8Array): Inspected {
  // A binary file says how many triangles of 50 bytes follow its header of 84. Some
  // begin with `solid` like a text one, so the size decides.
  if (bytes.length >= 84) {
    const count = viewOf(bytes).getUint32(80, true);
    if (84 + 50 * count === bytes.length) return { triangles: count };
  }
  const start = new TextDecoder().decode(bytes.subarray(0, 512)).trimStart();
  if (!start.startsWith("solid")) return { problem: "it is not an STL file, or it is cut short" };
  return { triangles: occurrences(bytes, "endfacet") };
}

function occurrences(bytes: Uint8Array, word: string): number {
  const wanted = new TextEncoder().encode(word);
  const first = wanted[0]!;
  let found = 0;
  for (let at = bytes.indexOf(first); at >= 0; at = bytes.indexOf(first, at + 1)) {
    if (wanted.every((byte, offset) => bytes[at + offset] === byte)) found += 1;
  }
  return found;
}

type Gltf = {
  asset?: unknown;
  buffers?: { uri?: string }[];
  images?: { uri?: string }[];
  extensionsUsed?: string[];
  extensionsRequired?: string[];
  accessors?: { count?: number }[];
  meshes?: { primitives?: { mode?: number; indices?: number; attributes?: Record<string, number> }[] }[];
  nodes?: { mesh?: number; extensions?: { EXT_mesh_gpu_instancing?: { attributes?: Record<string, number> } } }[];
};

const NOT_GLB = "it is not a GLB file, or it is cut short";

/** The JSON chunk that describes a binary glTF, which comes first. */
function gltfOf(bytes: Uint8Array): Gltf | null {
  if (bytes.length < 20) return null;
  const view = viewOf(bytes);
  const glb = view.getUint32(0, true) === 0x46546c67 && view.getUint32(4, true) === 2;
  const length = view.getUint32(12, true);
  if (!glb || view.getUint32(8, true) > bytes.length || view.getUint32(16, true) !== 0x4e4f534a) return null;
  if (20 + length > bytes.length) return null;
  try {
    const json = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + length))) as unknown;
    return typeof json === "object" && json !== null ? (json as Gltf) : null;
  } catch {
    return null;
  }
}

function inspectGlb(bytes: Uint8Array): Inspected {
  const gltf = gltfOf(bytes);
  if (!gltf) return { problem: NOT_GLB };
  try {
    const outside = [...(gltf.buffers ?? []), ...(gltf.images ?? [])].some(
      ({ uri }) => uri !== undefined && !/^data:/i.test(uri),
    );
    if (outside) return { problem: "it refers to files outside it" };
    const compression = unsupported(gltf.extensionsUsed ?? [], gltf.extensionsRequired ?? []);
    if (compression) return { problem: `${compression}, which is not supported` };
    return { triangles: triangles(gltf) };
  } catch {
    return { problem: NOT_GLB };
  }
}

function unsupported(used: string[], required: string[]): string | null {
  // The loader asks for a Draco decoder even where the file has a plain copy as well.
  if (used.includes("KHR_draco_mesh_compression")) return "it is compressed with Draco";
  if (required.some((name) => name.endsWith("_meshopt_compression"))) return "it is compressed with Meshopt";
  if (required.includes("KHR_texture_basisu")) return "its textures are KTX2";
  return null;
}

/** As drawn: a mesh counts once for every node and instance that shows it. */
function triangles(gltf: Gltf): number {
  const count = (accessor: number | undefined) => (accessor === undefined ? 0 : (gltf.accessors?.[accessor]?.count ?? 0));
  const meshes = (gltf.meshes ?? []).map((mesh) =>
    (mesh.primitives ?? []).reduce((sum, { mode = 4, indices, attributes }) => {
      const corners = count(indices ?? attributes?.POSITION);
      // Triangles, strips and fans; points and lines have none.
      const faces = mode === 4 ? Math.floor(corners / 3) : mode === 5 || mode === 6 ? Math.max(corners - 2, 0) : 0;
      return sum + faces;
    }, 0),
  );
  return (gltf.nodes ?? []).reduce((sum, node) => {
    if (node.mesh === undefined) return sum;
    const instances = Object.values(node.extensions?.EXT_mesh_gpu_instancing?.attributes ?? {})[0];
    return sum + (meshes[node.mesh] ?? 0) * (instances === undefined ? 1 : count(instances));
  }, 0);
}

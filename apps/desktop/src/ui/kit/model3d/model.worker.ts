// Parses a model and draws it, away from the window. All of three.js is here, so it is
// fetched with the first model and never before; ending the worker frees the model and
// its graphics context.

import {
  Box3,
  type BufferGeometry,
  DirectionalLight,
  DoubleSide,
  Group,
  HemisphereLight,
  type Light,
  type Material,
  Mesh,
  MeshStandardMaterial,
  type Object3D,
  PMREMGenerator,
  PerspectiveCamera,
  Scene,
  Sphere,
  Texture,
  WebGLRenderer,
} from "three";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { GLTFLoader, type GLTFParser } from "three/addons/loaders/GLTFLoader.js";
import { STLLoader } from "three/addons/loaders/STLLoader.js";

import { type ModelFormat, inspectModel } from "../../../state/model3d";
import { FOV, type Orbit, eyeOf, homeOrbit } from "../../../state/orbit";
import type { Answer, Ask } from "./protocol";

const post = (answer: Answer) => (self as unknown as Worker).postMessage(answer);

/** A middle tone, which shading keeps apart from a light background and a dark one. */
const PLAIN = 0x8b9bb4;

const scene = new Scene();
const camera = new PerspectiveCamera(FOV, 1, 0.01, 100);
// Carried by the camera, so that whatever is turned to the front is lit.
const key = new DirectionalLight(0xffffff, 1.8);
key.position.set(-1, 1.5, 2);
camera.add(key);
const sky = new HemisphereLight(0xffffff, 0x555560, 1.5);
scene.add(camera, sky);

let renderer: WebGLRenderer | null = null;
let metallic = false;

class Refused extends Error {}

function bytesOfDataUri(uri: string): Uint8Array<ArrayBuffer> {
  const comma = uri.indexOf(",");
  const body = uri.slice(comma + 1);
  const text = /;base64$/i.test(uri.slice(0, comma)) ? atob(body) : decodeURIComponent(body);
  return Uint8Array.from(text, (char) => char.charCodeAt(0));
}

/**
 * The loader fetches the pictures and `data:` buffers of a file through URLs, which the
 * app's policy refuses: they are read from the bytes here instead.
 */
function fromBytesOnly(parser: GLTFParser) {
  const loadBuffer = parser.loadBuffer.bind(parser);
  parser.loadBuffer = async (index: number) => {
    const { uri } = parser.json.buffers[index] as { uri?: string };
    return uri === undefined ? loadBuffer(index) : bytesOfDataUri(uri).buffer;
  };
  parser.loadImageSource = async (index: number) => {
    const image = parser.json.images[index] as { uri?: string; bufferView?: number; mimeType?: string };
    const bytes =
      image.bufferView === undefined
        ? bytesOfDataUri(image.uri ?? "")
        : ((await parser.getDependency("bufferView", image.bufferView)) as ArrayBuffer);
    const bitmap = await createImageBitmap(new Blob([bytes], { type: image.mimeType }), {
      premultiplyAlpha: "none",
      colorSpaceConversion: "none",
    });
    const texture = new Texture(bitmap);
    texture.needsUpdate = true;
    texture.userData.mimeType = image.mimeType;
    return texture;
  };
  return { name: "qcc_from_bytes" };
}

async function glb(data: ArrayBuffer): Promise<Object3D> {
  const loader = new GLTFLoader().register(fromBytesOnly);
  const { scene: model } = await loader.parseAsync(data, "");
  const lights: Light[] = [];
  model.traverse((object) => {
    if ((object as Light).isLight) lights.push(object as Light);
    const material = (object as Mesh).material as Material | Material[] | undefined;
    for (const each of material ? [material].flat() : []) {
      if (((each as MeshStandardMaterial).metalness ?? 0) > 0.1) metallic = true;
    }
  });
  // A file's own lights are made for its own renderer and would wash the model out.
  for (const light of lights) light.removeFromParent();
  return model;
}

function stl(data: ArrayBuffer): Object3D {
  const geometry: BufferGeometry & { hasColors?: boolean } = new STLLoader().parse(data);
  // Z is up in an STL, as the programs that write them have it.
  geometry.rotateX(-Math.PI / 2);
  const colored = geometry.hasColors === true;
  const material = new MeshStandardMaterial({
    color: colored ? 0xffffff : PLAIN,
    vertexColors: colored,
    roughness: 0.65,
    // Faces are what an STL has; normals of its own are often missing or wrong.
    flatShading: true,
    side: DoubleSide,
  });
  return new Mesh(geometry, material);
}

async function load(format: ModelFormat, data: ArrayBuffer): Promise<number> {
  const inspected = inspectModel(format, new Uint8Array(data));
  if ("problem" in inspected) throw new Refused(inspected.problem);
  const model = format === "stl" ? stl(data) : await glb(data);

  const sphere = new Box3().setFromObject(model).getBoundingSphere(new Sphere());
  if (!(sphere.radius > 0) || !Number.isFinite(sphere.radius)) throw new Refused("it holds nothing to draw");
  const holder = new Group();
  holder.add(model);
  holder.scale.setScalar(1 / sphere.radius);
  holder.position.copy(sphere.center).multiplyScalar(-1 / sphere.radius);
  scene.add(holder);
  return inspected.triangles;
}

function use(canvas: OffscreenCanvas): void {
  try {
    renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true });
  } catch {
    throw new Refused("WebGL is not available here");
  }
  canvas.addEventListener("webglcontextlost", () => post({ kind: "failed", reason: "the graphics context was lost" }));
  if (metallic) surround(renderer);
}

/** Metal shows what is around it, and is black with nothing there. */
function surround(renderer: WebGLRenderer): void {
  scene.environment = new PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.04).texture;
  // The room lights the model too: the lamps only add the shape.
  key.intensity = 0.6;
  sky.intensity = 0.2;
}

function draw(width: number, height: number, view: Orbit): void {
  if (!renderer) return;
  renderer.setSize(width, height, false);
  camera.aspect = width / height;
  camera.near = Math.max(view.distance - 3, view.distance / 100);
  camera.far = view.distance + 6;
  camera.updateProjectionMatrix();
  camera.position.set(...eyeOf(view));
  camera.lookAt(...view.target);
  renderer.render(scene, camera);
}

async function answer(ask: Ask): Promise<void> {
  switch (ask.kind) {
    case "load":
      post({ kind: "loaded", triangles: await load(ask.format, ask.data) });
      return;
    case "still": {
      const canvas = new OffscreenCanvas(ask.width, ask.height);
      use(canvas);
      draw(ask.width, ask.height, homeOrbit(ask.width / ask.height));
      post({ kind: "still", image: await canvas.convertToBlob({ type: "image/png" }) });
      return;
    }
    case "attach":
      use(ask.canvas);
      return;
    case "draw":
      draw(ask.width, ask.height, ask.view);
      post({ kind: "drawn" });
  }
}

let last: Promise<void> = Promise.resolve();
self.onmessage = ({ data }: MessageEvent<Ask>) => {
  // In the order asked: a view must not be drawn while the model is still being built.
  last = last.then(() =>
    answer(data).catch((error: unknown) => {
      post({ kind: "failed", reason: error instanceof Refused ? error.message : "it cannot be read as a model" });
    }),
  );
};

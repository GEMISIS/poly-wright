// pipeui's 3D viewer: one model (.glb, .gltf, .obj, .stl), lit with an
// environment, with orbit, zoom, pan, Reset view, Wireframe and Background.
// Driven through its ports:
//
// Accepts: src (model bytes, an address or a file reference), select (a
// part's name to highlight, or null).
// Emits: select (an event whose hit is {"name": …} when a part is picked,
// or null when the pick misses), click (an event with the modifier keys
// and the part hit, if any).
// Query: toolbar=0 hides the toolbar.
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { DRACOLoader } from "three/addons/loaders/DRACOLoader.js";
import { OBJLoader } from "three/addons/loaders/OBJLoader.js";
import { STLLoader } from "three/addons/loaders/STLLoader.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";

const params = new URLSearchParams(location.search);
const pipeui = window.pipeui;
const EVENT = "application/vnd.pipeui.event+json";
const canvas = document.getElementById("view");
const status = document.getElementById("status");
const toolbar = document.getElementById("toolbar");
const partLabel = document.getElementById("part");
toolbar.hidden = params.get("toolbar") === "0";

const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
renderer.setPixelRatio(window.devicePixelRatio);
renderer.outputColorSpace = THREE.SRGBColorSpace;
renderer.toneMapping = THREE.ACESFilmicToneMapping;

const scene = new THREE.Scene();
const pmrem = new THREE.PMREMGenerator(renderer);
scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
const key = new THREE.DirectionalLight(0xffffff, 1.2);
key.position.set(3, 5, 4);
scene.add(key);
scene.add(new THREE.HemisphereLight(0xffffff, 0x445566, 0.35));

const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 1000);
const controls = new OrbitControls(camera, canvas);
controls.enableDamping = true;
controls.screenSpacePanning = true;

// The background: the theme's, or always light or always dark.
const backgrounds = ["theme", "light", "dark"];
let background = 0;
const themeColor = () => {
  const style = getComputedStyle(document.documentElement);
  const value = style.getPropertyValue("--pw-sunken") || style.getPropertyValue("--pw-base");
  return value.trim() || "#f5f5f7";
};
const applyBackground = () => {
  const which = backgrounds[background];
  const color = which === "light" ? "#f5f5f7" : which === "dark" ? "#1c1c1e" : themeColor();
  scene.background = new THREE.Color(color);
  renderer.setClearColor(scene.background);
};
applyBackground();
pipeui.onTheme(applyBackground);

const resize = () => {
  const width = Math.max(1, window.innerWidth);
  const height = Math.max(1, window.innerHeight);
  renderer.setPixelRatio(window.devicePixelRatio);
  renderer.setSize(width, height, false);
  camera.aspect = width / height;
  camera.updateProjectionMatrix();
};
window.addEventListener("resize", resize);
resize();

// Fitting the model in view, and the view Reset goes back to.
const home = { position: new THREE.Vector3(2, 1.5, 3), target: new THREE.Vector3() };
const fit = (object) => {
  const box = new THREE.Box3().setFromObject(object);
  const sphere = box.getBoundingSphere(new THREE.Sphere());
  const radius = Math.max(sphere.radius, 1e-3);
  const distance = radius / Math.sin(THREE.MathUtils.degToRad(camera.fov / 2));
  const direction = new THREE.Vector3(1, 0.7, 1.3).normalize();
  home.target.copy(sphere.center);
  home.position.copy(sphere.center).addScaledVector(direction, distance * 1.15);
  camera.near = distance / 100;
  camera.far = distance * 100;
  camera.updateProjectionMatrix();
};
const reset = () => {
  camera.position.copy(home.position);
  controls.target.copy(home.target);
  controls.update();
};

const meshes = [];
let wireframe = false;
const standard = () =>
  new THREE.MeshStandardMaterial({ color: 0xb8bcc4, metalness: 0.15, roughness: 0.55 });

// The loader for a model of `mime` (or with the file name `name`).
const kind = (mime, name) => {
  const essence = String(mime || "").split(";")[0].trim().toLowerCase();
  const extension = String(name || "").toLowerCase().split(".").pop();
  if (essence === "model/gltf-binary" || essence === "model/gltf+json") return "gltf";
  if (essence === "model/obj") return "obj";
  if (essence === "model/stl") return "stl";
  if (["glb", "gltf", "obj", "stl"].includes(extension)) return extension === "glb" ? "gltf" : extension;
  return "";
};
const load = (url, mime, name) => {
  const which = kind(mime, name);
  if (which === "gltf") {
    const loader = new GLTFLoader();
    loader.setDRACOLoader(new DRACOLoader());
    return loader.loadAsync(url).then((gltf) => gltf.scene);
  }
  if (which === "obj") {
    return new OBJLoader().loadAsync(url).then((object) => {
      object.traverse((child) => {
        if (child.isMesh) child.material = standard();
      });
      return object;
    });
  }
  if (which === "stl") {
    return new STLLoader().loadAsync(url).then((geometry) => {
      geometry.computeVertexNormals();
      const mesh = new THREE.Mesh(geometry, standard());
      mesh.name = name || "model";
      return mesh;
    });
  }
  return Promise.reject(new Error("a 3D view shows .glb, .gltf, .obj or .stl models"));
};

let model = null;
let blobUrl = null;
let loading = 0;
pipeui.on("src", (value, info) => {
  const url = pipeui.objectUrl(value, info);
  const mine = ++loading;
  status.textContent = "Loading…";
  load(url, info.mime, info.name)
    .then((object) => {
      if (mine !== loading) return;
      if (model) scene.remove(model);
      if (blobUrl) URL.revokeObjectURL(blobUrl);
      blobUrl = info.encoding === "url" ? null : url;
      model = object;
      meshes.length = 0;
      highlighted = null;
      object.traverse((child) => {
        if (child.isMesh) meshes.push(child);
      });
      scene.add(object);
      fit(object);
      reset();
      status.textContent = "";
    })
    .catch((error) => {
      if (mine !== loading) return;
      status.textContent = `Couldn’t load ${info.name || "the model"}: ${error.message || error}`;
    });
});

renderer.setAnimationLoop(() => {
  controls.update();
  renderer.render(scene, camera);
});

// The toolbar.
document.getElementById("reset").addEventListener("click", reset);
const wireframeButton = document.getElementById("wireframe");
wireframeButton.addEventListener("click", () => {
  wireframe = !wireframe;
  wireframeButton.setAttribute("aria-pressed", String(wireframe));
  for (const mesh of meshes) {
    for (const material of [].concat(mesh.material)) material.wireframe = wireframe;
  }
});
document.getElementById("background").addEventListener("click", () => {
  background = (background + 1) % backgrounds.length;
  applyBackground();
});
canvas.addEventListener("dblclick", reset);

// Selecting a part: a click (not a drag) on a mesh.
const raycaster = new THREE.Raycaster();
const pointer = new THREE.Vector2();
let pressed = null;
let highlighted = null;
const partName = (mesh) => {
  let node = mesh;
  while (node && !node.name) node = node.parent;
  return node ? node.name : "";
};
const highlight = (mesh) => {
  if (highlighted) {
    for (const material of [].concat(highlighted.material)) {
      if (material.emissive) material.emissive.setHex(material.userData.pwEmissive || 0);
    }
  }
  highlighted = mesh;
  if (mesh) {
    for (const material of [].concat(mesh.material)) {
      if (material.emissive) {
        material.userData.pwEmissive = material.emissive.getHex();
        material.emissive.setHex(0x553322);
      }
    }
  }
};
canvas.addEventListener("pointerdown", (event) => {
  pressed = { x: event.clientX, y: event.clientY };
});
const named = (name) => meshes.find((mesh) => partName(mesh) === name) || null;
const show = (mesh) => {
  highlight(mesh);
  const name = mesh ? partName(mesh) : "";
  partLabel.textContent = name;
  partLabel.hidden = !name;
  return name;
};
pipeui.on("select", (value) => show(typeof value === "string" ? named(value) : null));
canvas.addEventListener("pointerup", (event) => {
  if (!pressed || Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) > 4) return;
  const rect = canvas.getBoundingClientRect();
  pointer.set(
    ((event.clientX - rect.left) / rect.width) * 2 - 1,
    -((event.clientY - rect.top) / rect.height) * 2 + 1,
  );
  raycaster.setFromCamera(pointer, camera);
  const hit = raycaster.intersectObjects(meshes, false)[0];
  const name = show(hit ? hit.object : null);
  const modifiers = { shift: event.shiftKey, ctrl: event.ctrlKey, alt: event.altKey, meta: event.metaKey };
  const part = name ? { name } : null;
  pipeui.emit("select", { type: "select", modifiers, hit: part }, EVENT);
  pipeui.emit("click", { type: "click", modifiers, hit: part }, EVENT);
});

pipeui.ready();

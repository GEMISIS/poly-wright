// PolyWright's model viewer: what a Model3D component shows. It loads one
// project 3D file (.glb, .gltf, .obj, .stl) through polywright://project/,
// lights it with an environment, and lets the user orbit, zoom, pan, reset,
// see the wireframe and change the background. Clicking a part selects it,
// so the app can show what it knows about that part.
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { DRACOLoader } from "three/addons/loaders/DRACOLoader.js";
import { OBJLoader } from "three/addons/loaders/OBJLoader.js";
import { STLLoader } from "three/addons/loaders/STLLoader.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";

const params = new URLSearchParams(location.search);
const file = params.get("file") || "";
const bridge = window.polywright;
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
bridge.onThemeChange(applyBackground);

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

const extension = file.toLowerCase().split(".").pop();
const url = bridge.fileUrl(file);
const load = () => {
  if (extension === "glb" || extension === "gltf") {
    const loader = new GLTFLoader();
    loader.setDRACOLoader(new DRACOLoader());
    return loader.loadAsync(url).then((gltf) => gltf.scene);
  }
  if (extension === "obj") {
    return new OBJLoader().loadAsync(url).then((object) => {
      object.traverse((child) => {
        if (child.isMesh) child.material = standard();
      });
      return object;
    });
  }
  if (extension === "stl") {
    return new STLLoader().loadAsync(url).then((geometry) => {
      geometry.computeVertexNormals();
      const mesh = new THREE.Mesh(geometry, standard());
      mesh.name = file.split("/").pop();
      return mesh;
    });
  }
  return Promise.reject(new Error("a Model3D shows .glb, .gltf, .obj or .stl files"));
};

let frames = 0;
let readySent = false;
let model = null;
load()
  .then((object) => {
    model = object;
    object.traverse((child) => {
      if (child.isMesh) meshes.push(child);
    });
    scene.add(object);
    fit(object);
    reset();
    status.textContent = "";
  })
  .catch((error) => {
    status.textContent = `Couldn’t load ${file}: ${error.message || error}`;
  });

renderer.setAnimationLoop(() => {
  controls.update();
  renderer.render(scene, camera);
  if (model) frames += 1;
  if (model && frames >= 3 && !readySent) {
    readySent = true;
    bridge.ready({
      renderer: renderer.capabilities.isWebGL2 ? "webgl2" : "webgl",
      frames,
      file,
      meshes: meshes.length,
    });
  }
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
canvas.addEventListener("pointerup", (event) => {
  if (!pressed || Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) > 4) return;
  const rect = canvas.getBoundingClientRect();
  pointer.set(
    ((event.clientX - rect.left) / rect.width) * 2 - 1,
    -((event.clientY - rect.top) / rect.height) * 2 + 1,
  );
  raycaster.setFromCamera(pointer, camera);
  const hit = raycaster.intersectObjects(meshes, false)[0];
  const mesh = hit ? hit.object : null;
  highlight(mesh);
  const name = mesh ? partName(mesh) : "";
  partLabel.textContent = name;
  partLabel.hidden = !name;
  bridge.select(name || null).catch(() => {});
});

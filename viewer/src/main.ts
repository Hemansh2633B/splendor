import * as T from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { annotationPoint, measure, metersPerUnit, orthographicExtents, type Point } from './review-math';

const $ = (s: string) => document.querySelector(s) as HTMLElement;
const viewport = $('#viewport');
const renderer = new T.WebGLRenderer({ antialias: true });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.localClippingEnabled = true;
renderer.toneMapping = T.NeutralToneMapping;
viewport.append(renderer.domElement);
const scene = new T.Scene();
scene.background = new T.Color('#101b2b');
// Metals and glass need surroundings to reflect. The studio room is Y-up, this scene Z-up.
scene.environment = new T.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), .04).texture;
scene.environmentRotation.set(Math.PI / 2, 0, 0);
scene.environmentIntensity = .75;
const perspective = new T.PerspectiveCamera(40, 1, .01, 100000);
const orthographic = new T.OrthographicCamera(-1, 1, 1, -1, .01, 100000);
let camera: T.PerspectiveCamera | T.OrthographicCamera = perspective;
for (const c of [perspective, orthographic]) c.up.set(0, 0, 1);
let controls = new OrbitControls(camera, renderer.domElement);
controls.enableDamping = true;
const sky = new T.HemisphereLight(0xffffff, 0x384451, .6);
sky.position.set(0, 0, 1);
const sun = new T.DirectionalLight(0xffffff, 1.6);
sun.position.set(100, -100, 200);
scene.add(sky, sun);
const grid = new T.GridHelper(1, 30, 0x3b5266, 0x233448);
grid.rotation.x = Math.PI / 2;
grid.scale.setScalar(300);
scene.add(grid, new T.AxesHelper(25));
const pins = new T.Group(), measurements = new T.Group();
scene.add(pins, measurements);
let model: T.Object3D | null = null, manifest: any, selected: T.Object3D | null = null;
const box = new T.Box3(), ray = new T.Raycaster();
let helper: T.Box3Helper | null = null, pin: any = null, pending: T.Mesh | null = null;
let measuring = false, points: Point[] = [], loadGeneration = 0, orthoHeight = 100;
const clipping = new T.Plane(new T.Vector3(0, 0, -1), 1e9);
const token = fetch('/api/v1/session').then(r => r.json()).then(v => v.token);
function error(e: unknown) { $('#status').textContent = String(e); }
async function tool(name: string, args: any) {
  const response = await fetch(`/api/v1/tools/${name}`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Splendor-Session': await token },
    body: JSON.stringify(args)
  });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const result = await response.json();
  if (result.error) throw new Error(result.error.message);
  return result.data;
}
function dispose(root: T.Object3D) {
  root.traverse((o: any) => { o.geometry?.dispose(); if (o.material) [o.material].flat().forEach(m => m.dispose()); });
  root.removeFromParent();
}
function clear(group: T.Group) { [...group.children].forEach(dispose); }
function resize() {
  const w = Math.max(viewport.clientWidth, 1), h = Math.max(viewport.clientHeight, 1);
  renderer.setSize(w, h);
  perspective.aspect = w / h;
  const ext = orthographicExtents(orthoHeight, w / h);
  Object.assign(orthographic, ext);
  perspective.updateProjectionMatrix(); orthographic.updateProjectionMatrix();
}
window.addEventListener('resize', resize); resize();
renderer.setAnimationLoop(() => { controls.update(); renderer.render(scene, camera); });
function frame(view = 'iso') {
  if (!model) return;
  const center = box.getCenter(new T.Vector3()), d = Math.max(box.getSize(new T.Vector3()).length(), 1);
  const directions: Record<string, Point> = { iso: [1, -1, .8], front: [0, -1, 0], back: [0, 1, 0], left: [-1, 0, 0], right: [1, 0, 0], top: [0, 0, 1], bottom: [0, 0, -1] };
  camera.up.set(0, 0, 1);
  if (view === 'top') camera.up.set(0, 1, 0);
  if (view === 'bottom') camera.up.set(0, -1, 0);
  camera.position.copy(center).add(new T.Vector3(...directions[view]).normalize().multiplyScalar(d * 1.6));
  camera.near = d / 1000; camera.far = d * 100; camera.zoom = 1;
  orthoHeight = 2 * d * 1.6 * Math.tan(T.MathUtils.degToRad(perspective.fov / 2));
  resize(); controls.target.copy(center); controls.update();
}
document.querySelectorAll('[data-view]').forEach(b => b.addEventListener('click', () => frame((b as HTMLElement).dataset.view)));
$('#projection').onclick = () => {
  const target = controls.target.clone(), previous = camera;
  if (previous === perspective) {
    orthoHeight = 2 * camera.position.distanceTo(target) * Math.tan(T.MathUtils.degToRad(perspective.fov / 2)) / perspective.zoom;
    camera = orthographic;
  } else {
    camera = perspective;
    const distance = orthoHeight / orthographic.zoom / (2 * Math.tan(T.MathUtils.degToRad(perspective.fov / 2)));
    camera.position.copy(target).add(previous.position.clone().sub(target).normalize().multiplyScalar(distance));
  }
  if (camera === orthographic) camera.position.copy(previous.position);
  camera.up.copy(previous.up); camera.near = previous.near; camera.far = previous.far; camera.zoom = 1;
  controls.dispose(); controls = new OrbitControls(camera, renderer.domElement); controls.target.copy(target); controls.enableDamping = true;
  resize(); controls.update();
  $('#projection').textContent = camera === orthographic ? 'Orthographic' : 'Perspective';
};
function select(id: string) {
  selected = null;
  model?.traverse(o => { if (o.userData.entity_id === id || o.name === id) selected = o; });
  $('#status').textContent = `Selected ${id} · ${manifest?.units.length}`;
}
function visible(o: T.Object3D) { for (let p: T.Object3D | null = o; p; p = p.parent) if (!p.visible) return false; return true; }
function marker(point: Point, color: number, group = pins) {
  const radius = Math.max(box.getSize(new T.Vector3()).length() * .007, .001);
  const dot = new T.Mesh(new T.SphereGeometry(radius, 12, 8), new T.MeshBasicMaterial({ color, depthTest: false }));
  dot.position.fromArray(point); dot.renderOrder = 10; group.add(dot); return dot;
}
async function refreshAnnotations(generation: number, asset: string, version: string) {
  const annotations = await tool('viewer.annotation.list', { asset_id: asset, scene_version: version });
  if (generation !== loadGeneration) return;
  clear(pins); pending = null; $('#annotations').replaceChildren();
  for (const annotation of annotations) {
    const point = annotationPoint(annotation, asset, version, manifest.units.length);
    if (!point) continue;
    marker(point, annotation.status === 'resolved' ? 0x78dfcc : 0xffb454);
    const button = document.createElement('button');
    button.textContent = `${annotation.status}: ${annotation.text}`;
    button.onclick = () => {
      if (annotation.entity_id) select(annotation.entity_id);
      controls.target.fromArray(point); controls.update();
      $('#pin').textContent = JSON.stringify(annotation, null, 2);
    };
    $('#annotations').append(button);
  }
}
function resetMeasurement() { points = []; clear(measurements); $('#measurement').textContent = 'Double-click two visible surface points. Distances are straight-line, not clearance or wall thickness.'; }
async function load(asset: string) {
  const generation = ++loadGeneration;
  $('#send').setAttribute('disabled', ''); pin = null; selected = null; $('#pin').textContent = '';
  clear(pins); clear(measurements); pending = null; $('#annotations').replaceChildren();
  if (helper) { dispose(helper); helper = null; }
  if (model) { dispose(model); model = null; }
  const next = await fetch(`/api/v1/bundles/${asset}/manifest.json`).then(r => { if (!r.ok) throw Error('Manifest unavailable'); return r.json(); });
  const units = metersPerUnit(next.units.length);
  const gltf = await new GLTFLoader().loadAsync(`/api/v1/bundles/${asset}/model.glb`);
  if (generation !== loadGeneration) { dispose(gltf.scene); return; }
  manifest = next; model = gltf.scene;
  // Undo glTF meters/+Y basis into this document's declared length unit/+Z.
  model.rotation.x = Math.PI / 2; model.scale.setScalar(1 / units);
  scene.add(model); model.updateMatrixWorld(true); box.setFromObject(model); frame();
  // A floor under the model, whatever its units and size.
  const size = box.getSize(new T.Vector3());
  grid.scale.setScalar(1.6 * Math.max(size.x, size.y, 1));
  grid.position.copy(box.getCenter(new T.Vector3())).setZ(box.min.z);
  clipping.constant = 1e9; ($('#clip') as HTMLInputElement).value = '100';
  $('#version').textContent = manifest.scene_version; $('#tree').replaceChildren();
  for (const part of manifest.parts) {
    const button = document.createElement('button'); button.textContent = part.name;
    button.onclick = () => select(part.entity_id); $('#tree').append(button);
  }
  resetMeasurement();
  const report = await fetch(`/api/v1/bundles/${asset}/report.json`).then(r => r.json());
  if (generation !== loadGeneration) return;
  $('#qa').textContent = JSON.stringify(report.summary, null, 2) + '\nRendering is not proof of validity.';
  await refreshAnnotations(generation, manifest.asset_id, manifest.scene_version);
}
fetch('/api/v1/bundles').then(r => r.json()).then(async list => {
  const dropdown = $('#assets') as HTMLSelectElement; dropdown.replaceChildren();
  for (const asset of list) { const option = document.createElement('option'); option.value = asset.asset_id; option.textContent = `${asset.scene_id} / ${asset.scene_version}`; dropdown.append(option); }
  dropdown.onchange = () => load(dropdown.value).catch(error);
  if (list.length) await load(list[0].asset_id); else $('#status').textContent = 'No review bundles yet. Build headlessly, then call viewer.bundle.create.';
}).catch(error);
$('#wire').onclick = () => model?.traverse((o: any) => { if (o.isMesh) [o.material].flat().forEach(m => m.wireframe = !m.wireframe); });
$('#bounds').onclick = () => { if (helper) { dispose(helper); helper = null; } else if (model) { helper = new T.Box3Helper(box, 0x78dfcc); scene.add(helper); } };
$('#show').onclick = () => model?.traverse(o => o.visible = true);
$('#hide').onclick = () => { if (selected) selected.visible = false; };
$('#isolate').onclick = () => { if (!selected) return; model?.traverse((o: any) => { if (o.isMesh) o.visible = o === selected || !!selected?.getObjectById(o.id); }); };
$('#clip').oninput = (e: any) => {
  const t = e.target.value / 100; clipping.constant = t === 1 ? 1e9 : box.min.z + (box.max.z - box.min.z) * t;
  model?.traverse((o: any) => { if (o.isMesh) [o.material].flat().forEach(m => { m.clippingPlanes = [clipping]; m.needsUpdate = true; }); });
};
$('#measure').onclick = () => { measuring = !measuring; $('#measure').textContent = measuring ? 'Measuring: on' : 'Measure'; resetMeasurement(); };
$('#clear-measurement').onclick = resetMeasurement;
renderer.domElement.ondblclick = e => {
  if (!model) return;
  const rect = renderer.domElement.getBoundingClientRect();
  ray.setFromCamera(new T.Vector2((e.clientX - rect.left) / rect.width * 2 - 1, -(e.clientY - rect.top) / rect.height * 2 + 1), camera);
  const hit = ray.intersectObject(model, true).find(h => visible(h.object) && clipping.distanceToPoint(h.point) >= 0);
  if (!hit) return;
  const point = hit.point.toArray() as Point;
  if (measuring) {
    if (points.length === 2) resetMeasurement();
    points.push(point); marker(point, 0x78dfcc, measurements);
    if (points.length === 2) {
      const result = measure(points[0], points[1]);
      const line = new T.Line(new T.BufferGeometry().setFromPoints(points.map(p => new T.Vector3(...p))), new T.LineBasicMaterial({ color: 0x78dfcc, depthTest: false }));
      line.renderOrder = 11; measurements.add(line);
      $('#measurement').textContent = `${result.distance.toFixed(3)} ${manifest.units.length} (world, straight-line)\nΔX / ΔY / ΔZ: ${result.delta.map(v => v.toFixed(3)).join(' / ')}`;
    }
    return;
  }
  let object: T.Object3D | null = hit.object;
  while (object && !object.userData.entity_id) object = object.parent;
  const id = object?.userData.entity_id; if (!id) return;
  pin = { entity_id: id, position: { value: point, unit: manifest.units.length, frame: 'world' } };
  if (pending) dispose(pending); pending = marker(point, 0xff6584);
  select(id); $('#pin').textContent = JSON.stringify(pin, null, 2); $('#send').removeAttribute('disabled');
};
$('#send').onclick = async () => {
  const generation = loadGeneration;
  try {
    if (!pin) throw Error('Double-click a model surface first.');
    const text = ($('#note') as HTMLTextAreaElement).value.trim();
    if (!text || [...text].length > 4000) throw Error('Enter a note between 1 and 4000 characters.');
    const asset = manifest.asset_id, version = manifest.scene_version;
    const annotation = { annotation_id: 'ann_' + crypto.randomUUID().replaceAll('-', ''), asset_id: asset, scene_version: version, created_at: new Date().toISOString(), ...pin, text, status: 'open' };
    $('#send').setAttribute('disabled', '');
    await tool('viewer.annotation.create', { annotation });
    if (generation !== loadGeneration) return;
    pin = null;
    await refreshAnnotations(generation, asset, version);
    $('#status').textContent = 'Annotation saved to exact asset, scene version, and entity.';
  } catch (e) { if (generation === loadGeneration) { error(e); if (pin) $('#send').removeAttribute('disabled'); } }
};

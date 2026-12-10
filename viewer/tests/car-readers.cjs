// Independent mesh importers. Run after the Rust car recipe; no browser needed.
const fs = require('node:fs');
const path = require('node:path');
(async () => {
  const dir = path.resolve(process.argv[2] || 'artifacts/car');
  const expected = Number(process.argv[3] || 7124);
  const expectedParts = Number(process.argv[4] || 25);
  const { Box3, Vector3 } = await import('three');
  const { GLTFLoader } = await import('three/addons/loaders/GLTFLoader.js');
  const { FBXLoader } = await import('three/addons/loaders/FBXLoader.js');
  const { OBJLoader } = await import('three/addons/loaders/OBJLoader.js');
  const { STLLoader } = await import('three/addons/loaders/STLLoader.js');
  const buffer = f => { const b = fs.readFileSync(path.join(dir, f)); return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength); };
  const glb = (await new GLTFLoader().parseAsync(buffer('model.glb'), '')).scene;
  glb.rotation.x = Math.PI / 2; glb.scale.setScalar(1000); glb.updateMatrixWorld(true);
  const fbx = new FBXLoader().parse(buffer('model.fbx'), '');
  const obj = new OBJLoader().parse(fs.readFileSync(path.join(dir, 'model.obj'), 'utf8'));
  const stl = new STLLoader().parse(buffer('model.stl'));
  const results = {};
  const occt = await require('occt-import-js')();
  const step = occt.ReadStepFile(fs.readFileSync(path.join(dir, 'model.step')), null);
  const stepTriangles = step.meshes?.reduce((n, m) => n + m.index.array.length / 3, 0);
  if (!step.success || step.meshes.length !== expectedParts || stepTriangles !== expected) throw Error('STEP lost geometry');
  results.step = { parts: step.meshes.length, triangles: stepTriangles, reader: 'OpenCascade WASM' };
  // IGES contains curves, not surfaces. OCCT mesh count zero is expected; do not treat as solid validation.
  const iges = fs.readFileSync(path.join(dir, 'model.iges'), 'utf8').trimEnd().split('\n');
  if (iges.some(line => line.length !== 80)) throw Error('IGES record width');
  const entities = iges.filter(line => line[72] === 'D').length / 2;
  if (entities !== expected) throw Error('IGES outline count');
  results.iges = { outlines: entities, reader: 'fixed-record structural check only; wireframe' };
  for (const [format, model] of [['glb',glb], ['fbx',fbx], ['obj',obj]]) {
    let parts = 0, triangles = 0;
    model.traverse(o => { if (o.isMesh) { parts++; triangles += (o.geometry.index?.count ?? o.geometry.attributes.position.count) / 3; } });
    if (parts !== expectedParts || triangles !== expected) throw Error(`${format}: unexpected geometry ${parts} / ${triangles}`);
    const size = new Box3().setFromObject(model).getSize(new Vector3()).toArray();
    if (!size.every(Number.isFinite) || Math.max(...size) < 4000 || Math.max(...size) > 4500) throw Error(`${format}: invalid bounds ${size}`);
    results[format] = { parts, triangles, dimensions: size, reader: 'Three.js' };
  }
  const triangles = stl.attributes.position.count / 3;
  if (triangles !== expected) throw Error(`STL triangle count ${triangles}`);
  results.stl = { triangles, reader: 'Three.js STLLoader' };
  fs.writeFileSync(path.join(dir, 'independent-mesh-readers.json'), JSON.stringify(results, null, 2));
  console.log(JSON.stringify(results, null, 2));
})().catch(e => { console.error(e); process.exit(1); });

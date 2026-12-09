// Independent FBX syntax/geometry read using Three.js's importer (no browser required).
(async()=>{
  const fs=require('node:fs');
  const {FBXLoader}=await import('three/addons/loaders/FBXLoader.js');
  const file=process.argv[2];
  if(!file)throw Error('Usage: node viewer/tests/exchange-fbx.cjs /path/to/model.fbx [mesh-count] [triangle-count]');
  const bytes=fs.readFileSync(file);
  const scene=new FBXLoader().parse(bytes.buffer.slice(bytes.byteOffset,bytes.byteOffset+bytes.byteLength),'');
  let count=0,triangles=0;
  scene.traverse(o=>{if(o.isMesh){count++;triangles+=(o.geometry.index?.count??o.geometry.attributes.position.count)/3;}});
  if(count===0||triangles===0)throw Error('No FBX meshes');
  if(process.argv[3]&&count!==Number(process.argv[3]))throw Error(`Unexpected mesh count ${count}`);
  if(process.argv[4]&&triangles!==Number(process.argv[4]))throw Error(`Unexpected triangle count ${triangles}`);
  console.log('PASS independent Three.js FBX importer:',count,'meshes',triangles,'triangles');
})().catch(e=>{console.error(e);process.exit(1)});

import * as T from 'three';
import {OrbitControls} from 'three/addons/controls/OrbitControls.js';
import {GLTFLoader} from 'three/addons/loaders/GLTFLoader.js';
const $=(s:string)=>document.querySelector(s) as HTMLElement;
const viewport=$('#viewport');
const renderer=new T.WebGLRenderer({antialias:true});renderer.setPixelRatio(Math.min(devicePixelRatio,2));renderer.localClippingEnabled=true;viewport.append(renderer.domElement);
const scene=new T.Scene();scene.background=new T.Color('#101b2b');
const camera=new T.PerspectiveCamera(40,1,.01,100000);camera.up.set(0,0,1);
const controls=new OrbitControls(camera,renderer.domElement);controls.enableDamping=true;
scene.add(new T.HemisphereLight(0xffffff,0x384451,2));const sun=new T.DirectionalLight(0xffffff,3);sun.position.set(100,-100,200);scene.add(sun);
const grid=new T.GridHelper(300,30,0x3b5266,0x233448);grid.rotation.x=Math.PI/2;scene.add(grid,new T.AxesHelper(25));
let model:T.Object3D|null=null, manifest:any, selected:T.Object3D|null=null, box=new T.Box3(), helper:T.Box3Helper|null=null,pin:any=null;
const clipping=new T.Plane(new T.Vector3(0,0,-1),1e9);const ray=new T.Raycaster();
const token=fetch('/api/v1/session').then(r=>r.json()).then(v=>v.token);
function resize(){const w=viewport.clientWidth,h=viewport.clientHeight;renderer.setSize(w,h);camera.aspect=w/h;camera.updateProjectionMatrix()}window.addEventListener('resize',resize);resize();
renderer.setAnimationLoop(()=>{controls.update();renderer.render(scene,camera)});
function frame(view='iso'){const c=box.getCenter(new T.Vector3()),d=Math.max(box.getSize(new T.Vector3()).length(),1);const directions:any={iso:[1,-1,.8],front:[0,-1,0],back:[0,1,0],left:[-1,0,0],right:[1,0,0],top:[0,0,1],bottom:[0,0,-1]};camera.position.copy(c).add(new T.Vector3(...directions[view]).normalize().multiplyScalar(d*1.6));camera.near=d/1000;camera.far=d*100;camera.updateProjectionMatrix();controls.target.copy(c);controls.update()}
document.querySelectorAll('[data-view]').forEach(b=>b.addEventListener('click',()=>frame((b as HTMLElement).dataset.view)));
function select(id:string){selected=null;model?.traverse(o=>{if(o.userData.entity_id===id||o.name===id)selected=o});$('#status').textContent=`Selected ${id} · ${manifest?.units.length}`}
async function load(asset:string){manifest=await fetch(`/api/v1/bundles/${asset}/manifest.json`).then(r=>r.json());if(model){scene.remove(model);model.traverse((o:any)=>{o.geometry?.dispose();if(o.material)[o.material].flat().forEach(m=>m.dispose())})}const gltf=await new GLTFLoader().loadAsync(`/api/v1/bundles/${asset}/model.glb`);model=gltf.scene;model.rotation.x=Math.PI/2;model.scale.setScalar(1000);scene.add(model);box.setFromObject(model);frame();$('#version').textContent=manifest.scene_version;$('#tree').replaceChildren();manifest.parts.forEach((p:any)=>{const b=document.createElement('button');b.textContent=p.name;b.onclick=()=>select(p.entity_id);$('#tree').append(b)});const report=await fetch(`/api/v1/bundles/${asset}/report.json`).then(r=>r.json());$('#qa').textContent=JSON.stringify(report.summary,null,2)+'\nRendering is not proof of validity.';pin=null;$('#pin').textContent='';}
fetch('/api/v1/bundles').then(r=>r.json()).then(async list=>{const select=$('#assets') as HTMLSelectElement;select.replaceChildren();for(const a of list){const o=document.createElement('option');o.value=a.asset_id;o.textContent=`${a.scene_id} / ${a.scene_version}`;select.append(o)}select.onchange=()=>load(select.value).catch(error);if(list.length)await load(list[0].asset_id);else $('#status').textContent='No review bundles yet. Build headlessly, then call viewer.bundle.create.'}).catch(error);
function error(e:any){$('#status').textContent=String(e)}
$('#wire').onclick=()=>model?.traverse((o:any)=>{if(o.isMesh)[o.material].flat().forEach(m=>m.wireframe=!m.wireframe)});
$('#bounds').onclick=()=>{if(helper){scene.remove(helper);helper=null}else{helper=new T.Box3Helper(box,0x78dfcc);scene.add(helper)}};
$('#show').onclick=()=>model?.traverse(o=>o.visible=true);
$('#isolate').onclick=()=>{if(!selected)return;model?.traverse((o:any)=>{if(o.isMesh)o.visible=o===selected||!!selected?.getObjectById(o.id)})};
$('#clip').oninput=(e:any)=>{const t=e.target.value/100;clipping.constant=t===1?1e9:box.min.z+(box.max.z-box.min.z)*t;model?.traverse((o:any)=>{if(o.isMesh)[o.material].flat().forEach(m=>{m.clippingPlanes=[clipping];m.needsUpdate=true})})};
renderer.domElement.ondblclick=e=>{if(!model)return;const r=renderer.domElement.getBoundingClientRect();ray.setFromCamera(new T.Vector2((e.clientX-r.left)/r.width*2-1,-(e.clientY-r.top)/r.height*2+1),camera);const hit=ray.intersectObject(model,true).find(h=>h.object.visible);if(!hit)return;let o:T.Object3D|null=hit.object;while(o&&!o.userData.entity_id)o=o.parent;const id=o?.userData.entity_id;if(!id)return;pin={entity_id:id,position:{value:hit.point.toArray(),unit:manifest.units.length,frame:'world'}};select(id);$('#pin').textContent=JSON.stringify(pin,null,2)};
$('#send').onclick=async()=>{try{if(!pin)throw Error('Double-click a model surface first.');const text=($('#note') as HTMLTextAreaElement).value.trim();if(!text)throw Error('Enter a revision note.');const annotation={annotation_id:'ann_'+crypto.randomUUID().replaceAll('-',''),asset_id:manifest.asset_id,scene_version:manifest.scene_version,created_at:new Date().toISOString(),...pin,text,status:'open'};const res=await fetch('/api/v1/tools/viewer.annotation.create',{method:'POST',headers:{'Content-Type':'application/json','X-Splendor-Session':await token},body:JSON.stringify({annotation})});const result=await res.json();if(result.error)throw Error(result.error.message);$('#status').textContent='Annotation saved to exact asset, scene version, and entity.'}catch(e){error(e)}};

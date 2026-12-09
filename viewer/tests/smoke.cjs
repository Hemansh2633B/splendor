// Run after `cargo run -p splendor-operations --example enclosure` and starting splendor-server.
const { chromium } = require('playwright-core');
const bundledChromium = require('@sparticuz/chromium').default;
(async()=>{
 const browser=await chromium.launch({executablePath:await bundledChromium.executablePath(),args:[...bundledChromium.args.filter(arg=>!['--disable-web-security','--disable-site-isolation-trials','--allow-running-insecure-content'].includes(arg)),'--enable-webgl','--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader'],headless:true});
 const page=await browser.newPage({viewport:{width:1440,height:1000}});const errors=[];
 page.on('pageerror',e=>errors.push(String(e)));
 await page.goto(process.env.SPLENDOR_TEST_URL||'http://127.0.0.1:3210');
 await page.waitForFunction(()=>document.querySelector('#tree').children.length===6);
 await page.getByRole('button',{name:'Front',exact:true}).click();
 await page.getByRole('button',{name:'Wireframe',exact:true}).click();
 await page.getByRole('button',{name:'Bounds',exact:true}).click();
 await page.getByRole('button',{name:'removable lid',exact:true}).click();
 await page.getByRole('button',{name:'Isolate',exact:true}).click();
 await page.getByRole('button',{name:'Show all',exact:true}).click();
 await page.getByRole('button',{name:'Isometric',exact:true}).click();
 await page.locator('canvas').dblclick({position:{x:570,y:400}});
 const forbidden=await page.evaluate(()=>fetch('/api/v1/tools/scene.create',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'}).then(r=>r.status));
 if(forbidden!==403)throw Error('Write without session was accepted');
 const token=await page.evaluate(()=>fetch('/api/v1/session').then(r=>r.json()).then(j=>j.token));
 const wrongOrigin=await page.request.post('http://127.0.0.1:3210/api/v1/tools/scene.create',{headers:{Origin:'http://evil.invalid','X-Splendor-Session':token},data:{}});
 if(wrongOrigin.status()!==403)throw Error('Cross-origin write accepted');
 await page.screenshot({path:'/tmp/splendor-viewer.png'});
 if(errors.length)throw Error(errors.join('\n'));
 console.log('PASS: rendered six parts, camera presets, wireframe, bounds, selection, isolate/show, forbidden writes, no JS exceptions');
 await browser.close();
})().catch(e=>{console.error(e);process.exit(1)});

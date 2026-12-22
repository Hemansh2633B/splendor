// Screenshots of the Supra study in the real viewer; run after the recipes with splendor-server up.
const { chromium } = require('playwright-core');
const bundled = require('@sparticuz/chromium').default;
const PARTS = 136;
(async () => {
  const browser = await chromium.launch({
    executablePath: await bundled.executablePath(),
    args: [...bundled.args.filter(a => !['--disable-web-security', '--disable-site-isolation-trials', '--allow-running-insecure-content'].includes(a)),
      '--enable-webgl', '--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
    headless: true
  });
  const page = await browser.newPage({ viewport: { width: 1600, height: 1050 } });
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto(process.env.SPLENDOR_TEST_URL || 'http://127.0.0.1:3210');
  await page.waitForFunction(n => document.querySelector('#tree').children.length === n, PARTS, { timeout: 120000 });
  // Enough frames for the orbit damping to settle, however slowly they render.
  const settle = () => page.evaluate(() => new Promise(done => {
    let frames = 0;
    const tick = () => ++frames < 120 ? requestAnimationFrame(tick) : done();
    requestAnimationFrame(tick);
  }));
  // Start from a view preset, orbit by [azimuth, lowering] degrees, zoom in, then move the
  // car by `pan` pixels to centre it.
  async function capture(preset, [turn, lower], zoom, file, pan) {
    await page.getByRole('button', { name: preset, exact: true }).click();
    await settle();
    const box = await page.locator('canvas').boundingBox();
    const x = box.x + box.width / 2, y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    if (turn || lower) {
      // OrbitControls turns a full circle for a drag of one canvas height.
      await page.mouse.down();
      await page.mouse.move(x + turn / 360 * box.height, y - lower / 360 * box.height, { steps: 20 });
      await page.mouse.up();
    }
    for (let i = 0; i < zoom; i++) await page.mouse.wheel(0, -100);
    await settle();
    if (pan) {
      await page.mouse.move(x, y);
      await page.mouse.down({ button: 'right' });
      await page.mouse.move(x + pan[0], y + pan[1], { steps: 20 });
      await page.mouse.up({ button: 'right' });
      await settle();
    }
    await page.screenshot({ path: `artifacts/supra/${file}.png` });
  }
  await capture('Isometric', [0, 16], 11, 'front-three-quarter', [-99, -96]);
  await capture('Isometric', [100, 14], 11, 'rear-three-quarter', [137, -112]);
  await capture('Front', [0, 0], 8, 'side');
  if (errors.length) throw Error(errors.join('\n'));
  console.log(`PASS ${PARTS} visible parts, 3 real viewer screenshots, no page errors`);
  await browser.close();
})().catch(e => { console.error(e); process.exit(1); });

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { buildSync } = require('esbuild');
const Module = require('node:module');
const path = require('node:path');
const code = buildSync({ entryPoints: [path.join(__dirname, '../src/review-math.ts')], bundle: true, platform: 'node', format: 'cjs', write: false }).outputFiles[0].text;
const mod = new Module(__filename); mod._compile(code, __filename);
const { measure, metersPerUnit, convertPoint, orthographicExtents, annotationPoint } = mod.exports;
test('canonical units convert without assuming every scene uses mm', () => {
  assert.equal(metersPerUnit('mm'), .001);
  assert.equal(metersPerUnit('m'), 1);
  assert.deepEqual(convertPoint([1, 2, 3], 'm', 'mm'), [1000, 2000, 3000]);
  assert.ok(Math.abs(convertPoint([25.4, 0, 0], 'mm', 'in')[0] - 1) < 1e-12);
  assert.throws(() => metersPerUnit('unknown'));
  assert.throws(() => metersPerUnit('toString'));
  assert.throws(() => metersPerUnit('__proto__'));
});
test('two-point measurements preserve signed deltas and reject nonfinite input', () => {
  assert.deepEqual(measure([0, 0, 0], [3, 4, 0]), { distance: 5, delta: [3, 4, 0] });
  assert.deepEqual(measure([1, 2, 3], [1, 2, 3]), { distance: 0, delta: [0, 0, 0] });
  assert.equal(measure([3, 4, 0], [0, 0, 0]).distance, 5);
  assert.throws(() => measure([NaN, 0, 0], [1, 2, 3]));
});
test('orthographic extents keep aspect and zoom consistent', () => {
  assert.deepEqual(orthographicExtents(100, 2), { left: -100, right: 100, top: 50, bottom: -50 });
  assert.equal(orthographicExtents(100, 2, 2).top, 25);
  assert.throws(() => orthographicExtents(1, 0));
});
test('saved pins are exact-version and asset scoped, with explicit unit conversion', () => {
  const a = { asset_id: 'asset', scene_version: 'v1', position: { frame: 'world', unit: 'cm', value: [1, 2, 3] } };
  assert.deepEqual(annotationPoint(a, 'asset', 'v1', 'mm'), [10, 20, 30]);
  assert.equal(annotationPoint(a, 'other', 'v1', 'mm'), null);
  assert.equal(annotationPoint(a, 'asset', 'v2', 'mm'), null);
  assert.equal(annotationPoint({ ...a, position: { ...a.position, frame: 'local' } }, 'asset', 'v1', 'mm'), null);
  assert.equal(annotationPoint({ ...a, position: { ...a.position, value: [Infinity, 0, 0] } }, 'asset', 'v1', 'mm'), null);
});

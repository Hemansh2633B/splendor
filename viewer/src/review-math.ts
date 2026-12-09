/** Canonical review math, independent of rendering and DOM state. */
export type Point = [number, number, number];
const millimeters: Record<string, number> = { mm: 1, cm: 10, m: 1000, in: 25.4, ft: 304.8 };
export function metersPerUnit(unit: string): number {
  if (!Object.hasOwn(millimeters, unit)) throw new Error(`Unsupported review length unit: ${unit}`);
  return millimeters[unit] / 1000;
}
export function convertPoint(point: Point, from: string, to: string): Point {
  if (point.length !== 3 || !point.every(Number.isFinite)) throw new Error('Invalid world point');
  const ratio = metersPerUnit(from) / metersPerUnit(to);
  return point.map(v => v * ratio) as Point;
}
export function measure(a: Point, b: Point) {
  if (![...a, ...b].every(Number.isFinite)) throw new Error('Invalid measurement');
  const delta = b.map((v, i) => v - a[i]) as Point;
  return { delta, distance: Math.hypot(...delta) };
}
export function orthographicExtents(height: number, aspect: number, zoom = 1) {
  if (![height, aspect, zoom].every(v => Number.isFinite(v) && v > 0)) throw new Error('Invalid camera extent');
  const half = height / (2 * zoom);
  return { left: -half * aspect, right: half * aspect, top: half, bottom: -half };
}
export function annotationPoint(annotation: any, asset: string, version: string, unit: string): Point | null {
  if (annotation.asset_id !== asset || annotation.scene_version !== version || annotation.position?.frame !== 'world') return null;
  try { return convertPoint(annotation.position.value, annotation.position.unit ?? unit, unit); }
  catch { return null; }
}

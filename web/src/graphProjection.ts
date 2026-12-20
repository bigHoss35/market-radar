/** Perspective projection of deterministic 3D coordinates. Distances have no domain meaning. */
export function projectNode(index: number, count: number, yaw: number, pitch: number, zoom: number) {
  if (index === 0) return { x: 400, y: 280, scale: 1, depth: 0 };
  const latitude = Math.acos(1 - 2 * ((index - .5) / Math.max(1, count - 1)));
  const longitude = index * Math.PI * (3 - Math.sqrt(5));
  const x = 205 * Math.sin(latitude) * Math.cos(longitude);
  const y = 205 * Math.cos(latitude);
  const z = 205 * Math.sin(latitude) * Math.sin(longitude);
  const rx = x * Math.cos(yaw) + z * Math.sin(yaw);
  const rz = z * Math.cos(yaw) - x * Math.sin(yaw);
  const ry = y * Math.cos(pitch) - rz * Math.sin(pitch);
  const depth = y * Math.sin(pitch) + rz * Math.cos(pitch);
  const scale = 700 / (700 - depth);
  const boundedZoom = Math.max(.65, Math.min(1.25, zoom));
  return { x: 400 + rx * scale * boundedZoom, y: 280 + ry * scale * boundedZoom, scale, depth };
}

/** Java 26.2 InventoryScreen.extractEntityInInventoryFollowsMouse:
 * 49×70 GUI region, size 30; atan(offset / 40), body/head 20°, pitch −20°.
 * Keep this separate from the orbit camera used by the large skin viewer.
 */
export function inventoryPose(
  width: number,
  height: number,
  x: number,
  y: number,
) {
  const guiScale = height / 70;
  const horizontal = Math.atan((width / 2 - x) / guiScale / 40);
  const vertical = Math.atan((height / 2 - y) / guiScale / 40);
  return {
    bodyYaw: -horizontal * 20,
    headYaw: -horizontal * 20,
    headPitch: -vertical * 20,
    pitch: vertical * 20,
  };
}

/** Orthographic GUI placement, not the perspective/world-nameplate camera. */
export function inventoryProjection(
  width: number,
  height: number,
  pitch: number,
) {
  const scale = (height * 30) / 70;
  // GUI entity Z faces away from this renderer's observer: reflect its X tilt.
  const angle = (-pitch * Math.PI) / 180;
  const c = Math.cos(angle),
    s = Math.sin(angle);
  const y = 1.8 / 2 + 0.0625;
  const sx = (2 * scale) / width,
    sy = (2 * scale) / height;
  return new Float32Array([
    sx,
    0,
    0,
    0,
    0,
    sy * c,
    -s / 16,
    0,
    0,
    -sy * s,
    -c / 16,
    0,
    0,
    -y * sy,
    0,
    1,
  ]);
}

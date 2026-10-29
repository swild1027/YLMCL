export type Vec3 = readonly [number, number, number];
export const radians = (degrees: number) => (degrees * Math.PI) / 180;
export const normalize = (v: Vec3): [number, number, number] => {
  const n = Math.hypot(...v) || 1;
  return [v[0] / n, v[1] / n, v[2] / n];
};
export const cross = (a: Vec3, b: Vec3): [number, number, number] => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
export const dot = (a: Vec3, b: Vec3) =>
  a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export function multiply(a: Float32Array, b: Float32Array) {
  const out = new Float32Array(16);
  for (let c = 0; c < 4; c++)
    for (let r = 0; r < 4; r++)
      for (let k = 0; k < 4; k++) out[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return out;
}
export function perspective(
  fov: number,
  aspect: number,
  near = 0.05,
  far = 128,
) {
  const f = 1 / Math.tan(radians(fov) / 2);
  return new Float32Array([
    f / aspect,
    0,
    0,
    0,
    0,
    f,
    0,
    0,
    0,
    0,
    (far + near) / (near - far),
    -1,
    0,
    0,
    (2 * far * near) / (near - far),
    0,
  ]);
}
export function orbit(
  yaw: number,
  pitch: number,
  distance: number,
  target: Vec3 = [0, 1.13, 0],
) {
  const a = radians(yaw),
    e = radians(pitch);
  const eye: Vec3 = [
    target[0] + distance * Math.sin(a) * Math.cos(e),
    target[1] + distance * Math.sin(e),
    target[2] + distance * Math.cos(a) * Math.cos(e),
  ];
  const back = normalize([
      eye[0] - target[0],
      eye[1] - target[1],
      eye[2] - target[2],
    ]),
    right = normalize(cross([0, 1, 0], back)),
    up = cross(back, right);
  const view = new Float32Array([
    right[0],
    up[0],
    back[0],
    0,
    right[1],
    up[1],
    back[1],
    0,
    right[2],
    up[2],
    back[2],
    0,
    -dot(right, eye),
    -dot(up, eye),
    -dot(back, eye),
    1,
  ]);
  return { eye, right, up, back, view };
}
export function rotate(
  v: Vec3,
  yaw: number,
  pitch = 0,
  roll = 0,
): [number, number, number] {
  const a = radians(yaw),
    b = radians(pitch),
    c = roll;
  const x = v[0] * Math.cos(c) - v[1] * Math.sin(c),
    y = v[0] * Math.sin(c) + v[1] * Math.cos(c);
  const yy = y * Math.cos(b) - v[2] * Math.sin(b),
    z = y * Math.sin(b) + v[2] * Math.cos(b);
  return [
    x * Math.cos(a) + z * Math.sin(a),
    yy,
    -x * Math.sin(a) + z * Math.cos(a),
  ];
}
export function project(v: Vec3, m: Float32Array) {
  const w = m[3] * v[0] + m[7] * v[1] + m[11] * v[2] + m[15];
  return [
    (m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12]) / w,
    (m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13]) / w,
  ] as const;
}

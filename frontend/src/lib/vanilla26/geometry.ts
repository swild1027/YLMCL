import { cubeUV, type Face } from "../skins";
import { rotate, type Vec3 } from "./math";
import { VANILLA_26_2 as V } from "./profile";

// PlayerModel/HumanoidModel cubes in vanilla model pixels, y increasing downwards.
interface Part {
  box: [number, number, number, number, number, number];
  uv: [number, number];
  pivot: Vec3;
  head?: boolean;
  roll?: number;
  inflate?: number;
  outer?: boolean;
}
export function playerVertices(
  slim: boolean,
  layers: boolean,
  bodyYaw = 0,
  headYaw = 0,
  headPitch = 0,
): Float32Array {
  const arm = slim ? 3 : 4;
  const parts: Part[] = [
    { box: [-4, -8, -4, 8, 8, 8], uv: [0, 0], pivot: [0, 0, 0], head: true },
    { box: [-4, 0, -2, 8, 12, 4], uv: [16, 16], pivot: [0, 0, 0] },
    {
      box: [slim ? -2 : -3, -2, -2, arm, 12, 4],
      uv: [40, 16],
      pivot: [-5, 2, 0],
      roll: 0.1,
    },
    {
      box: [-1, -2, -2, arm, 12, 4],
      uv: [32, 48],
      pivot: [5, 2, 0],
      roll: -0.1,
    },
    { box: [-2, 0, -2, 4, 12, 4], uv: [0, 16], pivot: [-1.9, 12, 0] },
    { box: [-2, 0, -2, 4, 12, 4], uv: [16, 48], pivot: [1.9, 12, 0] },
  ];
  if (layers) {
    const uv: [number, number][] = [
      [32, 0],
      [16, 32],
      [40, 32],
      [48, 48],
      [0, 32],
      [0, 48],
    ];
    parts.push(
      ...parts.map((p, i) => ({
        ...p,
        uv: uv[i],
        inflate: i === 0 ? 0.5 : 0.25,
        outer: true,
      })),
    );
  }
  const result: number[] = [];
  for (const part of parts) {
    const [x, y, z, w, h, d] = part.box,
      f = part.inflate ?? 0,
      atlas = cubeUV(...part.uv, w, h, d);
    const x0 = x - f,
      x1 = x + w + f,
      y0 = y - f,
      y1 = y + h + f,
      z0 = z - f,
      z1 = z + d + f;
    const quads: Record<Face, Vec3[]> = {
      front: [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
      ],
      back: [
        [x1, y0, z1],
        [x0, y0, z1],
        [x0, y1, z1],
        [x1, y1, z1],
      ],
      right: [
        [x0, y0, z1],
        [x0, y0, z0],
        [x0, y1, z0],
        [x0, y1, z1],
      ],
      left: [
        [x1, y0, z0],
        [x1, y0, z1],
        [x1, y1, z1],
        [x1, y1, z0],
      ],
      top: [
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y0, z0],
        [x0, y0, z0],
      ],
      bottom: [
        [x0, y1, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x0, y1, z1],
      ],
    };
    const normals: Record<Face, Vec3> = {
      front: [0, 0, -1],
      back: [0, 0, 1],
      right: [-1, 0, 0],
      left: [1, 0, 0],
      top: [0, -1, 0],
      bottom: [0, 1, 0],
    };
    for (const face of Object.keys(quads) as Face[]) {
      const [u, v, uw, vh] = atlas[face];
      const tex = [
        [u, v],
        [u + uw, v],
        [u + uw, v + vh],
        [u, v + vh],
      ];
      for (const index of [0, 2, 1, 0, 3, 2]) {
        let p = quads[face][index];
        let n = normals[face];
        if (part.head) {
          // Model Z points towards the back; world Z points towards the observer.
          p = rotate(p, -headYaw, headPitch);
          n = rotate(n, -headYaw, headPitch);
        }
        if (part.roll) {
          p = rotate(p, 0, 0, part.roll);
          n = rotate(n, 0, 0, part.roll);
        }
        p = [p[0] + part.pivot[0], p[1] + part.pivot[1], p[2] + part.pivot[2]];
        const world = rotate(
          [
            p[0] * V.modelPixel * V.playerScale,
            (V.modelTranslation - p[1] * V.modelPixel) * V.playerScale,
            -p[2] * V.modelPixel * V.playerScale,
          ],
          bodyYaw,
        );
        const normal = rotate([n[0], -n[1], -n[2]], bodyYaw);
        result.push(
          ...world,
          tex[index][0] / 64,
          tex[index][1] / 64,
          ...normal,
        );
      }
    }
  }
  return new Float32Array(result);
}

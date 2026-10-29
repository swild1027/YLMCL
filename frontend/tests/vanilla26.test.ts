import assert from "node:assert/strict";
import test from "node:test";
import {
  VANILLA_26_2 as V,
  NAME_ANCHOR_Y,
  MODEL_HEAD_TOP,
} from "../src/lib/vanilla26/profile";
import {
  orbit,
  multiply,
  perspective,
  project,
  dot,
} from "../src/lib/vanilla26/math";
import { playerVertices } from "../src/lib/vanilla26/geometry";

test("26.2 name anchor is independent of the player mesh scale", () => {
  assert.equal(NAME_ANCHOR_Y, 2.299999952316284);
  assert.equal(MODEL_HEAD_TOP, 0.9375 * (1.5010000467300415 + 0.5));
  assert.ok(NAME_ANCHOR_Y - MODEL_HEAD_TOP > 0.42);
  assert.equal(V.namePixel, Math.fround(0.025));
  assert.equal(V.textShadow, false);
});
test("billboard axes face the observer at front, side, rear and elevated views", () => {
  for (const yaw of [0, 45, 90, 180, 270, 360])
    for (const pitch of [-40, 0, 40]) {
      const camera = orbit(yaw, pitch, 2.65);
      assert.ok(Math.abs(dot(camera.right, camera.up)) < 1e-10);
      assert.ok(Math.abs(dot(camera.right, camera.back)) < 1e-10);
      const matrix = multiply(perspective(70, 1), camera.view);
      const center = [0, NAME_ANCHOR_Y, 0] as const;
      const p = project(center, matrix),
        r = project(
          [
            camera.right[0] * 0.1,
            NAME_ANCHOR_Y + camera.right[1] * 0.1,
            camera.right[2] * 0.1,
          ],
          matrix,
        );
      assert.ok(r[0] > p[0]);
      assert.ok(Math.abs(r[1] - p[1]) < 1e-5);
    }
});
test("standing mesh uses vanilla height and classic/slim arm bounds at every yaw", () => {
  for (const slim of [false, true])
    for (const yaw of [0, 90, 180, 270]) {
      const mesh = playerVertices(slim, false, yaw);
      let top = -Infinity,
        bottom = Infinity;
      for (let i = 1; i < mesh.length; i += 8) {
        top = Math.max(top, mesh[i]);
        bottom = Math.min(bottom, mesh[i]);
      }
      assert.ok(Math.abs(top - MODEL_HEAD_TOP) < 1e-6);
      assert.ok(bottom > 0 && bottom < 0.002);
      assert.equal(mesh.length, 6 * 6 * 6 * 8);
    }
});

test("look-at turns the head towards the cursor while preserving face texture coordinates", () => {
  const resting = playerVertices(false, false);
  const looking = playerVertices(false, false, 16, 18, 15);
  assert.ok(
    looking[5] > 0.5,
    "head and body both look to the observer’s right",
  );
  assert.ok(looking[6] < 0, "positive screen Y looks down");
  for (let i = 0; i < 6 * 8; i += 8) {
    assert.equal(looking[i + 3], resting[i + 3]);
    assert.equal(looking[i + 4], resting[i + 4]);
  }
});

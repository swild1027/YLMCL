import assert from "node:assert/strict";
import test from "node:test";
import {
  inventoryPose,
  inventoryProjection,
} from "../src/lib/vanilla26/inventory";
import { project } from "../src/lib/vanilla26/math";

test("inventory preview follows the vanilla atan curve in GUI pixels at any display scale", () => {
  const a = inventoryPose(49, 70, 10, 20);
  assert.deepEqual(inventoryPose(98, 140, 20, 40), a);
  assert.ok(Math.abs(a.bodyYaw + Math.atan((24.5 - 10) / 40) * 20) < 1e-10);
  assert.equal(a.bodyYaw, a.headYaw);
  assert.equal(a.headPitch, -a.pitch);
  assert.equal(Math.abs(inventoryPose(49, 70, 24.5, 35).bodyYaw), 0);
  assert.ok(inventoryPose(49, 70, 100000, 35).bodyYaw < 32);
});

test("inventory projection keeps pixel size independent of depth and centers the vanilla GUI pivot", () => {
  const matrix = inventoryProjection(196, 140, 0);
  assert.deepEqual(
    project([0, 0.9625, 0], matrix).map((v) => Math.round(v * 1e6)),
    [0, 0],
  );
  assert.equal(
    project([0.5, 1, 0], matrix)[0],
    project([0.5, 1, 5], matrix)[0],
  );
});

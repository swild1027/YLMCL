import test from "node:test";
import assert from "node:assert/strict";
import {
  describeInstanceComponents,
  describeInstanceInstallState,
  describeInstanceJava,
  describeInstanceSource,
} from "../src/lib/instanceDisplay";

// Shapes mirror the frozen M3 samples (fixtures/m3/support-matrix.json) and the
// contract DTO. Values are not read from disk and no support claim is made.

test("source keeps adapter and note only when the service provided them", () => {
  assert.equal(
    describeInstanceSource({
      kind: "official",
      id: "mojang",
      adapter: "mojang-version-manifest-v2",
      note: "manifest",
    }),
    "official · mojang · 适配器 mojang-version-manifest-v2 · manifest",
  );
  assert.equal(
    describeInstanceSource({ kind: "local", id: "local-pack" }),
    "local · local-pack",
  );
});

test("components keep exact ids and versions without loader inference", () => {
  assert.equal(
    describeInstanceComponents([
      { id: "game", version: "1.20.1", source: "official" },
      { id: "fabric-loader", version: "0.20.1", source: "fabric" },
    ]),
    "game: 1.20.1（official） · fabric-loader: 0.20.1（fabric）",
  );
  assert.equal(
    describeInstanceComponents([{ id: "game", version: "1.8.9" }]),
    "game: 1.8.9",
  );
  assert.equal(describeInstanceComponents([]), "无组件记录");
});

test("install state presents the service fact in player-facing language", () => {
  assert.equal(
    describeInstanceInstallState({ installed: true, install_revision: 2 }),
    "已安装",
  );
  assert.equal(
    describeInstanceInstallState({ installed: false, install_revision: 0 }),
    "待安装",
  );
});

test("java reports an unobserved major instead of guessing a match", () => {
  assert.equal(describeInstanceJava(undefined), "自动选择");
  assert.equal(
    describeInstanceJava({ path: "C:/Java/bin/java.exe" }),
    "主版本未观测 · C:/Java/bin/java.exe",
  );
  assert.equal(
    describeInstanceJava({ path: "C:/Java/bin/java.exe", major: 17 }),
    "主版本 17 · C:/Java/bin/java.exe",
  );
  assert.equal(
    describeInstanceJava({ path: "C:/Java8/bin/java.exe", major: 8 }),
    "主版本 8 · C:/Java8/bin/java.exe",
  );
});

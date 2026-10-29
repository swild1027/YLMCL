import assert from "node:assert/strict";
import test from "node:test";
import {
  cubeUV,
  resolveSkin,
  skinManagementTarget,
  validPlayerSkin,
  readSkinFile,
} from "../src/lib/skins";

test("the renderer and face avatar resolve the same per-account texture", () => {
  const account = {
    name: "PlayerOne",
    type: "offline",
    skin: {
      source: "/minecraft/alex.png",
      model: "slim",
      origin: "local",
      label: "Alex",
    },
  } as const;
  assert.equal(resolveSkin(account).source, "/minecraft/alex.png");
  assert.equal(resolveSkin(account).model, "slim");
  assert.equal(
    resolveSkin({ name: "PlayerTwo", type: "offline" }).source,
    "/minecraft/steve.png",
  );
});
test("management destinations follow the account provider and preserve the configured skin site", () => {
  assert.deepEqual(
    skinManagementTarget({ name: "Explorer", type: "offline" }),
    { kind: "folder", player: "Explorer" },
  );
  assert.deepEqual(
    skinManagementTarget({ name: "Explorer", type: "microsoft" }),
    {
      kind: "website",
      url: "https://www.minecraft.net/msaprofile/mygames/editskin",
    },
  );
  assert.deepEqual(
    skinManagementTarget({
      name: "Explorer",
      type: "littleskin",
      serverUrl: "https://skins.example.org/custom/",
    }),
    { kind: "website", url: "https://skins.example.org/custom/user/closet" },
  );
  assert.throws(() =>
    skinManagementTarget({ name: "../escape", type: "offline" }),
  );
  assert.throws(() =>
    skinManagementTarget({
      name: "Explorer",
      type: "littleskin",
      serverUrl: "https://user:password@skins.example.org",
    }),
  );
});
test("skin sources reject executable URLs, invalid models and oversized embedded files", () => {
  assert.ok(
    validPlayerSkin({
      source: "/minecraft/steve.png",
      model: "classic",
      origin: "account",
      label: "Cached",
    }),
  );
  for (const source of [
    "javascript:alert(1)",
    "data:image/svg+xml;base64,AAAA",
    "https://example.org/skin.png",
    "data:image/png;base64," + "A".repeat(600000),
  ])
    assert.equal(
      validPlayerSkin({
        source,
        model: "classic",
        origin: "local",
        label: "bad",
      }),
      false,
    );
  assert.equal(
    validPlayerSkin({
      source: "/minecraft/steve.png",
      model: "wide",
      origin: "local",
      label: "bad",
    }),
    false,
  );
});
test("UV regions map the front face, hat and slim arm to distinct atlas pixels", () => {
  assert.deepEqual(cubeUV(0, 0, 8, 8, 8).front, [8, 8, 8, 8]);
  assert.deepEqual(cubeUV(32, 0, 8, 8, 8).front, [40, 8, 8, 8]);
  assert.deepEqual(cubeUV(40, 16, 3, 12, 4).front, [44, 20, 3, 12]);
  assert.deepEqual(cubeUV(40, 16, 3, 12, 4).back, [51, 20, 3, 12]);
});
test("invalid image input is rejected before browser decoding or state mutation", async () => {
  await assert.rejects(
    readSkinFile(
      new File(["<svg/>"], "skin.png", { type: "image/png" }),
      "classic",
    ),
    /有效的 PNG/,
  );
  await assert.rejects(
    readSkinFile(new File([new Uint8Array(300000)], "huge.png"), "classic"),
    /256 KB/,
  );
  const header = new Uint8Array(24);
  header.set([137, 80, 78, 71, 13, 10, 26, 10]);
  const view = new DataView(header.buffer);
  view.setUint32(16, 64);
  view.setUint32(20, 32);
  await assert.rejects(
    readSkinFile(new File([header], "legacy.png"), "slim"),
    /经典模型/,
  );
  view.setUint32(16, 128);
  await assert.rejects(
    readSkinFile(new File([header], "invalid.png"), "classic"),
    /64×64/,
  );
});

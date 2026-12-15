import assert from "node:assert/strict";
import { mkdtemp, mkdir, readdir, readFile, rename, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { withTestWindow } from "./window-fixture.mjs";

async function scratch(t) {
  const root = await mkdtemp(join(tmpdir(), "ylmcl-window-fixture-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await writeFile(join(root, "keep.txt"), "unrelated");
  return root;
}

for (const interrupted of [false, true]) {
  test("discard only this window's inputs after " + (interrupted ? "a failure" : "success"), async (t) => {
    const root = await scratch(t);
    let known;
    const result = withTestWindow(root, async (dir) => {
      known = dir;
      assert.equal(await readFile(join(dir, ".ylmcl-test-root"), "utf8"), "");
      await mkdir(join(dir, "pack", "Client", ".minecraft", "versions"), { recursive: true });
      await mkdir(join(dir, "data"));
      await mkdir(join(dir, "webview"));
      await writeFile(join(dir, "game.zip"), "archive");
      await writeFile(join(dir, "game-window.json"), "{}");
      if (interrupted) throw Error("expected failure");
      return 15;
    });
    if (interrupted) await assert.rejects(result, /expected failure/);
    else assert.equal(await result, 15);
    assert.deepEqual(await readdir(known), ["game-window.json"]);
    assert.equal(await readFile(join(root, "keep.txt"), "utf8"), "unrelated");
  });
}

test("a replacement cannot turn cleanup into a deletion of someone else's files", async (t) => {
  const root = await scratch(t);
  let known;
  await assert.rejects(withTestWindow(root, async (dir) => {
    known = dir;
    await rename(dir, join(root, "parked"));
    await mkdir(dir);
    await writeFile(join(dir, "game.zip"), "keep");
  }), /folder changed/);
  assert.equal(await readFile(join(known, "game.zip"), "utf8"), "keep");
});

test("a substituted junction is never followed", async (t) => {
  const root = await scratch(t);
  const unrelated = join(root, "unrelated");
  await mkdir(unrelated);
  await writeFile(join(unrelated, "world.txt"), "keep");
  let known;
  await assert.rejects(withTestWindow(root, async (dir) => {
    known = dir;
    await symlink(unrelated, join(dir, "pack"), process.platform === "win32" ? "junction" : "dir");
  }), /Unexpected link/);
  assert.equal(await readFile(join(unrelated, "world.txt"), "utf8"), "keep");
  assert.ok((await readdir(known)).includes(".ylmcl-test-root"));
});

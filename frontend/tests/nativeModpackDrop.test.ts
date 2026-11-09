import test from "node:test";
import assert from "node:assert/strict";
import { droppedModpack } from "../src/lib/nativeModpackDrop";

test("native drop accepts one real local mrpack or zip file case-insensitively", () => {
  for (const path of [
    "C:/fixtures/Example.MRPACK",
    "C:/fixtures/Example.ZIP",
    "C:/fixtures/example.zip",
    "C:/fixtures/ftb-manifest.json",
  ])
    assert.equal(droppedModpack([path]), path);
});

test("native drop rejects links, multiple files and unsupported file formats", () => {
  for (const paths of [
    [],
    ["C:/fixtures/a.rar"],
    ["https://example.invalid/a.mrpack"],
    ["C:/fixtures/a.mrpack", "C:/fixtures/b.mrpack"],
  ])
    assert.throws(() => droppedModpack(paths));
});

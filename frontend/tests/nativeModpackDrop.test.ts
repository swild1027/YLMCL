import test from "node:test";
import assert from "node:assert/strict";
import { droppedModpack } from "../src/lib/nativeModpackDrop";

test("native drop accepts one real local Modrinth file", () => {
  assert.equal(
    droppedModpack(["C:/fixtures/Example.MRPACK"]),
    "C:/fixtures/Example.MRPACK",
  );
});

test("native drop rejects links, multiple files and unsupported archive formats", () => {
  for (const paths of [
    [],
    ["C:/fixtures/a.zip"],
    ["https://example.invalid/a.mrpack"],
    ["C:/fixtures/a.mrpack", "C:/fixtures/b.mrpack"],
  ])
    assert.throws(() => droppedModpack(paths));
});

import assert from "node:assert/strict";
import test from "node:test";
import { byteSize } from "../src/lib/byteSize";

test("small repair archives do not look empty; unavailable sizes are not zero", () => {
  assert.equal(byteSize(0), "0 B");
  assert.equal(byteSize(2488), "2.43 KiB");
  assert.equal(byteSize(1048576), "1 MiB");
  assert.equal(byteSize(null), "未知");
});

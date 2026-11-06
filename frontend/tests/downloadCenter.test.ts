import { test } from "node:test";
import { strict as assert } from "node:assert";
import {
  downloadCategories,
  downloadHash,
  parseDownloadHash,
} from "../src/lib/downloadCenter";

test("legacy links resolve to center categories", () => {
  assert.equal(parseDownloadHash("#resources").category, "mod");
  assert.equal(parseDownloadHash("#downloads").category, "tasks");
  assert.equal(
    parseDownloadHash("#download?category=unknown").category,
    "game",
  );
});
test("every category and instance context survive a route round trip", () => {
  for (const [category] of downloadCategories) {
    const hash = downloadHash(category, "example instance/一");
    assert.deepEqual(parseDownloadHash("#" + hash), {
      category,
      instance: "example instance/一",
    });
  }
});

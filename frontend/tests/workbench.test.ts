import { test } from "node:test";
import assert from "node:assert/strict";
import {
  initialWorkspace,
  parseWorkspace,
  layoutDocument,
  httpsAddress,
} from "../src/lib/personalWorkspace";
import { newer } from "../src/lib/workbenchFeeds";
test("workspace import validates display, layout, limits and HTTPS before use", () => {
  assert.deepEqual(parseWorkspace(initialWorkspace), initialWorkspace);
  for (const x of [
    { dim: 99 },
    { hidden: ["unknown"] },
    { homeUrl: "javascript:alert(1)" },
    { layout: {} },
    { tracks: [{ id: "../../track", name: "bad" }] },
  ])
    assert.throws(() => parseWorkspace(x));
  assert.throws(() => httpsAddress("https://name:password@example.test/home"));
  assert.deepEqual(
    layoutDocument({ format: "ylmcl-home/1", layout: initialWorkspace.layout }),
    initialWorkspace.layout,
  );
  assert.throws(() =>
    layoutDocument({ format: "html", layout: initialWorkspace.layout }),
  );
});
test("release checks compare numeric components and prerelease identifiers", () => {
  assert.equal(newer("0.10.0", "0.9.9"), true);
  assert.equal(newer("2.0.0-beta.10", "2.0.0-beta.9"), true);
  assert.equal(newer("2.0.0", "2.0.0-beta.10"), true);
  assert.equal(newer("2.0.0-beta.1", "2.0.0"), false);
  assert.equal(newer("2.0.0", "2.0.0"), false);
  assert.throws(() => newer("latest", "1.0.0"));
});

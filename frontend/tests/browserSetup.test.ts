import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const runner = fileURLToPath(new URL("./browser.mjs", import.meta.url));
// A regular file cannot contain this child; no dependency on the user's cache or browser.
const missing = runner + "/missing";

for (const [setting, hint] of [
  ["PLAYWRIGHT_MODULE", "Check the configured PLAYWRIGHT_MODULE"],
  ["BROWSER_EXECUTABLE", "Check the configured BROWSER_EXECUTABLE"],
]) {
  test(`browser regression stops before cases when ${setting} is invalid`, () => {
    const env = { ...process.env };
    delete env.PLAYWRIGHT_MODULE;
    delete env.BROWSER_EXECUTABLE;
    env[setting] = missing;
    const run = spawnSync(process.execPath, [runner], { env, encoding: "utf8", timeout: 20_000 });
    assert.ifError(run.error);
    assert.equal(run.status, 1);
    assert.ok(run.stderr.includes(hint), run.stderr);
    assert.ok(run.stderr.includes(missing), run.stderr);
    assert.doesNotMatch(run.stdout, /^Running /m);
  });
}

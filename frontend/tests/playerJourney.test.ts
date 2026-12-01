import { test } from "node:test";
import assert from "node:assert/strict";
import {
  receiptFromResult,
  resourceNextStep,
  diagnosticsHash,
  failedCommandScope,
} from "../src/lib/playerJourney";
import { getErrorMessage } from "../src/lib/gateway";
test("a task link never borrows another game's receipt or guesses a missing id", () => {
  const r = {
    instance_id: "world-a",
    receipt_id: "receipt-b",
    relative_path: "versions/A/mods/file.jar",
    file_name: "file.jar",
  };
  assert.deepEqual(receiptFromResult({ receipt: r }, "world-a"), r);
  assert.equal(receiptFromResult({ receipt: r }, "world-b"), null);
  assert.equal(
    receiptFromResult({ receipt: { ...r, receipt_id: "" } }, "world-a"),
    null,
  );
  assert.match(
    resourceNextStep("versions/A/game/saves/海湾/datapacks/example.zip"),
    /海湾/,
  );
  assert.match(resourceNextStep("resourcepacks/foo.zip"), /游戏.*启用/);
});
test("diagnostic return identity and command source are explicit", () => {
  const h = diagnosticsHash("name & two", "id#2");
  const p = new URLSearchParams(h.split("?")[1]);
  assert.equal(p.get("instance"), "name & two");
  assert.equal(p.get("attempt"), "id#2");
  assert.equal(failedCommandScope("pre-launch command failed"), undefined);
  assert.equal(
    failedCommandScope(
      "global pre-launch: pre-launch command failed (exit code: 9)",
    ),
    "global",
  );
  assert.equal(
    getErrorMessage(
      {
        code: "install_failed",
        message:
          "instance pre-launch: pre-launch command failed (exit code: 9); see private/path",
      },
      false,
    ),
    "此实例的启动前命令未成功（退出码 9），本次未启动游戏。",
  );
});

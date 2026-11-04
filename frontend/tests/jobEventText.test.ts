import test from "node:test";
import assert from "node:assert/strict";
import { describeJobEvent } from "../src/lib/jobEventText";

// Shapes mirror contract JobEventDto and the installer_step JSON emitted by
// ylmcl-contract; values are payloads, not support claims.

test("installer steps name position, tool, run state and outputs", () => {
  assert.equal(
    describeJobEvent({
      kind: "progress",
      job_id: "job-1",
      event: {
        event: "installer_step",
        index: 3,
        total: 6,
        tool: "forge-1.20.1-47.2.0-installer.jar",
        ran: true,
        outputs: 2,
        output_truncated: false,
      },
    }),
    "步骤 3/6 · forge-1.20.1-47.2.0-installer.jar · 已运行 · 产物 2",
  );
  assert.equal(
    describeJobEvent({
      kind: "progress",
      job_id: "job-1",
      event: {
        event: "installer_step",
        index: 4,
        total: 6,
        tool: "tools/installer.jar",
        ran: false,
        outputs: 0,
        output_truncated: true,
      },
    }),
    "步骤 4/6 · tools/installer.jar · 已跳过（产物已有效） · 输出已截断",
  );
});

test("non-step events keep their existing text", () => {
  assert.equal(
    describeJobEvent({
      kind: "progress",
      job_id: "job-1",
      event: { event: "committed", transaction_id: "t-1" },
    }),
    "committed",
  );
  assert.equal(
    describeJobEvent({
      kind: "progress_dropped",
      job_id: "job-1",
      dropped: 2,
    }),
    "丢弃了 2 条中间进度（有界采样）",
  );
  assert.equal(
    describeJobEvent({
      kind: "finished",
      job_id: "job-1",
      outcome: {
        state: "failed",
        error: { code: "install_failed", message: "installer exited 1" },
      },
    }),
    "失败：installer exited 1",
  );
});

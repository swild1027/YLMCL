import test from "node:test";
import assert from "node:assert/strict";
import {
  TauriGateway,
  createNativeLauncherGateway,
  type DesktopTransport,
} from "../src/lib/tauriGateway";

test("desktop transport preserves backend failures without returning preview success", async () => {
  const failure = { code: "network_failed", message: "service offline" };
  const reject = async (): Promise<never> => {
    throw failure;
  };
  const gateway = new TauriGateway({
    listVersions: reject,
    cancel: reject,
    status: reject,
  });
  await assert.rejects(gateway.status("real-job"), (e) => e === failure);
  await assert.rejects(gateway.listVersions(), (e) => e === failure);
});
test("job gateway forwards controls and returns the actual status", async () => {
  const calls: unknown[] = [];
  const transport: DesktopTransport = {
    async listVersions() {
      return { versions: [] };
    },
    async cancel(id) {
      calls.push(id);
      return { job_id: id, cancelled: false };
    },
    async status(id) {
      return { job_id: id, state: "running", progress: { completed: 3 } };
    },
  };
  const gateway = new TauriGateway(transport);
  assert.deepEqual(await gateway.status("job-1"), {
    job_id: "job-1",
    state: "running",
    progress: { completed: 3 },
  });
  assert.equal((await gateway.cancel("job-1")).cancelled, false);
  assert.deepEqual(calls, ["job-1"]);
});
test("native page adapter exposes unavailable capabilities instead of demo truth", async () => {
  const gateway = createNativeLauncherGateway();
  assert.equal(gateway.mode, "native");
  for (const action of [
    () => gateway.listInstances(),
    () => gateway.pauseTask("id"),
    () => gateway.resumeTask("id"),
    () => gateway.installResource("id"),
    () => gateway.launchInstance("id"),
  ]) {
    await assert.rejects(action(), /不可用/);
  }
});

import test from "node:test";
import assert from "node:assert/strict";
import { appendEventTail, EVENT_LIMIT } from "../src/lib/eventTail";
import { TauriGateway } from "../src/lib/tauriGateway";
test("long event histories retain a bounded tail including the terminal description", () => {
  let events: string[] = [];
  for (let i = 0; i < 10000; i++) events = appendEventTail(events, String(i));
  events = appendEventTail(events, "finished");
  assert.equal(events.length, EVENT_LIMIT);
  assert.equal(events[0], "9801");
  assert.equal(events.at(-1), "finished");
});
test("pending subscription does not prevent a cancel command and receives disposal signal", async () => {
  const controller = new AbortController();
  let stopped = false;
  const unsupported = async (): Promise<never> => {
    throw Error("unused");
  };
  const gateway = new TauriGateway({
    listVersions: unsupported,
    startInstall: unsupported,
    status: unsupported,
    async cancel(id) {
      return { job_id: id, cancelled: true };
    },
    async subscribeJob(_id, _event, signal) {
      await new Promise<void>((resolve) =>
        signal?.addEventListener(
          "abort",
          () => {
            stopped = true;
            resolve();
          },
          { once: true },
        ),
      );
    },
  });
  const subscription = gateway.subscribeJob(
    "running",
    () => {},
    controller.signal,
  );
  assert.equal((await gateway.cancel("running")).cancelled, true);
  assert.equal(stopped, false);
  controller.abort();
  await subscription;
  assert.equal(stopped, true);
});

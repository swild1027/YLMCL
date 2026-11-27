import test from "node:test";
import assert from "node:assert/strict";
import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { nativeTransport, type JobEventDto } from "../src/lib/tauriGateway";

async function withIPC(
  handler: Parameters<typeof mockIPC>[0],
  run: (internals: {
    callbacks: Map<number, unknown>;
    runCallback: (id: number, message: unknown) => void;
  }) => Promise<void>,
) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  const host = { crypto: globalThis.crypto };
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: host,
  });
  try {
    mockIPC(handler);
    await run((host as any).__TAURI_INTERNALS__);
  } finally {
    clearMocks();
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

test("pre-aborted and import-racing subscriptions allocate no Channel callbacks or IPC", async () => {
  const calls: string[] = [];
  await withIPC(
    (command) => {
      calls.push(command);
    },
    async (internals) => {
      const before = new AbortController();
      before.abort();
      await nativeTransport.subscribeJob!(
        "pre-aborted",
        assert.fail,
        before.signal,
      );
      const racing = new AbortController();
      const subscription = nativeTransport.subscribeJob!(
        "import-race",
        assert.fail,
        racing.signal,
      );
      racing.abort();
      await subscription;
      assert.equal(internals.callbacks.size, 0);
      assert.deepEqual(calls, []);
    },
  );
});

test("actual native adapter allows cancel during a pending Channel and suppresses aborted messages", async () => {
  const commands: string[] = [];
  let resolveSubscribed!: (channel: Channel<JobEventDto[]>) => void;
  const subscribed = new Promise<Channel<JobEventDto[]>>((done) => {
    resolveSubscribed = done;
  });
  let finish!: () => void;
  const pending = new Promise<void>((done) => {
    finish = done;
  });
  let activeId: unknown;
  await withIPC(
    (command, args) => {
      commands.push(command);
      if (command === "subscribe_job") {
        activeId = args?.subscriptionId;
        resolveSubscribed(args?.onEvent as Channel<JobEventDto[]>);
        return pending;
      }
      if (command === "cancel") return { job_id: args?.jobId, cancelled: true };
      if (command === "unsubscribe_job") {
        assert.equal(args?.subscriptionId, activeId);
        finish();
        return;
      }
      throw Error(`unexpected command ${command}`);
    },
    async (internals) => {
      const abort = new AbortController();
      const seen: JobEventDto[] = [];
      const stream = nativeTransport.subscribeJob!(
        "job",
        (event) => seen.push(event),
        abort.signal,
      );
      const channel = await subscribed;
      const event: JobEventDto = {
        kind: "progress_dropped",
        job_id: "job",
        dropped: 5,
      };
      const next = { ...event, dropped: 7 };
      internals.runCallback(channel.id, { index: 0, message: [event, next] });
      assert.equal((await nativeTransport.cancel("job")).cancelled, true);
      abort.abort();
      internals.runCallback(channel.id, { index: 1, message: [event] });
      await stream;
      internals.runCallback(channel.id, { index: 2, end: true });
      assert.deepEqual(seen, [event, next]);
      assert.deepEqual(commands, [
        "subscribe_job",
        "cancel",
        "unsubscribe_job",
      ]);
      assert.equal(internals.callbacks.size, 0);
    },
  );
});

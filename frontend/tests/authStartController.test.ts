import test from "node:test";
import assert from "node:assert/strict";
import { createAuthStartController } from "../src/lib/authStartController";
import type {
  AuthAttemptSnapshot,
  NativeAccountsGateway,
} from "../src/lib/nativeAccountsGateway";

const waiting: AuthAttemptSnapshot = {
  attempt_id: "auth-deferred-1",
  state: "waiting_for_user",
  user_code: "SAFE-CODE",
  verification_uri: "https://www.microsoft.com/link",
  expires_in_seconds: 900,
  interval_seconds: 5,
};
function deferred<T = AuthAttemptSnapshot>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type Adapter = Parameters<typeof createAuthStartController>[0];

function gateway(
  start: NativeAccountsGateway["start"],
  cancelled: string[],
  handoff: Partial<Adapter> = {},
): Adapter {
  return {
    start,
    async cancel(id: string) {
      cancelled.push(id);
      return { ...waiting, state: "cancelled" };
    },
    async copyVerificationCode() {},
    async openVerification() {},
    ...handoff,
  };
}

test("closing before start resolves cancels the late active attempt", async () => {
  const pending = deferred();
  const cancelled: string[] = [];
  const controller = createAuthStartController(
    gateway(() => pending.promise, cancelled),
  );
  const starting = controller.start();
  controller.invalidate();
  pending.resolve(waiting);
  assert.equal(await starting, null);
  assert.deepEqual(cancelled, ["auth-deferred-1"]);
});

test("a newer authorization supersedes and cancels the older late result", async () => {
  const first = deferred();
  const second = deferred();
  const cancelled: string[] = [];
  let starts = 0;
  const controller = createAuthStartController(
    gateway(() => (starts++ === 0 ? first.promise : second.promise), cancelled),
  );
  const older = controller.start();
  const newer = controller.start();
  second.resolve({ ...waiting, attempt_id: "auth-newer" });
  assert.equal((await newer)?.snapshot.attempt_id, "auth-newer");
  first.resolve(waiting);
  assert.equal(await older, null);
  assert.deepEqual(cancelled, ["auth-deferred-1"]);
});

test("a stale start failure is ignored after close", async () => {
  const pending = deferred();
  const controller = createAuthStartController(
    gateway(() => pending.promise, []),
  );
  const starting = controller.start();
  controller.invalidate();
  pending.reject(new Error("late failure"));
  assert.equal(await starting, null);
});

test("the current attempt can open the browser even if copying fails", async () => {
  const calls: unknown[] = [];
  const controller = createAuthStartController(
    gateway(async () => waiting, [], {
      async copyVerificationCode(id) {
        calls.push(["copy", id]);
        throw Error("clipboard temporarily busy");
      },
      async openVerification(id) {
        calls.push(["open", id]);
      },
    }),
  );
  const started = await controller.start();
  assert.deepEqual(await started?.prepareVerification(), {
    copied: false,
    opened: true,
  });
  assert.deepEqual(calls, [
    ["copy", waiting.attempt_id],
    ["open", waiting.attempt_id],
  ]);
});

test("closing while a clipboard request is pending prevents a late browser open", async () => {
  const pending = deferred<void>();
  let opened = false;
  const controller = createAuthStartController(
    gateway(async () => waiting, [], {
      copyVerificationCode: () => pending.promise,
      async openVerification() {
        opened = true;
      },
    }),
  );
  const started = await controller.start();
  const handoff = started?.prepareVerification();
  controller.invalidate();
  pending.resolve();
  assert.equal(await handoff, null);
  assert.equal(opened, false);
});

test("an attempt already verifying or finished does not write the clipboard or open a browser", async () => {
  for (const state of [
    "verifying",
    "succeeded",
    "expired",
    "cancelled",
  ] as const) {
    const calls: string[] = [];
    const controller = createAuthStartController(
      gateway(async () => ({ ...waiting, state }), [], {
        async copyVerificationCode() {
          calls.push("copy");
        },
        async openVerification() {
          calls.push("open");
        },
      }),
    );
    const started = await controller.start();
    assert.equal(await started?.prepareVerification(), null);
    assert.deepEqual(calls, []);
  }
});

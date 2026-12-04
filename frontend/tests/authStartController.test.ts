import test from "node:test";
import assert from "node:assert/strict";
import { createAuthStartController } from "../src/lib/authStartController";
import type { AccountsResponse, AuthAttemptSnapshot, NativeAccountsGateway } from "../src/lib/nativeAccountsGateway";

const waiting: AuthAttemptSnapshot = {
  attempt_id: "auth-deferred-1",
  state: "waiting_for_user",
  user_code: "SAFE-CODE",
  verification_uri: "https://www.microsoft.com/link",
  expires_in_seconds: 900,
  interval_seconds: 5,
};
const emptyAccounts: AccountsResponse = { accounts: [] };

function deferred() {
  let resolve!: (snapshot: AuthAttemptSnapshot) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<AuthAttemptSnapshot>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

function gateway(start: () => Promise<AuthAttemptSnapshot>, cancelled: string[]) {
  return {
    async list() { return emptyAccounts; },
    start,
    async status() { return waiting; },
    async cancel(id: string) {
      cancelled.push(id);
      return { ...waiting, state: "cancelled" };
    },
    async createOffline() { return emptyAccounts; },
    async select() { return emptyAccounts; },
    async clearSelection() { return emptyAccounts; },
    async remove() { return emptyAccounts; },
    async openVerification() {},
  } satisfies NativeAccountsGateway;
}

test("closing before start resolves cancels the late active attempt", async () => {
  const pending = deferred();
  const cancelled: string[] = [];
  const controller = createAuthStartController(gateway(() => pending.promise, cancelled));
  const starting = controller.start();
  controller.invalidate();
  pending.resolve(waiting);
  assert.equal(await starting, null);
  assert.deepEqual(cancelled, ["auth-deferred-1"]);
});

test("returning to the account list invalidates a pending start", async () => {
  const pending = deferred();
  const cancelled: string[] = [];
  const controller = createAuthStartController(gateway(() => pending.promise, cancelled));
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
  const controller = createAuthStartController(gateway(() => starts++ === 0 ? first.promise : second.promise, cancelled));
  const older = controller.start();
  const newer = controller.start();
  second.resolve({ ...waiting, attempt_id: "auth-newer" });
  assert.equal((await newer)?.attempt_id, "auth-newer");
  first.resolve(waiting);
  assert.equal(await older, null);
  assert.deepEqual(cancelled, ["auth-deferred-1"]);
});

test("a stale start failure is ignored after close", async () => {
  const pending = deferred();
  const controller = createAuthStartController(gateway(() => pending.promise, []));
  const starting = controller.start();
  controller.invalidate();
  pending.reject(new Error("late failure"));
  assert.equal(await starting, null);
});

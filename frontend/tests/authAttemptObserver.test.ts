import test from "node:test";
import assert from "node:assert/strict";
import {
  cancelActiveAuthAttempt,
  observeAuthAttempt,
} from "../src/lib/authAttemptObserver";
import type {
  AccountsResponse,
  AuthAttemptSnapshot,
  AuthState,
  NativeAccountsGateway,
} from "../src/lib/nativeAccountsGateway";

const waiting: AuthAttemptSnapshot = {
  attempt_id: "auth-observe-1",
  state: "waiting_for_user",
  user_code: "SAFE-CODE",
  verification_uri: "https://www.microsoft.com/link",
  expires_in_seconds: 900,
  interval_seconds: 5,
};
const emptyAccounts: AccountsResponse = { accounts: [] };

function gateway(
  status: (id: string) => Promise<AuthAttemptSnapshot>,
  cancel?: (id: string) => Promise<AuthAttemptSnapshot>,
): NativeAccountsGateway {
  return {
    async list() {
      return emptyAccounts;
    },
    async start() {
      return waiting;
    },
    status,
    async cancel(id) {
      if (cancel) return cancel(id);
      return { ...waiting, state: "cancelled" };
    },
    async createOffline() { return emptyAccounts; },
    async select() {
      return emptyAccounts;
    },
    async clearSelection() {
      return emptyAccounts;
    },
    async remove() {
      return emptyAccounts;
    },
    async copyVerificationCode() {},
    async openVerification() {},
  };
}

test("terminal attempts do not start another status poll", async () => {
  for (const state of [
    "succeeded",
    "rejected",
    "failed",
    "expired",
    "cancelled",
  ] as AuthState[]) {
    let reads = 0;
    const published: AuthState[] = [];
    const result = await observeAuthAttempt(
      gateway(async () => {
        reads += 1;
        return waiting;
      }),
      { ...waiting, state },
      new AbortController().signal,
      (snapshot) => published.push(snapshot.state),
      async () => {},
    );
    assert.equal(result.state, state);
    assert.equal(reads, 0);
    assert.deepEqual(published, [state]);
  }
});

test("observer follows waiting and verifying snapshots to one terminal result", async () => {
  const responses = [
    { ...waiting, state: "verifying", interval_seconds: 2 },
    { ...waiting, state: "succeeded" },
  ] as AuthAttemptSnapshot[];
  const waits: number[] = [];
  const published: AuthState[] = [];
  const result = await observeAuthAttempt(
    gateway(async () => responses.shift()!),
    waiting,
    new AbortController().signal,
    (snapshot) => published.push(snapshot.state),
    async (ms) => {
      waits.push(ms);
    },
  );
  assert.equal(result.state, "succeeded");
  assert.deepEqual(waits, [5000, 2000]);
  assert.deepEqual(published, ["waiting_for_user", "verifying", "succeeded"]);
});

test("abort prevents a queued status read", async () => {
  const controller = new AbortController();
  const published: AuthState[] = [];
  let reads = 0;
  await observeAuthAttempt(
    gateway(async () => {
      reads += 1;
      return { ...waiting, state: "succeeded" };
    }),
    waiting,
    controller.signal,
    (snapshot) => published.push(snapshot.state),
    async () => controller.abort(),
  );
  assert.equal(reads, 0);
  assert.deepEqual(published, ["waiting_for_user"]);
});

test("an in-flight status response is not published after abort", async () => {
  const controller = new AbortController();
  const published: AuthState[] = [];
  let resolveStatus!: (snapshot: AuthAttemptSnapshot) => void;
  const late = observeAuthAttempt(
    gateway(
      () =>
        new Promise<AuthAttemptSnapshot>((resolve) => {
          resolveStatus = resolve;
        }),
    ),
    waiting,
    controller.signal,
    (snapshot) => published.push(snapshot.state),
    async () => {},
  );
  await new Promise<void>((resolve) => setImmediate(resolve));
  controller.abort();
  resolveStatus({ ...waiting, state: "succeeded" });
  await late;
  assert.deepEqual(published, ["waiting_for_user"]);
});

test("closing cancels only an active attempt", async () => {
  const cancelled: string[] = [];
  const adapter = gateway(
    async () => waiting,
    async (id) => {
      cancelled.push(id);
      return { ...waiting, state: "cancelled" };
    },
  );
  await cancelActiveAuthAttempt(adapter, waiting);
  await cancelActiveAuthAttempt(adapter, { ...waiting, state: "succeeded" });
  assert.deepEqual(cancelled, ["auth-observe-1"]);
});

test("manual cancellation aborts the current observation before a late status response", async () => {
  const controller = new AbortController();
  let visible = waiting;
  let resolveStatus!: (snapshot: AuthAttemptSnapshot) => void;
  const adapter = gateway(
    () => new Promise<AuthAttemptSnapshot>((resolve) => { resolveStatus = resolve; }),
    async () => ({ ...waiting, state: "cancelled" }),
  );
  const observation = observeAuthAttempt(adapter, waiting, controller.signal, (snapshot) => { visible = snapshot; }, async () => {});
  await new Promise<void>((resolve) => setImmediate(resolve));
  visible = await cancelActiveAuthAttempt(adapter, waiting, controller);
  resolveStatus({ ...waiting, state: "waiting_for_user" });
  await observation;
  assert.equal(controller.signal.aborted, true);
  assert.equal(visible.state, "cancelled");
});

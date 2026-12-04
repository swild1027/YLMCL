import test, { afterEach, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  nativeAccounts,
  type AccountsResponse,
  type AuthAttemptSnapshot,
} from "../src/lib/nativeAccountsGateway";

let previous: PropertyDescriptor | undefined;
beforeEach(() => {
  previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { crypto: globalThis.crypto },
  });
});
afterEach(() => {
  clearMocks();
  if (previous) Object.defineProperty(globalThis, "window", previous);
  else Reflect.deleteProperty(globalThis, "window");
});

const selected: AccountsResponse = {
  accounts: [
    {
      account_id: "msa-069a79f444e94726a5befca90e38aaf5",
      player_name: "JavaPlayer",
      player_uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5",
      needs_reauth: false,
    },
  ],
  selected_account_id: "msa-069a79f444e94726a5befca90e38aaf5",
};
const waiting: AuthAttemptSnapshot = {
  attempt_id: "auth-real-1",
  state: "waiting_for_user",
  user_code: "ABCD-EFGH",
  verification_uri: "https://www.microsoft.com/link",
  expires_in_seconds: 900,
  interval_seconds: 5,
};

test("account commands preserve safe DTOs and use the closed invoke surface", async () => {
  const calls: unknown[] = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "start_auth" || command === "auth_status") return waiting;
    if (command === "cancel_auth") return { ...waiting, state: "cancelled" };
    if (command === "list_accounts" || command === "select_account")
      return selected;
    if (command === "remove_account") return { accounts: [] as never[] };
    return undefined;
  });

  assert.strictEqual(await nativeAccounts.list(), selected);
  assert.strictEqual(await nativeAccounts.start(), waiting);
  assert.strictEqual(await nativeAccounts.status("auth-real-1"), waiting);
  assert.equal((await nativeAccounts.cancel("auth-real-1")).state, "cancelled");
  assert.strictEqual(
    await nativeAccounts.select(selected.accounts[0].account_id),
    selected,
  );
  assert.deepEqual(await nativeAccounts.remove("msa-1"), { accounts: [] });
  await nativeAccounts.clearSelection();
  await nativeAccounts.copyVerificationCode("auth-real-1");
  await nativeAccounts.openVerification("auth-real-1");
  const ready = { state: "ready", accounts: selected } as const;
  const choices = {
    state: "choose_profile",
    attempt_id: "ls-1",
    profiles: [{ id: "profile-1", name: "Builder" }],
  } as const;
  let littleskinCalls = 0;
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "start_littleskin") {
      littleskinCalls += 1;
      return choices;
    }
    if (command === "select_littleskin_profile") return ready;
    return undefined;
  });
  assert.deepEqual(
    await nativeAccounts.startLittleSkin({
      username: "player@example.test",
      password: "secret",
    }),
    choices,
  );
  assert.deepEqual(
    await nativeAccounts.selectLittleSkinProfile({
      attempt_id: "ls-1",
      profile_id: "profile-1",
    }),
    ready,
  );

  assert.deepEqual(calls, [
    ["list_accounts", {}],
    ["start_auth", { request: {} }],
    ["auth_status", { request: { attempt_id: "auth-real-1" } }],
    ["cancel_auth", { request: { attempt_id: "auth-real-1" } }],
    [
      "select_account",
      {
        request: {
          account_id: "msa-069a79f444e94726a5befca90e38aaf5",
        },
      },
    ],
    ["remove_account", { request: { account_id: "msa-1" } }],
    ["clear_account_selection", {}],
    ["copy_auth_code", { attemptId: "auth-real-1" }],
    ["open_auth_verification", { attemptId: "auth-real-1" }],
    [
      "start_littleskin",
      { request: { username: "player@example.test", password: "secret" } },
    ],
    [
      "select_littleskin_profile",
      { request: { attempt_id: "ls-1", profile_id: "profile-1" } },
    ],
  ]);
  assert.deepEqual(Object.keys(waiting).sort(), [
    "attempt_id",
    "expires_in_seconds",
    "interval_seconds",
    "state",
    "user_code",
    "verification_uri",
  ]);
});

test("account transport never converts backend failures into preview success", async () => {
  const failure = { code: "needs_reauth", message: "authorize again" };
  mockIPC(() => {
    throw failure;
  });
  for (const operation of [
    () => nativeAccounts.list(),
    () => nativeAccounts.start(),
    () => nativeAccounts.status("missing"),
    () => nativeAccounts.cancel("missing"),
    () => nativeAccounts.select("missing"),
    () => nativeAccounts.remove("missing"),
    () => nativeAccounts.copyVerificationCode("missing"),
    () => nativeAccounts.openVerification("missing"),
    () => nativeAccounts.startLittleSkin({ username: "x", password: "y" }),
    () =>
      nativeAccounts.selectLittleSkinProfile({
        attempt_id: "missing",
        profile_id: "missing",
      }),
  ]) {
    await assert.rejects(operation(), (cause) => cause === failure);
  }
});

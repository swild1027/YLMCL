import test from "node:test";
import assert from "node:assert/strict";
import { createNativeAccountStore } from "../src/lib/nativeAccountStore";
import type {
  AccountsResponse,
  NativeAccountsGateway,
  AuthAttemptSnapshot,
} from "../src/lib/nativeAccountsGateway";

const empty: AccountsResponse = { accounts: [] };
const selected: AccountsResponse = {
  accounts: [
    {
      account_id: "msa-real-1",
      player_name: "JavaPlayer",
      player_uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5",
      needs_reauth: false,
    },
  ],
  selected_account_id: "msa-real-1",
};
const attempt: AuthAttemptSnapshot = {
  attempt_id: "auth-unused",
  state: "waiting_for_user",
  user_code: "SAFE-CODE",
  verification_uri: "https://www.microsoft.com/link",
  expires_in_seconds: 900,
  interval_seconds: 5,
};

function gateway(
  overrides: Partial<NativeAccountsGateway> = {},
): NativeAccountsGateway {
  return {
    async list() {
      return empty;
    },
    async start() {
      return attempt;
    },
    async status() {
      return attempt;
    },
    async cancel() {
      return { ...attempt, state: "cancelled" };
    },
    async createOffline() {return selected;},
    async select() {
      return selected;
    },
    async clearSelection() {
      return empty;
    },
    async remove() {
      return empty;
    },
    async copyVerificationCode() {},
    async openVerification() {},
    ...overrides,
  };
}

test("account store coalesces initial loading and exposes the authoritative selection", async () => {
  let reads = 0;
  const store = createNativeAccountStore(
    gateway({
      async list() {
        reads += 1;
        await Promise.resolve();
        return selected;
      },
    }),
  );
  let notifications = 0;
  const unsubscribe = store.subscribe(() => {
    notifications += 1;
  });
  await Promise.all([store.ensureLoaded(), store.ensureLoaded()]);
  assert.equal(reads, 1);
  assert.equal(store.getSnapshot().loading, false);
  assert.deepEqual(store.getSnapshot().accounts, selected.accounts);
  assert.equal(store.getSnapshot().selectedAccountId, "msa-real-1");
  assert.ok(notifications > 0);
  unsubscribe();
});

test("select and remove publish service responses without a preview fallback", async () => {
  const store = createNativeAccountStore(
    gateway({
      async list() {
        return selected;
      },
      async remove() {
        return empty;
      },
    }),
  );
  await store.ensureLoaded();
  await store.selectAccount("msa-real-1");
  assert.equal(store.getSnapshot().selectedAccountId, "msa-real-1");
  await store.clearSelection();
  assert.equal(store.getSnapshot().selectedAccountId, "");
  await store.selectAccount("msa-real-1");
  await store.removeAccount("msa-real-1");
  assert.deepEqual(store.getSnapshot().accounts, []);
  assert.equal(store.getSnapshot().selectedAccountId, "");
});

test("failed mutations preserve the last account facts and expose the error", async () => {
  const failure = { code: "credential_storage_failed", message: "disk full" };
  const store = createNativeAccountStore(
    gateway({
      async list() {
        return selected;
      },
      async select() {
        throw failure;
      },
      async remove() {
        throw failure;
      },
    }),
  );
  await store.ensureLoaded();
  await assert.rejects(store.selectAccount("msa-real-1"), (cause) => cause === failure);
  assert.equal(store.getSnapshot().selectedAccountId, "msa-real-1");
  assert.equal(store.getSnapshot().error, "磁盘空间不足。请释放一些空间后重试。");
  await assert.rejects(store.removeAccount("msa-real-1"), (cause) => cause === failure);
  assert.deepEqual(store.getSnapshot().accounts, selected.accounts);
});

test("a partial remove failure refreshes authoritative accounts and preserves the error", async () => {
  const failure = { code: "credential_storage_failed", message: "delete failed; retry" };
  const store = createNativeAccountStore(
    gateway({
      async list() {
        return empty;
      },
      async remove() {
        throw failure;
      },
    }),
  );
  await store.ensureLoaded();
  await assert.rejects(store.removeAccount("msa-real-1"), (cause) => cause === failure);
  assert.deepEqual(store.getSnapshot().accounts, []);
  assert.equal(store.getSnapshot().selectedAccountId, "");
  assert.equal(store.getSnapshot().error, "无法访问本机保存的账号凭据。请重试，若问题持续，请重新登录。");
});

test("an initial account-list failure stays unknown instead of becoming offline", async () => {
  const failure = { code: "credential_storage_failed", message: "account index unavailable" };
  const store = createNativeAccountStore(gateway({
    async list() { throw failure; },
  }));
  await assert.rejects(store.ensureLoaded(), (cause) => cause === failure);
  assert.equal(store.getSnapshot().loading, false);
  assert.equal(store.getSnapshot().error, "无法访问本机保存的账号凭据。请重试，若问题持续，请重新登录。");
  assert.deepEqual(store.getSnapshot().accounts, []);
  assert.equal(store.getSnapshot().selectedAccountId, "");
});

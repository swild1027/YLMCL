import test, { afterEach, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import NativeRuntime from "../src/components/NativeRuntime";
import NativeAccountControls from "../src/components/NativeAccountControls";
import { registerHooks } from "node:module";
import { nativeAccountStore } from "../src/lib/nativeAccountStore";

registerHooks({
  load(url, context, nextLoad) {
    if (url.endsWith(".css"))
      return { format: "module", shortCircuit: true, source: "" };
    return nextLoad(url, context);
  },
});
import type { AccountsResponse } from "../src/lib/nativeAccountsGateway";
import type { InstanceSummary } from "../src/lib/nativeInstancesGateway";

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

const instance: InstanceSummary = {
  schema_version: 1,
  id: "instance-1",
  name: "实例",
  game_dir: "C:/isolated/instance-1/game",
  source: { kind: "official", id: "mojang" },
  components: [{ id: "game", version: "26.2" }],
  identity: { name: "OfflinePlayer", uuid: "offline-uuid" },
  install_revision: 1,
  installed: true,
  selected: true,
  created_unix_ms: 1,
  updated_unix_ms: 2,
};
const selected: AccountsResponse = {
  accounts: [
    {
      account_id: "msa-1",
      player_name: "JavaPlayer",
      player_uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5",
      needs_reauth: false,
    },
  ],
  selected_account_id: "msa-1",
};
const render = () =>
  renderToStaticMarkup(createElement(NativeRuntime, { instance }));

test("the launch identity names the selected Microsoft account instead of claiming offline", async () => {
  mockIPC((command) => {
    assert.equal(command, "list_accounts");
    return selected;
  });
  await nativeAccountStore.refresh();
  const html = render();
  assert.match(html, /JavaPlayer · 微软正版/);
  assert.doesNotMatch(html, /离线内部验证/);
});

test("an account-list failure keeps Microsoft launch disabled and offers explicit offline launch", async () => {
  mockIPC(() => {
    throw { code: "credential_storage_failed", message: "backend unavailable" };
  });
  await assert.rejects(nativeAccountStore.refresh());
  const html = render();
  assert.match(html, /账号状态不可用/);
  assert.match(html, /可明确使用实例离线身份/);
  assert.doesNotMatch(html, /离线内部验证/);
  const attributes =
    html.match(/<button[^>]*data-action="launch"([^>]*)>/)?.[1] ?? "";
  assert.match(attributes, /disabled/);
  const offline =
    html.match(
      /<button class="button"([^>]*)>使用实例离线身份启动<\/button>/,
    )?.[1] ?? "";
  assert.doesNotMatch(offline, /disabled/);
});

test("an explicitly empty account selection preserves the instance offline identity", async () => {
  mockIPC((command) => {
    assert.equal(command, "list_accounts");
    return { accounts: [] };
  });
  await nativeAccountStore.refresh();
  const html = render();
  assert.match(html, /OfflinePlayer · 实例离线身份/);
  const attributes =
    html.match(/<button[^>]*data-action="launch"([^>]*)>/)?.[1] ?? "";
  assert.doesNotMatch(attributes, /disabled/);
});

test("a failed account read remains unconfirmed while its retry is pending", async () => {
  let reads = 0;
  let resolveList!: (response: AccountsResponse) => void;
  mockIPC((command) => {
    assert.equal(command, "list_accounts");
    reads += 1;
    if (reads === 1)
      throw {
        code: "credential_storage_failed",
        message: "backend unavailable",
      };
    return new Promise<AccountsResponse>((resolve) => {
      resolveList = resolve;
    });
  });
  await assert.rejects(nativeAccountStore.refresh());
  const retry = nativeAccountStore.refresh();
  try {
    const html = render();
    assert.match(html, /正在确认启动身份/);
    assert.doesNotMatch(html, /离线内部验证/);
    const attributes =
      html.match(/<button[^>]*data-action="launch"([^>]*)>/)?.[1] ?? "";
    assert.match(attributes, /disabled/);
    const controls = renderToStaticMarkup(
      createElement(NativeAccountControls, { onAccounts: () => {} }),
    );
    assert.match(controls, /正在确认账号/);
    assert.doesNotMatch(controls, /实例离线身份/);
    const { default: NativeAccountDialog } =
      await import("../src/components/NativeAccountDialog");
    const dialog = renderToStaticMarkup(
      createElement(NativeAccountDialog, {
        onClose: () => {},
        notify: () => {},
      }),
    );
    assert.match(dialog, /正在读取本机账号/);
    assert.doesNotMatch(dialog, /当前使用实例离线身份/);
  } finally {
    resolveList(selected);
    await retry;
  }
});

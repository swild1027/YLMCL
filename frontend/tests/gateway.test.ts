import assert from "node:assert/strict";
import test from "node:test";
import {
  createPreviewGateway,
  DEFAULT_SETTINGS,
  GatewayError,
  getErrorMessage,
  PREVIEW_STORAGE_KEY,
} from "../src/lib/gateway";
import { createLauncherStore } from "../src/lib/store";
import type { PreviewStorage } from "../src/lib/gateway";
import type { Account, Instance, NewInstance } from "../src/lib/types";

class MemoryStorage implements PreviewStorage {
  values = new Map<string, string>();
  getItem(key: string) {
    return this.values.get(key) ?? null;
  }
  setItem(key: string, value: string) {
    this.values.set(key, value);
  }
}

const input: NewInstance = {
  name: "  我的世界  ",
  version: "1.21.4",
  loader: "Fabric",
  cover: "forest",
};

test("preview configuration persists across gateways without installing or launching", async () => {
  const storage = new MemoryStorage();
  const first = createPreviewGateway(storage);
  const created = await first.createInstance(input);
  assert.equal(created.name, "我的世界");
  assert.equal(created.playTimeMinutes, 0);
  assert.equal(created.lastPlayed, undefined);
  await first.updateInstance(created.id, { name: "新名称", favorite: true });
  const restored = createPreviewGateway(storage);
  const saved = (await restored.listInstances()).find(
    (instance) => instance.id === created.id,
  );
  assert.equal(saved?.name, "新名称");
  assert.equal(saved?.favorite, true);
  await restored.launchInstance(created.id);
  assert.equal(
    (await restored.listInstances()).find(
      (instance) => instance.id === created.id,
    )?.lastPlayed,
    undefined,
  );
});

test("empty lists persist and do not repopulate demo instances after reload", async () => {
  const storage = new MemoryStorage();
  const first = createPreviewGateway(storage);
  for (const instance of await first.listInstances())
    await first.deleteInstance(instance.id);
  assert.deepEqual(await createPreviewGateway(storage).listInstances(), []);
});

test("malformed JSON, unsupported schema and invalid settings recover a usable preview", async () => {
  const storage = new MemoryStorage();
  for (const value of [
    "{",
    "null",
    '{"schema":999}',
    '{"schema":1,"instances":null}',
    "[]",
  ]) {
    storage.setItem(PREVIEW_STORAGE_KEY, value);
    const gateway = createPreviewGateway(storage);
    assert.ok((await gateway.listInstances()).length > 0);
    assert.deepEqual(await gateway.getSettings(), DEFAULT_SETTINGS);
  }
  const fresh = createPreviewGateway(new MemoryStorage());
  storage.setItem(
    PREVIEW_STORAGE_KEY,
    JSON.stringify({
      schema: 1,
      instances: await fresh.listInstances(),
      tasks: await fresh.listTasks(),
      account: await fresh.getAccount(),
      accounts: await fresh.listAccounts(),
      settings: { ...DEFAULT_SETTINGS, memoryMb: -1 },
    }),
  );
  assert.deepEqual(
    await createPreviewGateway(storage).getSettings(),
    DEFAULT_SETTINGS,
  );
});

test("duplicate persisted IDs and impossible task progress cannot enter the state", async () => {
  const fresh = createPreviewGateway(new MemoryStorage());
  const instances = await fresh.listInstances();
  const payload = {
    schema: 1,
    instances: [instances[0], instances[0]],
    tasks: await fresh.listTasks(),
    account: await fresh.getAccount(),
    accounts: await fresh.listAccounts(),
    settings: await fresh.getSettings(),
  };
  const storage = new MemoryStorage();
  storage.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(payload));
  assert.equal(
    (await createPreviewGateway(storage).listInstances()).length,
    instances.length,
  );
  payload.instances = instances;
  payload.tasks[0].progress = 150;
  storage.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(payload));
  assert.ok(
    (await createPreviewGateway(storage).listTasks()).every(
      (task) => task.progress <= 100,
    ),
  );
});

test("read snapshots are isolated from consumers mutating returned objects", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const instances = await gateway.listInstances();
  const originalName = instances[0].name;
  instances[0].name = "mutated";
  instances.length = 0;
  assert.equal((await gateway.listInstances())[0].name, originalName);
  const settings = await gateway.getSettings();
  settings.memoryMb = 1024;
  assert.equal(
    (await gateway.getSettings()).memoryMb,
    DEFAULT_SETTINGS.memoryMb,
  );
});

test("a failed storage write rejects and preserves previous in-memory configuration", async () => {
  const storage: PreviewStorage = {
    getItem: () => null,
    setItem: () => {
      throw new Error("QuotaExceededError");
    },
  };
  const gateway = createPreviewGateway(storage);
  const previous = await gateway.getSettings();
  await assert.rejects(
    gateway.saveSettings({ ...previous, memoryMb: 8192 }),
    (error) => error instanceof GatewayError && error.code === "PERSISTENCE",
  );
  assert.deepEqual(await gateway.getSettings(), previous);
  const initialCount = (await gateway.listInstances()).length;
  await assert.rejects(gateway.createInstance(input), GatewayError);
  assert.equal((await gateway.listInstances()).length, initialCount);
});

test("settings and offline account save only after validation", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  await assert.rejects(
    gateway.saveSettings({ ...DEFAULT_SETTINGS, memoryMb: 1 }),
    GatewayError,
  );
  await assert.rejects(
    gateway.saveSettings({ ...DEFAULT_SETTINGS, gameDirectory: " " }),
    GatewayError,
  );
  await gateway.saveSettings({
    ...DEFAULT_SETTINGS,
    memoryMb: 8192,
    reduceMotion: true,
  });
  await gateway.saveAccount({ name: "  Miner  ", type: "offline" });
  const restored = createPreviewGateway(storage);
  assert.equal((await restored.getSettings()).memoryMb, 8192);
  assert.equal((await restored.getSettings()).reduceMotion, true);
  assert.deepEqual(await restored.getAccount(), {
    name: "Miner",
    type: "offline",
  });
  await gateway.saveAccount({ name: "MS Demo", type: "microsoft" });
  assert.deepEqual(await gateway.getAccount(), {
    name: "MS Demo",
    type: "microsoft",
  });
  await gateway.saveAccount({
    name: "Skin Demo",
    type: "littleskin",
    serverUrl: "https://littleskin.cn",
  });
  assert.deepEqual(await gateway.getAccount(), {
    name: "Skin Demo",
    type: "littleskin",
    serverUrl: "https://littleskin.cn",
  });
});

test("preview resume queues tasks and never invents file transfers; terminal tasks stay terminal", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const paused = (await gateway.listTasks()).find(
    (task) => task.status === "paused",
  )!;
  await gateway.resumeTask(paused.id);
  let task = (await gateway.listTasks()).find((item) => item.id === paused.id)!;
  assert.equal(task.status, "queued");
  assert.equal(task.progress, paused.progress);
  assert.equal(task.downloadedMb, paused.downloadedMb);
  assert.equal(task.speedMbps, 0);
  await gateway.pauseTask(task.id);
  await gateway.cancelTask(task.id);
  task = (await gateway.listTasks()).find((item) => item.id === paused.id)!;
  assert.equal(task.status, "cancelled");
  await assert.rejects(gateway.resumeTask(task.id), GatewayError);
  const completed = (await gateway.listTasks()).find(
    (item) => item.status === "completed",
  )!;
  await assert.rejects(gateway.pauseTask(completed.id), GatewayError);
  await assert.rejects(gateway.cancelTask(completed.id), GatewayError);
});

test("UI operations return explicit mock results and validate input without an IPC dependency", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const instance = (await gateway.listInstances())[0];
  const operations: [string, Record<string, unknown>][] = [
    ["import_instance", { path: "demo.zip" }],
    ["export_instance", { instanceId: instance.id }],
    ["open_folder", { kind: "data" }],
    ["repair_instance", { instanceId: instance.id }],
    ["manage_content", { instanceId: instance.id }],
    ["create_backup", { instanceId: instance.id }],
    ["restore_backup", { path: "demo.zip" }],
    ["list_backups", {}],
    ["list_java", {}],
    ["scan_java", {}],
    ["add_java", { path: "demo/java.exe" }],
    ["install_java", { major: 21 }],
    ["list_logs", {}],
    ["diagnose", { logText: "demo log" }],
    ["sign_in", { provider: "microsoft" }],
    ["check_updates", {}],
    ["list_trash", {}],
    ["restore_trash", { id: "demo" }],
  ];
  for (const [operation, input] of operations)
    assert.match(
      (await gateway.runOperation(operation, input)).message,
      /模拟/,
    );
  await assert.rejects(
    gateway.runOperation("install_java", { major: 99 }),
    GatewayError,
  );
  await assert.rejects(
    gateway.runOperation("add_java", { path: " " }),
    GatewayError,
  );
  await assert.rejects(gateway.runOperation("diagnose", {}), GatewayError);
  await assert.rejects(gateway.runOperation("unknown", {}), GatewayError);
  await assert.rejects(
    gateway.installResource("missing"),
    (error) => error instanceof GatewayError && error.code === "NOT_FOUND",
  );
});

test("nonexistent instance operations reject without changing the collection", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const before = await gateway.listInstances();
  await assert.rejects(
    gateway.updateInstance("missing", { name: "no" }),
    GatewayError,
  );
  await assert.rejects(gateway.deleteInstance("missing"), GatewayError);
  await assert.rejects(gateway.launchInstance("missing"), GatewayError);
  await assert.rejects(
    gateway.createInstance({ ...input, name: " " }),
    GatewayError,
  );
  assert.deepEqual(await gateway.listInstances(), before);
});

test("resource installation adds a persistent mock queue item without synthetic progress", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  await gateway.installResource("sodium");
  const task = (await gateway.listTasks()).find(
    (item) => item.id === "resource-sodium",
  );
  assert.equal(task?.status, "queued");
  assert.equal(task?.progress, 0);
  assert.equal(task?.totalMb, 0);
  await assert.rejects(
    gateway.installResource("sodium"),
    (error) => error instanceof GatewayError && error.code === "ALREADY_QUEUED",
  );
  await gateway.cancelTask(task!.id);
  await gateway.installResource("sodium");
  assert.equal(
    (await createPreviewGateway(storage).listTasks()).filter(
      (item) => item.id === task!.id,
    ).length,
    1,
  );
});

test("cloning creates an independent mock configuration without carrying play history", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const instances = await gateway.listInstances();
  const original = instances[0];
  assert.match(
    (await gateway.runOperation("clone_instance", { instanceId: original.id }))
      .message,
    /模拟/,
  );
  const updated = await gateway.listInstances();
  assert.equal(updated.length, instances.length + 1);
  const copy = updated[updated.length - 1];
  assert.notEqual(copy.id, original.id);
  assert.equal(copy.playTimeMinutes, 0);
  assert.equal(copy.lastPlayed, undefined);
  assert.equal(copy.favorite, false);
  assert.match(copy.name, /副本/);
});

test("advanced preferences are validated, persisted, and isolated from the defaults", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  const settings = await gateway.getSettings();
  settings.advanced!.jvmArguments = "-XX:+UseG1GC";
  settings.advanced!.downloadLimitMbps = 20;
  await gateway.saveSettings(settings);
  assert.equal(
    (await createPreviewGateway(storage).getSettings()).advanced?.jvmArguments,
    "-XX:+UseG1GC",
  );
  assert.equal(DEFAULT_SETTINGS.advanced?.jvmArguments, "");
  await assert.rejects(
    gateway.saveSettings({
      ...settings,
      advanced: { ...settings.advanced!, downloadLimitMbps: -1 },
    }),
    GatewayError,
  );
});

test("biome preferences persist, migrate missing values, and reject unknown biomes atomically", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  for (const biome of [
    "forest",
    "cherry",
    "desert",
    "snow",
    "nether",
    "end",
  ] as const) {
    await gateway.saveSettings({ ...DEFAULT_SETTINGS, biome });
    assert.equal(
      (await createPreviewGateway(storage).getSettings()).biome,
      biome,
    );
  }
  const previous = await gateway.getSettings();
  await assert.rejects(
    gateway.saveSettings({ ...previous, biome: "unknown" as never }),
    GatewayError,
  );
  assert.deepEqual(await gateway.getSettings(), previous);
  const saved = JSON.parse(storage.getItem(PREVIEW_STORAGE_KEY)!);
  delete saved.settings.biome;
  storage.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(saved));
  const migrated = createPreviewGateway(storage);
  assert.equal((await migrated.getSettings()).biome, "forest");
  const missing = await migrated.getSettings();
  delete missing.biome;
  await migrated.saveSettings(missing);
  assert.equal(
    (await createPreviewGateway(storage).getSettings()).biome,
    "forest",
  );
});

test("instance options save atomically and persist together with the selected theme", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  const instance = (await gateway.listInstances())[0];
  await gateway.updateInstance(instance.id, {
    name: "本地配置",
    memoryMb: 8192,
    javaPath: "D:/Java/bin/javaw.exe",
    jvmArgs: "-XX:+UseG1GC",
  });
  await gateway.saveSettings({ ...DEFAULT_SETTINGS, theme: "light" });
  const reloaded = createPreviewGateway(storage);
  const saved = (await reloaded.listInstances()).find(
    (row) => row.id === instance.id,
  )!;
  assert.equal(saved.name, "本地配置");
  assert.equal(saved.memoryMb, 8192);
  assert.equal(saved.javaPath, "D:/Java/bin/javaw.exe");
  assert.equal(saved.jvmArgs, "-XX:+UseG1GC");
  assert.equal((await reloaded.getSettings()).theme, "light");
  await assert.rejects(
    gateway.updateInstance(instance.id, {
      name: "不得部分保存",
      jvmArgs: "x".repeat(2049),
    }),
    GatewayError,
  );
  assert.deepEqual(
    (await gateway.listInstances()).find((row) => row.id === instance.id),
    saved,
  );
  await gateway.runOperation("clone_instance", { instanceId: instance.id });
  const copy = (await gateway.listInstances()).at(-1)!;
  assert.equal(copy.javaPath, saved.javaPath);
  assert.equal(copy.jvmArgs, saved.jvmArgs);
  assert.equal(copy.description, saved.description);
});

test("offline player names follow the visible 3–16 character rule before saving", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  const original = await gateway.getAccount();
  for (const name of ["a", "玩家名", "has space", "x".repeat(17), "a-b"]) {
    await assert.rejects(
      gateway.saveAccount({ name, type: "offline" }),
      GatewayError,
    );
    assert.deepEqual(await gateway.getAccount(), original);
  }
  await gateway.saveAccount({ name: "  Miner_123  ", type: "offline" });
  assert.deepEqual(await gateway.getAccount(), {
    name: "Miner_123",
    type: "offline",
  });
});

test("LittleSkin mock server URLs persist only after HTTPS and credential validation", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  await gateway.saveAccount({
    name: "SkinDemo",
    type: "littleskin",
    serverUrl: "  https://littleskin.cn  ",
  });
  const expected = {
    name: "SkinDemo",
    type: "littleskin",
    serverUrl: "https://littleskin.cn",
  };
  assert.deepEqual(await createPreviewGateway(storage).getAccount(), expected);
  for (const serverUrl of [
    undefined,
    "",
    "http://littleskin.cn",
    "https://user:pass@littleskin.cn",
    "https://user@littleskin.cn",
    "not a URL",
  ]) {
    await assert.rejects(
      gateway.saveAccount({ name: "SkinDemo", type: "littleskin", serverUrl }),
      GatewayError,
    );
    assert.deepEqual(await gateway.getAccount(), expected);
  }
  const saved = JSON.parse(storage.getItem(PREVIEW_STORAGE_KEY)!);
  saved.account.serverUrl = "http://invalid.example";
  storage.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(saved));
  assert.equal(
    (await createPreviewGateway(storage).getAccount()).type,
    "offline",
  );
});

test("unavailable local storage permits reading while write failures preserve all instance fields", async () => {
  const gateway = createPreviewGateway({
    getItem: () => {
      throw new Error("SecurityError");
    },
    setItem: () => {
      throw new Error("SecurityError");
    },
  });
  const instance = (await gateway.listInstances())[0];
  await assert.rejects(
    gateway.updateInstance(instance.id, {
      name: "不得部分保存",
      memoryMb: 8192,
      javaPath: "D:/Java/bin/javaw.exe",
      jvmArgs: "-XX:+UseG1GC",
    }),
    (error) => error instanceof GatewayError && error.code === "PERSISTENCE",
  );
  assert.deepEqual((await gateway.listInstances())[0], instance);
});

test("store coalesces initial loading, publishes updates and unsubscribes cleanly", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  let reads = 0;
  let release!: (value: Instance[]) => void;
  const firstRead = new Promise<Instance[]>((resolve) => {
    release = resolve;
  });
  const initial = await gateway.listInstances();
  const adapter = {
    ...gateway,
    listInstances: () => {
      reads += 1;
      return reads === 1 ? firstRead : gateway.listInstances();
    },
  };
  const store = createLauncherStore(adapter);
  let updates = 0;
  const unsubscribe = store.subscribe(() => {
    updates += 1;
  });
  const a = store.ensureLoaded();
  const b = store.ensureLoaded();
  assert.equal(a, b);
  assert.equal(reads, 1);
  assert.equal(store.getSnapshot().loading, true);
  release(initial);
  await a;
  assert.equal(store.getSnapshot().loading, false);
  assert.equal(store.getSnapshot().instances.length, initial.length);
  const created = await store.createInstance(input);
  assert.ok(
    store.getSnapshot().instances.some((item) => item.id === created.id),
  );
  unsubscribe();
  const before = updates;
  await store.saveSettings({ ...DEFAULT_SETTINGS, theme: "light" });
  assert.equal(updates, before);
  assert.equal(store.getSnapshot().settings.theme, "light");
});

test("store exposes bootstrap failure and can recover on retry", async () => {
  const gateway = createPreviewGateway(new MemoryStorage());
  let shouldFail = true;
  const adapter = {
    ...gateway,
    listInstances: async () => {
      if (shouldFail) throw new Error("Connection lost");
      return gateway.listInstances();
    },
  };
  const store = createLauncherStore(adapter);
  await assert.rejects(store.ensureLoaded(), /Connection lost/);
  assert.equal(store.getSnapshot().loading, false);
  assert.equal(
    store.getSnapshot().error,
    "无法连接服务器。请检查网络连接，恢复后重试。",
  );
  shouldFail = false;
  await store.refresh();
  assert.equal(store.getSnapshot().error, null);
  assert.ok(store.getSnapshot().instances.length > 0);
});

test("player messages distinguish disconnects, server responses and local failures", () => {
  const dns = {
    code: "network_failed",
    message:
      "http request failed for https://example.com/version: dns error: 不知道这样的主机。(os error 11001)",
  };
  assert.equal(
    getErrorMessage(dns, true),
    "当前设备未连接网络。请连接网络后重试。",
  );
  assert.equal(
    getErrorMessage(dns, false),
    "无法连接服务器。请检查网络连接，恢复后重试。",
  );
  assert.match(
    getErrorMessage(
      new Error("network timeout for https://example.com"),
      false,
    ),
    /超时/,
  );
  assert.match(
    getErrorMessage(
      { code: "network_failed", message: "http 503 for https://example.com" },
      true,
    ),
    /服务器暂时不可用/,
  );
  assert.match(
    getErrorMessage(new Error("os error 112"), true),
    /磁盘空间不足/,
  );
  assert.match(getErrorMessage(new Error("os error 5"), false), /权限/);
  const hint = "整合包要求 Java 25。请先安装这个版本。";
  assert.equal(
    getErrorMessage({ code: "java_not_found", message: hint }),
    hint,
  );
});

test("store retains unchanged collection and row references across unrelated saves", async () => {
  const store = createLauncherStore(createPreviewGateway(new MemoryStorage()));
  await store.ensureLoaded();
  const before = store.getSnapshot();
  await store.saveSettings({ ...DEFAULT_SETTINGS, theme: "light" });
  assert.equal(store.getSnapshot().instances, before.instances);
  assert.equal(store.getSnapshot().tasks, before.tasks);
  const first = before.instances[0];
  const second = before.instances[1];
  await store.updateInstance(first.id, { jvmArgs: "-XX:+UseG1GC" });
  assert.notEqual(store.getSnapshot().instances, before.instances);
  assert.notEqual(store.getSnapshot().instances[0], first);
  assert.equal(store.getSnapshot().instances[1], second);
});

test("multiple mock accounts persist, switch without duplicates, and remove with a current-account fallback", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  const initial = await gateway.getAccount();
  const offline: Account = { name: "Miner_123", type: "offline" };
  const microsoft: Account = { name: "Miner_123", type: "microsoft" };
  const skin: Account = {
    name: "Miner_123",
    type: "littleskin",
    serverUrl: "https://littleskin.cn",
  };
  const otherSkin: Account = { ...skin, serverUrl: "https://skins.example" };
  await gateway.saveAccount(offline);
  await gateway.saveAccount(microsoft);
  await gateway.saveAccount(skin);
  await gateway.saveAccount(otherSkin);
  assert.equal((await gateway.listAccounts()).length, 5);
  await gateway.saveAccount({ ...offline, name: "  Miner_123  " });
  assert.deepEqual(await gateway.getAccount(), offline);
  assert.equal((await gateway.listAccounts()).length, 5);
  const reloaded = createPreviewGateway(storage);
  assert.deepEqual(await reloaded.listAccounts(), [
    initial,
    offline,
    microsoft,
    skin,
    otherSkin,
  ]);
  assert.deepEqual(await reloaded.getAccount(), offline);
  await reloaded.removeAccount(microsoft);
  assert.deepEqual(await reloaded.getAccount(), offline);
  await reloaded.removeAccount(offline);
  assert.deepEqual(await reloaded.getAccount(), initial);
  await reloaded.removeAccount(initial);
  assert.deepEqual(await reloaded.getAccount(), skin);
  await reloaded.removeAccount(otherSkin);
  await assert.rejects(
    reloaded.removeAccount(skin),
    (error) => error instanceof GatewayError && error.code === "LAST_ACCOUNT",
  );
  assert.deepEqual(await createPreviewGateway(storage).listAccounts(), [skin]);
  assert.deepEqual(await createPreviewGateway(storage).getAccount(), skin);
  await assert.rejects(
    reloaded.removeAccount(initial),
    (error) => error instanceof GatewayError && error.code === "NOT_FOUND",
  );
});

test("persisted account lists reject inconsistent input and strip extra credential fields", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  await gateway.saveAccount({ name: "Test_Miner", type: "offline" });
  const saved = JSON.parse(storage.getItem(PREVIEW_STORAGE_KEY)!);
  for (const accounts of [undefined, [], [saved.account, saved.account]]) {
    storage.setItem(
      PREVIEW_STORAGE_KEY,
      JSON.stringify({ ...saved, accounts }),
    );
    assert.deepEqual(
      await createPreviewGateway(storage).getAccount(),
      await createPreviewGateway().getAccount(),
    );
  }
  saved.account.token = "fixture-token";
  saved.accounts[1].password = "fixture-password";
  storage.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(saved));
  const restored = createPreviewGateway(storage);
  await restored.saveSettings(await restored.getSettings());
  const persisted = storage.getItem(PREVIEW_STORAGE_KEY)!;
  assert.ok(!persisted.includes("fixture-token"));
  assert.ok(!persisted.includes("fixture-password"));
  assert.deepEqual(await restored.getAccount(), {
    name: "Test_Miner",
    type: "offline",
  });
});

test("account list reads are isolated and failed removals do not partially switch the current profile", async () => {
  const memory = new MemoryStorage();
  let denyWrites = false;
  const gateway = createPreviewGateway({
    getItem: (key) => memory.getItem(key),
    setItem: (key, value) => {
      if (denyWrites) throw new Error("QuotaExceededError");
      memory.setItem(key, value);
    },
  });
  const profile: Account = { name: "Miner_123", type: "offline" };
  await gateway.saveAccount(profile);
  const before = await gateway.listAccounts();
  const mutated = await gateway.listAccounts();
  mutated[0].name = "Modified";
  mutated.length = 0;
  assert.deepEqual(await gateway.listAccounts(), before);
  denyWrites = true;
  await assert.rejects(
    gateway.removeAccount(profile),
    (error) => error instanceof GatewayError && error.code === "PERSISTENCE",
  );
  assert.deepEqual(await gateway.getAccount(), profile);
  assert.deepEqual(await gateway.listAccounts(), before);
});

test("store account actions publish both the selected profile and the managed account list", async () => {
  const store = createLauncherStore(createPreviewGateway(new MemoryStorage()));
  await store.ensureLoaded();
  const initial = store.getSnapshot().account;
  const profile: Account = { name: "Managed_Miner", type: "offline" };
  await store.saveAccount(profile);
  assert.deepEqual(store.getSnapshot().account, profile);
  assert.equal(store.getSnapshot().accounts.length, 2);
  await store.removeAccount(profile);
  assert.deepEqual(store.getSnapshot().account, initial);
  assert.deepEqual(store.getSnapshot().accounts, [initial]);
});

// These tests cover account ownership and atomic persistence, not an invented IPC shape.
test("skin updates stay attached to their account without switching the current player", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  const first = await gateway.getAccount();
  const second = await gateway.saveAccount({
    name: "OtherPlayer",
    type: "offline",
  });
  const skin = {
    source: "/minecraft/alex.png",
    model: "slim",
    origin: "local",
    label: "Alex",
  } as const;
  await gateway.updateAccountSkin(first, skin);
  assert.equal((await gateway.getAccount()).name, second.name);
  assert.deepEqual(
    (await gateway.listAccounts()).find((a) => a.name === first.name)?.skin,
    skin,
  );
  await gateway.saveAccount(first); // A stale profile from a list must not erase its assigned skin.
  assert.deepEqual((await gateway.getAccount()).skin, skin);
  const restored = createPreviewGateway(storage);
  assert.deepEqual((await restored.getAccount()).skin, skin);
  await restored.updateAccountSkin(first, null);
  assert.equal((await restored.getAccount()).skin, undefined);
});

test("invalid skins and failed skin writes preserve the complete previous profile", async () => {
  const storage = new MemoryStorage();
  const gateway = createPreviewGateway(storage);
  const current = await gateway.getAccount();
  await assert.rejects(
    gateway.updateAccountSkin(current, {
      source: "https://untrusted.test/image.svg",
      model: "classic",
      origin: "local",
      label: "bad",
    }),
    { code: "VALIDATION" },
  );
  assert.deepEqual(await gateway.getAccount(), current);
  storage.setItem = () => {
    throw new Error("quota");
  };
  await assert.rejects(
    gateway.updateAccountSkin(current, {
      source: "/minecraft/alex.png",
      model: "slim",
      origin: "local",
      label: "Alex",
    }),
    { code: "PERSISTENCE" },
  );
  assert.deepEqual(await gateway.getAccount(), current);
});

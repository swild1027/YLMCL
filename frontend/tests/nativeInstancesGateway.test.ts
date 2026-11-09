import test, { beforeEach, afterEach } from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { Channel } from "@tauri-apps/api/core";
import {
  nativeInstances,
  type CreateInstanceRequest,
  type InstanceSummary,
  type LauncherSettings,
} from "../src/lib/nativeInstancesGateway";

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
  id: "instance-stable-7",
  name: "Renamable name",
  game_dir: "C:/game data/instances/instance-stable-7/game",
  source: {
    kind: "official",
    id: "mojang",
    adapter: "mojang-version-manifest-v2",
  },
  components: [
    { id: "game", version: "opaque-version" },
    { id: "future:component", version: "exact-ref" },
  ],
  identity: { name: "OfflinePlayer", uuid: "authoritative-offline-uuid" },
  install_revision: 0,
  installed: false,
  selected: false,
  created_unix_ms: 100,
  updated_unix_ms: 200,
};

test("instance transport preserves backend identity, components, issues and an empty persisted list", async () => {
  const response = {
    instances: [instance],
    issues: [{ path: "broken/instance.json", message: "unsupported schema" }],
    selected_instance_id: instance.id,
  };
  let current: typeof response | { instances: [] } = response;
  mockIPC((command) => {
    assert.equal(command, "list_instances");
    return current;
  });
  assert.strictEqual(await nativeInstances.list(), response);
  assert.equal(response.instances[0].installed, false);
  current = { instances: [] };
  assert.deepEqual(await nativeInstances.list(), { instances: [] });
});

test("create/rename/select/install keep opaque values and use stable instance ids", async () => {
  const calls: unknown[] = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "select_instance")
      return { selected_instance_id: instance.id };
    if (command === "start_instance_install")
      return { job_id: "real-job-reference" };
    return instance;
  });
  const request: CreateInstanceRequest = {
    name: "Renamable name",
    version: "opaque-version",
    java: "C:/Java With Spaces/bin/java.exe",
    player_name: "OfflinePlayer",
    components: [{ id: "fabric", version: "0.20.1" }],
  };
  assert.strictEqual(await nativeInstances.create(request), instance);
  await nativeInstances.rename({
    instance_id: instance.id,
    name: "New display name",
  });
  assert.deepEqual(await nativeInstances.select({ instance_id: instance.id }), {
    selected_instance_id: instance.id,
  });
  assert.deepEqual(await nativeInstances.install(instance.id), {
    job_id: "real-job-reference",
  });
  assert.deepEqual(calls, [
    ["create_instance", { request }],
    [
      "rename_instance",
      { request: { instance_id: instance.id, name: "New display name" } },
    ],
    ["select_instance", { request: { instance_id: instance.id } }],
    [
      "start_instance_install",
      {
        instanceId: instance.id,
        installerJava: null,
        installerSha1: null,
      },
    ],
  ]);
  assert.equal(instance.name, "Renamable name");
});

test("loader declaration and modpack import use closed commands with exact references", async () => {
  const calls: unknown[] = [];
  let importChannel: Channel | undefined;
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "import_modpack") {
      const onProgress = (args as { onProgress: unknown }).onProgress;
      assert.ok(onProgress instanceof Channel);
      importChannel = onProgress;
      return {
        instance,
        managed_files: 51,
        overrides: 27,
        loader: { id: "fabric", version: "0.14.23-1.20.1" },
      };
    }
    if (command === "start_instance_install")
      return { job_id: "installer-job" };
    return instance;
  });
  assert.strictEqual(
    await nativeInstances.setLoader({
      instance_id: instance.id,
      loader: { id: "forge", version: "47.2.0" },
    }),
    instance,
  );
  await nativeInstances.setLoader({ instance_id: instance.id, loader: null });
  const imported = await nativeInstances.importModpack({
    path: "C:/packs/FO 5.4.1.mrpack",
    name: "FO 5.4.1",
    java: "C:/Java 17/bin/java.exe",
  });
  assert.equal(imported.managed_files, 51);
  assert.equal(imported.overrides, 27);
  assert.equal(imported.loader?.version, "0.14.23-1.20.1");
  assert.deepEqual(
    await nativeInstances.install(instance.id, {
      installer_java: "C:/Java 17/bin/java.exe",
      installer_sha1: "0123456789abcdef0123456789abcdef01234567",
    }),
    { job_id: "installer-job" },
  );
  assert.deepEqual(calls, [
    [
      "set_instance_loader",
      {
        request: {
          instance_id: instance.id,
          loader: { id: "forge", version: "47.2.0" },
        },
      },
    ],
    [
      "set_instance_loader",
      { request: { instance_id: instance.id, loader: null } },
    ],
    [
      "import_modpack",
      {
        onProgress: importChannel,
        request: {
          path: "C:/packs/FO 5.4.1.mrpack",
          name: "FO 5.4.1",
          java: "C:/Java 17/bin/java.exe",
        },
      },
    ],
    [
      "start_instance_install",
      {
        instanceId: instance.id,
        installerJava: "C:/Java 17/bin/java.exe",
        installerSha1: "0123456789abcdef0123456789abcdef01234567",
      },
    ],
  ]);
});

test("launch passes an explicit account id or preserves the offline default", async () => {
  const calls: unknown[] = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    return {
      version: "1.20.1",
      game_dir: instance.game_dir,
      java: "C:/Java/bin/java.exe",
      java_major: 17,
      java_source: "user",
      main_class: "net.minecraft.client.main.Main",
      classpath_entries: 1,
      pid: 42,
      state: "process_started",
      timed_out: false,
      elapsed_ms: 10,
      candidates: [],
    };
  });
  await nativeInstances.launch(instance.id, "msa-real-1");
  await nativeInstances.launch(instance.id);
  assert.deepEqual(calls, [
    ["launch_instance", { instanceId: instance.id, accountId: "msa-real-1" }],
    ["launch_instance", { instanceId: instance.id }],
  ]);
});

test("isolation commands mirror contract field names and null inheritance", async () => {
  const calls: unknown[] = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "launcher_state")
      return { selected_instance_id: instance.id, isolation_policy: "off" };
    if (command === "set_launcher_isolation_policy")
      return {
        selected_instance_id: instance.id,
        isolation_policy: "non_release",
      };
    return { ...instance, isolation_policy: "all", effective_isolation: true };
  });
  const isolated = await nativeInstances.setInstanceIsolation({
    instance_id: instance.id,
    policy: "all",
  });
  assert.equal(isolated.isolation_policy, "all");
  assert.equal(isolated.effective_isolation, true);
  await nativeInstances.setInstanceIsolation({
    instance_id: instance.id,
    policy: null,
  });
  assert.deepEqual(await nativeInstances.launcherState(), {
    selected_instance_id: instance.id,
    isolation_policy: "off",
  });
  const launcher = await nativeInstances.setLauncherIsolationPolicy({
    policy: "non_release",
  });
  assert.equal(launcher.isolation_policy, "non_release");
  assert.deepEqual(calls, [
    [
      "set_instance_isolation",
      { request: { instance_id: instance.id, policy: "all" } },
    ],
    [
      "set_instance_isolation",
      { request: { instance_id: instance.id, policy: null } },
    ],
    ["launcher_state", {}],
    ["set_launcher_isolation_policy", { request: { policy: "non_release" } }],
  ]);
});

test("missing backend capabilities reject unchanged without creating preview instances", async () => {
  const failure = {
    code: "invalid_argument",
    message: "instance data_dir is not configured",
  };
  mockIPC(() => {
    throw failure;
  });
  for (const operation of [
    () => nativeInstances.list(),
    () => nativeInstances.create({ name: "Name", version: "unknown" }),
    () => nativeInstances.select({ instance_id: "missing" }),
    () => nativeInstances.rename({ instance_id: "missing", name: "New" }),
    () => nativeInstances.install("missing"),
    () =>
      nativeInstances.setLoader({
        instance_id: "missing",
        loader: { id: "forge", version: "47.2.0" },
      }),
    () => nativeInstances.importModpack({ path: "C:/missing.mrpack" }),
    () => nativeInstances.launcherState(),
    () =>
      nativeInstances.setInstanceIsolation({
        instance_id: "missing",
        policy: "all",
      }),
    () => nativeInstances.setLauncherIsolationPolicy({ policy: "off" }),
  ])
    await assert.rejects(operation(), (cause) => cause === failure);
});

test("M5 settings fixtures cross the fixed transport unchanged and errors propagate", async () => {
  const defaults: LauncherSettings = JSON.parse(
    readFileSync(
      new URL("../../fixtures/m5/settings-defaults.json", import.meta.url),
      "utf8",
    ),
  );
  const full: LauncherSettings = JSON.parse(
    readFileSync(
      new URL("../../fixtures/m5/settings-full.json", import.meta.url),
      "utf8",
    ),
  );
  const calls: unknown[] = [];
  const failure = { code: "invalid_argument", message: "invalid settings" };
  let reject = false;
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "launcher_state")
      return { isolation_policy: "off", settings: defaults };
    if (command === "set_launcher_settings") {
      if (reject) throw failure;
      return { isolation_policy: "off", settings: full };
    }
    throw new Error("unexpected command");
  });
  assert.deepEqual((await nativeInstances.launcherState()).settings, defaults);
  assert.deepEqual(
    (await nativeInstances.setLauncherSettings({ settings: full })).settings,
    full,
  );
  assert.deepEqual(calls, [
    ["launcher_state", {}],
    ["set_launcher_settings", { request: { settings: full } }],
  ]);
  reject = true;
  await assert.rejects(
    () => nativeInstances.setLauncherSettings({ settings: defaults }),
    (cause) => cause === failure,
  );
});

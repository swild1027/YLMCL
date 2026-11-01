import test, { beforeEach, afterEach } from "node:test";
import assert from "node:assert/strict";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  nativeInstances,
  type CreateInstanceRequest,
  type InstanceSummary,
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
    ["start_instance_install", { instanceId: instance.id }],
  ]);
  assert.equal(instance.name, "Renamable name");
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
  ])
    await assert.rejects(operation(), (cause) => cause === failure);
});

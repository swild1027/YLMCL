import test from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { createNativeInstanceStore } from "../src/lib/nativeInstanceStore";
import type {
  InstanceSummary,
  InstancesGateway,
  LauncherSettings,
} from "../src/lib/nativeInstancesGateway";

const settings: LauncherSettings = JSON.parse(
  readFileSync(
    new URL("../../fixtures/m5/settings-defaults.json", import.meta.url),
    "utf8",
  ),
);

const instance: InstanceSummary = {
  schema_version: 1,
  id: "i-fixture",
  name: "Fixture world",
  game_dir: "C:/fixtures/i-fixture/game",
  source: { kind: "official", id: "mojang" },
  components: [{ id: "game", version: "1.20.1" }],
  identity: {
    name: "FixturePlayer",
    uuid: "00000000-0000-3000-8000-000000000000",
  },
  memory_mb: 4096,
  install_revision: 0,
  installed: false,
  selected: false,
  created_unix_ms: 0,
  updated_unix_ms: 0,
};

function gateway(overrides: Partial<InstancesGateway> = {}) {
  const calls: string[] = [];
  const adapter: InstancesGateway = {
    async list() {
      calls.push("list");
      return { instances: [instance], selected_instance_id: "i-fixture" };
    },
    async launcherState() {
      return {
        selected_instance_id: "i-fixture",
        isolation_policy: "off",
        settings,
      };
    },
    async select(request) {
      calls.push(`select:${request.instance_id}`);
      return {
        selected_instance_id: request.instance_id,
        isolation_policy: "off",
        settings,
      };
    },
    async importModpack(request) {
      calls.push(`import:${request.path}`);
      return { instance, managed_files: 3, overrides: 1 };
    },
    async install(id) {
      calls.push(`install:${id}`);
      return { job_id: "job-fixture" };
    },
    async create() {
      return instance;
    },
    async rename() {
      return instance;
    },
    async update() {
      return instance;
    },
    async setInstanceIsolation() {
      return instance;
    },
    async setLauncherIsolationPolicy(request) {
      return { isolation_policy: request.policy, settings };
    },
    async setLauncherSettings(request) {
      return { isolation_policy: "off", settings: request.settings };
    },
    async setLoader() {
      return instance;
    },
    async launch() {
      throw new Error("not used");
    },
    async sessions() {
      return { sessions: [] };
    },
    async log() {
      return "";
    },
    ...overrides,
  };
  return { adapter, calls };
}

test("the native instance snapshot uses the service selection without preview fallback", async () => {
  const { adapter } = gateway();
  const store = createNativeInstanceStore(adapter);
  await Promise.all([store.ensureLoaded(), store.ensureLoaded()]);
  assert.equal(store.getSnapshot().instances[0].id, "i-fixture");
  assert.equal(store.getSnapshot().selectedInstanceId, "i-fixture");
  await store.select("i-fixture");
  assert.equal(store.getSnapshot().selectedInstanceId, "i-fixture");
});

test("dropping a pack creates and selects the instance before starting its install", async () => {
  const { adapter, calls } = gateway();
  const store = createNativeInstanceStore(adapter);
  const result = await store.importAndInstall("C:/fixtures/pack.mrpack");
  assert.equal(result.jobId, "job-fixture");
  assert.deepEqual(calls, [
    "import:C:/fixtures/pack.mrpack",
    "list",
    "select:i-fixture",
    "list",
    "install:i-fixture",
  ]);
});

test("a refused install does not invent a job or hide the imported instance", async () => {
  const { adapter, calls } = gateway({
    async install(id) {
      calls.push(`install:${id}`);
      throw { code: "invalid_argument", message: "another install is running" };
    },
  });
  const store = createNativeInstanceStore(adapter);
  await assert.rejects(
    store.importAndInstall("C:/fixtures/pack.mrpack"),
    (cause) => {
      assert.deepEqual(cause, {
        code: "invalid_argument",
        message: "another install is running",
      });
      return true;
    },
  );
  assert.equal(store.getSnapshot().selectedInstanceId, "i-fixture");
  assert.deepEqual(
    calls.filter((call) => call.startsWith("install:")),
    ["install:i-fixture"],
  );
});

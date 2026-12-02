import test from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { createNativeInstanceStore } from "../src/lib/nativeInstanceStore";
import type { DownloadTaskSnapshot } from "../src/lib/nativeDownloadTasks";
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
      return { task_id: "job-fixture" } as DownloadTaskSnapshot;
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

test("an accepted pack task returns immediately without selecting or starting a second install", async () => {
  const { adapter, calls } = gateway();
  const store = createNativeInstanceStore(adapter);
  const result = await store.importAndInstall("C:/fixtures/pack.mrpack");
  assert.equal(result.jobId, "job-fixture");
  assert.deepEqual(calls, ["import:C:/fixtures/pack.mrpack", "list"]);
});

test("known selections use the committed receipt and rapid choices keep click order", async () => {
  const rows = [instance, { ...instance, id: "second" }, { ...instance, id: "third" }];
  let reads = 0;
  let finishFirst!: () => void;
  const first = new Promise<void>(resolve => { finishFirst = resolve; });
  const writes: string[] = [];
  const { adapter } = gateway({
    async list() { reads++; return { instances: rows, selected_instance_id: instance.id }; },
    async select({instance_id}) {
      writes.push(instance_id);
      if (instance_id === "second") await first;
      return { selected_instance_id: instance_id, isolation_policy: "all", settings };
    },
  });
  const store = createNativeInstanceStore(adapter);
  await store.ensureLoaded();
  const b = store.select("second"), c = store.select("third");
  await Promise.resolve();
  assert.deepEqual(writes, ["second"]);
  assert.equal(store.getSnapshot().selectedInstanceId, instance.id);
  finishFirst(); await Promise.all([b, c]);
  assert.deepEqual(writes, ["second", "third"]);
  assert.equal(reads, 1);
  assert.deepEqual(store.getSnapshot().instances.filter(i => i.selected).map(i => i.id), ["third"]);
  assert.equal(store.getSnapshot().launcherPolicy, "all");
});

test("a saved instance remains successful when refreshing the list fails", async () => {
  let writes = 0;
  const { adapter } = gateway({
    async create() {
      writes += 1;
      return instance;
    },
    async list() {
      throw { code: "install_failed", message: "failed to read instance list" };
    },
  });
  const store = createNativeInstanceStore(adapter);
  assert.deepEqual(
    await store.create({ name: instance.name, version: "1.20.1" }),
    instance,
  );
  assert.equal(writes, 1);
  assert.match(store.getSnapshot().error, /^实例列表读取失败。/);
});

test("a failed pack task preserves the service error and never starts another install", async () => {
  const { adapter, calls } = gateway({
    async importModpack() {
      throw { code: "install_failed", message: "a required file failed" };
    },
  });
  const store = createNativeInstanceStore(adapter);
  await assert.rejects(
    store.importAndInstall("C:/fixtures/pack.mrpack"),
    (cause) => {
      assert.deepEqual(cause, {
        code: "install_failed",
        message: "a required file failed",
      });
      return true;
    },
  );
  assert.equal(calls.filter((call) => call.startsWith("install:")).length, 0);
});

import test from "node:test";
import assert from "node:assert/strict";
import {
  appearanceAccount,
  createNativeAppearanceStore,
  decodePng,
  encodePng,
} from "../src/lib/nativeAppearanceStore";
import type {
  AppearanceSnapshot,
  NativeAppearanceGateway,
  UpdateAppearanceRequest,
} from "../src/lib/nativeAppearanceGateway";

const offline: AppearanceSnapshot = {
  target: { kind: "offline" },
  display_name: "Fixture offline",
  model: "classic",
  source: "default",
};
const microsoft: AppearanceSnapshot = {
  target: { kind: "account", id: "msa-fixture" },
  display_name: "Fixture player",
  model: "slim",
  source: "default",
};
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

test("appearance uses the requested account and ignores a late previous response", async () => {
  const pending = deferred<AppearanceSnapshot>();
  const store = createNativeAppearanceStore({
    async get(target) {
      return target.kind === "account" ? pending.promise : offline;
    },
    async update() {
      return offline;
    },
  });
  const first = store.load(microsoft.target);
  const second = store.load(offline.target);
  await second;
  pending.resolve(microsoft);
  await first;
  assert.equal(store.getSnapshot().account?.name, "Fixture offline");
  assert.equal(store.getSnapshot().account?.type, "offline");
});

test("sidebar and editor share reads and a late read cannot undo a completed save", async () => {
  const old = deferred<AppearanceSnapshot>();
  const saved = deferred<AppearanceSnapshot>();
  let reads = 0;
  const store = createNativeAppearanceStore({
    get: async () => (++reads === 1 ? offline : old.promise),
    update: async () => saved.promise,
  });
  await store.ensure(offline.target);
  const existing = store.getSnapshot().account;
  const reload = store.load(offline.target);
  assert.equal(store.load(offline.target), reload);
  await store.ensure(offline.target);
  assert.equal(store.getSnapshot().account, existing);
  assert.equal(reads, 2);
  const pending = store.update(offline.target, null);
  assert.equal(store.getSnapshot().busy, true);
  saved.resolve({ ...offline, display_name: "Saved appearance" });
  await pending;
  old.resolve(offline);
  await reload;
  assert.equal(store.getSnapshot().busy, false);
  assert.equal(store.getSnapshot().account?.name, "Saved appearance");
});

test("a native skin is serialized to the service and default Alex stays a built-in asset", async () => {
  const requests: UpdateAppearanceRequest[] = [];
  const adapter: NativeAppearanceGateway = {
    async get() {
      return offline;
    },
    async update(request) {
      requests.push(request);
      return {
        ...offline,
        model: request.model,
        source: request.png ? "local" : "default",
        png: request.png,
      };
    },
  };
  const store = createNativeAppearanceStore(adapter);
  const source = `data:image/png;base64,${encodePng([137, 80, 78, 71])}`;
  await store.update(
    { kind: "offline" },
    { source, model: "classic", origin: "local", label: "fixture.png" },
  );
  assert.deepEqual(requests[0].png, [137, 80, 78, 71]);
  assert.deepEqual(
    decodePng(store.getSnapshot().account?.skin?.source ?? ""),
    [137, 80, 78, 71],
  );
  await store.update(
    { kind: "offline" },
    {
      source: "/minecraft/alex.png",
      model: "slim",
      origin: "local",
      label: "Alex",
    },
  );
  assert.equal(requests[1].png, undefined);
  assert.equal(
    store.getSnapshot().account?.skin?.source,
    "/minecraft/alex.png",
  );
  assert.equal(
    appearanceAccount(microsoft).skin?.source,
    "/minecraft/alex.png",
  );
  assert.throws(() => decodePng("https://example.invalid/skin.png"));
});

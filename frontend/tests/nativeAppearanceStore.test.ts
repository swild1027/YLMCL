import test from "node:test";
import assert from "node:assert/strict";
import {
  appearanceAccount,
  createNativeAppearanceStore,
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

test("a cached skin can paint before refresh; a late cache hit cannot replace a new account", async () => {
  const pending = deferred<AppearanceSnapshot>();
  let cache: ((skin: AppearanceSnapshot) => void) | undefined;
  const store = createNativeAppearanceStore({
    async get(target, onCached) {
      if (target.kind !== "account") return offline;
      cache = onCached;
      return pending.promise;
    },
    async update() {
      return offline;
    },
  });
  const refreshing = store.load(microsoft.target);
  await Promise.resolve();
  cache?.({ ...microsoft, source: "account", image_digest: "b".repeat(40) });
  assert.equal(store.getSnapshot().account?.skin?.label, "上次同步的账号皮肤");
  assert.equal(store.getSnapshot().loading, true);
  await store.load(offline.target);
  cache?.(microsoft);
  pending.resolve(microsoft);
  await refreshing;
  assert.equal(store.getSnapshot().account?.name, offline.display_name);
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
        image_digest: request.png ? "a".repeat(40) : undefined,
      };
    },
  };
  const store = createNativeAppearanceStore(adapter);
  const png = Uint8Array.of(137, 80, 78, 71);
  await store.update({ kind: "offline" }, { png, model: "classic" });
  assert.deepEqual(requests[0].png, png);
  assert.equal(
    store.getSnapshot().account?.skin?.source,
    "http://raster.localhost/" + "a".repeat(40),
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
  await assert.rejects(
    store.update(offline.target, {
      source: "https://example.invalid/skin.png",
      model: "classic",
      origin: "local",
      label: "test",
    }),
  );
});

test("provider textures and vanilla defaults are identity-specific", () => {
  const little = appearanceAccount({
    ...microsoft,
    target: { kind: "account", id: "littleskin-sample" },
    source: "account",
    image_digest: "a".repeat(40),
  });
  assert.equal(little.type, "littleskin");
  assert.equal(little.skin?.origin, "account");
  assert.match(little.skin!.source, /raster.localhost/);
  const skin = appearanceAccount({
    ...offline,
    default_uuid: "00000000-0000-0000-0000-000000000001",
  }).skin;
  assert.equal(skin?.source, "/minecraft/26.2/slim/ari.png");
  assert.equal(skin?.model, "slim");
});

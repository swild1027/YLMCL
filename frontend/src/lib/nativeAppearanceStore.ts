import { useEffect, useSyncExternalStore } from "react";
import { nativeAccountKind } from "./nativeAccountsGateway";
import { getErrorMessage } from "./gateway";
import {
  appearanceTargetKey,
  usesPreview,
  invalidateEquipped,
  nativeAppearance,
  type AppearanceSnapshot,
  type AppearanceTarget,
  type NativeAppearanceGateway,
} from "./nativeAppearanceGateway";
import { ALEX_SKIN, DEFAULT_SKIN, defaultIdentitySkin } from "./skins";
import type { Account, PlayerSkin } from "./types";

interface NativeAppearanceSnapshot {
  account: Account | null;
  target: AppearanceTarget;
  loading: boolean;
  busy: boolean;
  error: string;
}

export function appearanceAccount(
  snapshot: AppearanceSnapshot,
  cached = false,
): Account {
  const skin: PlayerSkin = snapshot.image_digest
    ? {
        source:
          snapshot.normalized_source ??
          `http://raster.localhost/${snapshot.image_digest}`,
        model: snapshot.model,
        origin: snapshot.source === "account" ? "account" : "local",
        label:
          snapshot.source === "account"
            ? "账号当前穿戴的皮肤"
            : "此身份的本地皮肤",
      }
    : snapshot.default_uuid
      ? defaultIdentitySkin(snapshot.default_uuid)
      : {
          source: snapshot.model === "slim" ? ALEX_SKIN : DEFAULT_SKIN,
          model: snapshot.model,
          origin: "local",
          label: snapshot.model === "slim" ? "默认 Alex" : "默认 Steve",
        };
  return {
    name: snapshot.display_name,
    type: nativeAccountKind(
      snapshot.target.kind === "account" ? snapshot.target.id : undefined,
    ),
    skin: cached ? { ...skin, label: "上次同步的账号皮肤" } : skin,
  };
}

export function createNativeAppearanceStore(adapter: NativeAppearanceGateway) {
  let snapshot: NativeAppearanceSnapshot = {
    account: null,
    target: { kind: "offline" },
    loading: true,
    busy: false,
    error: "",
  };
  const subscribers = new Set<() => void>();
  let read: { key: string; promise: Promise<void> } | undefined;
  let writes = 0;
  let writeQueue = Promise.resolve();
  const publish = (patch: Partial<NativeAppearanceSnapshot>) => {
    snapshot = { ...snapshot, ...patch };
    subscribers.forEach((listener) => listener());
  };
  function load(target: AppearanceTarget, clear = false): Promise<void> {
    const key = appearanceTargetKey(target);
    if (!clear && read?.key === key) return read.promise;
    const same = key === appearanceTargetKey(snapshot.target);
    const promise: Promise<void> = Promise.resolve()
      .then(() =>
        adapter.get(target, (cached) => {
          if (read?.promise === promise && !snapshot.account) {
            publish({ account: appearanceAccount(cached, true) });
          }
        }),
      )
      .then(
        (result) => {
          if (read?.promise === promise)
            publish({ account: appearanceAccount(result), loading: false });
        },
        (cause: unknown) => {
          if (read?.promise === promise)
            publish({ loading: false, error: getErrorMessage(cause) });
          throw cause;
        },
      )
      .finally(() => {
        if (read?.promise === promise) read = undefined;
      });
    read = { key, promise };
    publish({
      target,
      ...(same && !clear ? {} : { account: null }),
      loading: true,
      error: "",
    });
    return promise;
  }
  function ensure(target: AppearanceTarget) {
    if (
      snapshot.account &&
      appearanceTargetKey(target) === appearanceTargetKey(snapshot.target)
    )
      return Promise.resolve();
    return load(target);
  }
  async function update(
    target: AppearanceTarget,
    skin: PlayerSkin | { model: PlayerSkin["model"]; png: Uint8Array } | null,
  ) {
    if (
      skin &&
      "source" in skin &&
      ![DEFAULT_SKIN, ALEX_SKIN].includes(skin.source)
    )
      throw new Error("请选择本地 PNG 或内置默认皮肤。");
    const key = appearanceTargetKey(target);
    const png = skin && "png" in skin ? skin.png : undefined;
    const preview = usesPreview(target);
    if (
      !preview &&
      target.kind === "account" &&
      nativeAccountKind(target.id) !== "offline"
    )
      throw Error("在线账号只能在提供方换肤，或先开启本地预览。");
    const pending = writeQueue.then(() =>
      adapter.update({
        target,
        model: skin?.model ?? "classic",
        preview,
        ...(png ? { png } : {}),
      }),
    );
    writeQueue = pending.then(
      () => {},
      () => {},
    );
    writes += 1;
    publish({ busy: true });
    try {
      const result = await pending;
      if (
        key === appearanceTargetKey(snapshot.target) &&
        preview === usesPreview(target)
      ) {
        read = undefined;
        publish({ account: appearanceAccount(result), loading: false });
      }
    } catch (cause) {
      if (key === appearanceTargetKey(snapshot.target))
        publish({ error: getErrorMessage(cause) });
      throw cause;
    } finally {
      writes -= 1;
      if (writes === 0) publish({ busy: false });
    }
  }
  return {
    load,
    ensure,
    update,
    getSnapshot: () => snapshot,
    subscribe(listener: () => void) {
      subscribers.add(listener);
      return () => subscribers.delete(listener);
    },
  };
}

export const nativeAppearanceStore =
  createNativeAppearanceStore(nativeAppearance);

export function useNativeAppearance(target: AppearanceTarget, enabled = true) {
  const state = useSyncExternalStore(
    nativeAppearanceStore.subscribe,
    nativeAppearanceStore.getSnapshot,
    nativeAppearanceStore.getSnapshot,
  );
  const key = appearanceTargetKey(target);
  useEffect(() => {
    if (!enabled) return;
    const read =
      target.kind === "account" && !usesPreview(target)
        ? nativeAppearanceStore.load
        : nativeAppearanceStore.ensure;
    void read(target).catch(() => {});
  }, [key, enabled]);
  useEffect(() => {
    if (!enabled || target.kind !== "account") return;
    const refresh = () => {
      if (!usesPreview(target))
        void nativeAppearanceStore.load(target).catch(() => {});
    };
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [key, enabled]);
  return {
    ...state,
    ...(enabled && appearanceTargetKey(state.target) === key
      ? {}
      : { target, account: null, loading: true, error: "" }),
    update: (
      skin: PlayerSkin | { model: PlayerSkin["model"]; png: Uint8Array } | null,
    ) => nativeAppearanceStore.update(target, skin),
    reload: (clear = false) => {
      invalidateEquipped(target);
      return nativeAppearanceStore.load(target, clear);
    },
  };
}

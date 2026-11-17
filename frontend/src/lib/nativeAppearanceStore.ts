import { useEffect, useSyncExternalStore } from "react";
import { getErrorMessage } from "./gateway";
import {
  appearanceTargetKey,
  nativeAppearance,
  type AppearanceSnapshot,
  type AppearanceTarget,
  type NativeAppearanceGateway,
} from "./nativeAppearanceGateway";
import { ALEX_SKIN, DEFAULT_SKIN } from "./skins";
import type { Account, PlayerSkin } from "./types";

interface NativeAppearanceSnapshot {
  account: Account | null;
  target: AppearanceTarget;
  loading: boolean;
  busy: boolean;
  error: string;
}

export function appearanceAccount(snapshot: AppearanceSnapshot): Account {
  const skin: PlayerSkin = snapshot.png
    ? {
        source: `data:image/png;base64,${encodePng(snapshot.png)}`,
        model: snapshot.model,
        origin: "local",
        label: "此身份的本地皮肤",
      }
    : {
        source: snapshot.model === "slim" ? ALEX_SKIN : DEFAULT_SKIN,
        model: snapshot.model,
        origin: "local",
        label: snapshot.model === "slim" ? "默认 Alex" : "默认 Steve",
      };
  return {
    name: snapshot.display_name,
    type: snapshot.target.kind === "account" ? "microsoft" : "offline",
    skin,
  };
}

export function encodePng(bytes: number[]): string {
  let binary = "";
  for (let index = 0; index < bytes.length; index += 8192) {
    binary += String.fromCharCode(...bytes.slice(index, index + 8192));
  }
  return btoa(binary);
}

export function decodePng(source: string): number[] {
  const prefix = "data:image/png;base64,";
  if (!source.startsWith(prefix)) throw new Error("皮肤必须是本地 PNG 文件。");
  const binary = atob(source.slice(prefix.length));
  return Array.from(binary, (character) => character.charCodeAt(0));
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
  function load(target: AppearanceTarget): Promise<void> {
    const key = appearanceTargetKey(target);
    if (read?.key === key) return read.promise;
    const same = key === appearanceTargetKey(snapshot.target);
    const promise: Promise<void> = Promise.resolve()
      .then(() => adapter.get(target))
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
      ...(same ? {} : { account: null }),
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
  async function update(target: AppearanceTarget, skin: PlayerSkin | null) {
    if (
      skin &&
      !skin.source.startsWith("data:image/png;base64,") &&
      ![DEFAULT_SKIN, ALEX_SKIN].includes(skin.source)
    )
      throw new Error("皮肤来源不受支持；请选择本地 PNG 或内置默认皮肤。");
    const key = appearanceTargetKey(target);
    const same = key === appearanceTargetKey(snapshot.target);
    const png = skin?.source.startsWith("data:image/png;base64,")
      ? decodePng(skin.source)
      : undefined;
    const pending = writeQueue.then(() =>
      adapter.update({
        target,
        model: skin?.model ?? "classic",
        ...(png ? { png } : {}),
      }),
    );
    writeQueue = pending.then(
      () => {},
      () => {},
    );
    if (!same) read = undefined;
    writes += 1;
    publish({
      target,
      ...(same ? {} : { account: null, loading: false }),
      busy: true,
      error: "",
    });
    try {
      const result = await pending;
      if (key === appearanceTargetKey(snapshot.target)) {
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

export function useNativeAppearance(target: AppearanceTarget) {
  const state = useSyncExternalStore(
    nativeAppearanceStore.subscribe,
    nativeAppearanceStore.getSnapshot,
    nativeAppearanceStore.getSnapshot,
  );
  const key = appearanceTargetKey(target);
  useEffect(() => {
    void nativeAppearanceStore.ensure(target).catch(() => {});
  }, [key]);
  return {
    ...state,
    ...(appearanceTargetKey(state.target) === key
      ? {}
      : { target, account: null, loading: true, error: "" }),
    update: (skin: PlayerSkin | null) =>
      nativeAppearanceStore.update(target, skin),
    reload: () => nativeAppearanceStore.load(target),
  };
}

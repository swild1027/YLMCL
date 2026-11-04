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
  let revision = 0;
  const publish = (patch: Partial<NativeAppearanceSnapshot>) => {
    snapshot = { ...snapshot, ...patch };
    subscribers.forEach((listener) => listener());
  };
  async function load(target: AppearanceTarget) {
    const current = ++revision;
    publish({ target, loading: true, account: null, error: "" });
    try {
      const result = await adapter.get(target);
      if (current === revision)
        publish({ account: appearanceAccount(result), loading: false });
    } catch (cause) {
      if (current === revision)
        publish({ loading: false, error: getErrorMessage(cause) });
      throw cause;
    }
  }
  async function update(target: AppearanceTarget, skin: PlayerSkin | null) {
    if (
      skin &&
      !skin.source.startsWith("data:image/png;base64,") &&
      ![DEFAULT_SKIN, ALEX_SKIN].includes(skin.source)
    )
      throw new Error("皮肤来源不受支持；请选择本地 PNG 或内置默认皮肤。");
    const current = ++revision;
    publish({ target, busy: true, error: "" });
    try {
      const result = await adapter.update({
        target,
        model: skin?.model ?? "classic",
        ...(skin?.source.startsWith("data:image/png;base64,")
          ? { png: decodePng(skin.source) }
          : {}),
      });
      if (current === revision)
        publish({ account: appearanceAccount(result), loading: false });
    } catch (cause) {
      if (current === revision) publish({ error: getErrorMessage(cause) });
      throw cause;
    } finally {
      if (current === revision) publish({ busy: false });
    }
  }
  return {
    load,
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
    void nativeAppearanceStore.load(target).catch(() => {});
  }, [key]);
  return {
    ...state,
    update: (skin: PlayerSkin | null) =>
      nativeAppearanceStore.update(target, skin),
    reload: () => nativeAppearanceStore.load(target),
  };
}

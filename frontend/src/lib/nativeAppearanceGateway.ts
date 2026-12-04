import { nativeAccountKind } from "./nativeAccountsGateway";
import { legacySkinSource } from "./skins";

export type AppearanceTarget =
  | { kind: "offline" }
  | { kind: "instance"; id: string }
  | { kind: "account"; id: string };
export type SkinModel = "classic" | "slim";
export interface AppearanceSnapshot {
  target: AppearanceTarget;
  display_name: string;
  model: SkinModel;
  source: "default" | "local" | "account";
  default_uuid?: string;
  legacy?: boolean;
  normalized_source?: string;
  image_digest?: string;
}
export interface UpdateAppearanceRequest {
  target: AppearanceTarget;
  model: SkinModel;
  png?: Uint8Array;
  preview?: boolean;
}
export interface NativeAppearanceGateway {
  get(
    target: AppearanceTarget,
    onCached?: (snapshot: AppearanceSnapshot) => void,
  ): Promise<AppearanceSnapshot>;
  update(request: UpdateAppearanceRequest): Promise<AppearanceSnapshot>;
}

const prefKey = (target: AppearanceTarget) =>
  "ylmcl:preview-skin:" + appearanceTargetKey(target);
export function usesPreview(target: AppearanceTarget) {
  return (
    typeof window !== "undefined" &&
    typeof localStorage !== "undefined" &&
    localStorage.getItem(prefKey(target)) === "1"
  );
}
export function setPreviewMode(target: AppearanceTarget, enabled: boolean) {
  if (enabled) localStorage.setItem(prefKey(target), "1");
  else localStorage.removeItem(prefKey(target));
}
async function normalized(snapshot: AppearanceSnapshot) {
  if (snapshot.legacy && snapshot.image_digest) {
    return {
      ...snapshot,
      normalized_source: await legacySkinSource(
        `http://raster.localhost/${snapshot.image_digest}`,
      ),
    };
  }
  return snapshot;
}
async function local(target: AppearanceTarget, preview = false) {
  const { invoke } = await import("@tauri-apps/api/core");
  return normalized(
    await invoke<AppearanceSnapshot>("get_appearance", { target, preview }),
  );
}
const profiles = new Map<
  string,
  { expires: number; promise: Promise<AppearanceSnapshot>; ready: boolean }
>();
export function invalidateEquipped(target: AppearanceTarget) {
  if (target.kind === "account") profiles.delete(target.id);
}
export async function actualAppearance(
  target: AppearanceTarget,
  onCached?: (snapshot: AppearanceSnapshot) => void,
): Promise<AppearanceSnapshot> {
  if (target.kind !== "account" || nativeAccountKind(target.id) === "offline")
    return local(target);
  const prior = profiles.get(target.id);
  const entry =
    prior && prior.expires > Date.now()
      ? prior
      : {
          expires: Date.now() + 60_000,
          ready: false,
          promise: import("@tauri-apps/api/core")
            .then(({ invoke }) =>
              invoke<AppearanceSnapshot>("get_account_skin", {
                accountId: target.id,
              }),
            )
            .then(normalized),
        };
  profiles.set(target.id, entry);
  const cached =
    onCached && !entry.ready
      ? import("@tauri-apps/api/core")
          .then(({ invoke }) =>
            invoke<AppearanceSnapshot | null>("get_cached_account_skin", {
              accountId: target.id,
            }),
          )
          .then(async (value) => {
            if (!value || entry.ready) return;
            const skin = await normalized(value);
            if (!entry.ready) onCached(skin);
          })
          .catch((error) =>
            console.warn("Cached account skin could not be read", error),
          )
      : undefined;
  try {
    const skin = await entry.promise;
    entry.ready = true;
    return skin;
  } catch (error) {
    if (profiles.get(target.id) === entry) profiles.delete(target.id);
    await cached;
    throw error;
  }
}
export const nativeAppearance: NativeAppearanceGateway = {
  get: (target, onCached) =>
    usesPreview(target)
      ? local(target, true)
      : actualAppearance(target, onCached),
  async update(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    const { png, preview, ...metadata } = request;
    return invoke("update_appearance", png ?? new Uint8Array(), {
      headers: {
        "x-preview": preview ? "1" : "0",
        "x-appearance": encodeURIComponent(JSON.stringify(metadata)),
      },
    });
  },
};

export function appearanceTargetKey(target: AppearanceTarget): string {
  return JSON.stringify(target);
}

export const skinHistory = {
  async retention() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<boolean>("skin_history_retention");
  },
  async setRetention(enabled: boolean) {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("set_skin_history_retention", { enabled });
  },
  async open() {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("open_skin_history");
  },
};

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
  get(target: AppearanceTarget): Promise<AppearanceSnapshot>;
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
  { expires: number; promise: Promise<AppearanceSnapshot> }
>();
export function invalidateEquipped(target: AppearanceTarget) {
  if (target.kind === "account") profiles.delete(target.id);
}
export async function actualAppearance(
  target: AppearanceTarget,
): Promise<AppearanceSnapshot> {
  if (target.kind !== "account" || nativeAccountKind(target.id) === "offline")
    return local(target);
  const prior = profiles.get(target.id);
  if (prior && prior.expires > Date.now()) return prior.promise;
  const promise = import("@tauri-apps/api/core")
    .then(({ invoke }) =>
      invoke<AppearanceSnapshot>("get_account_skin", { accountId: target.id }),
    )
    .then(normalized);
  profiles.set(target.id, { expires: Date.now() + 60_000, promise });
  try {
    return await promise;
  } catch (error) {
    if (profiles.get(target.id)?.promise === promise)
      profiles.delete(target.id);
    throw error;
  }
}
export const nativeAppearance: NativeAppearanceGateway = {
  get: (target) =>
    usesPreview(target) ? local(target, true) : actualAppearance(target),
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

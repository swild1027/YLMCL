export type AppearanceTarget =
  | { kind: "offline" }
  | { kind: "instance"; id: string }
  | { kind: "account"; id: string };
export type SkinModel = "classic" | "slim";
export interface AppearanceSnapshot {
  target: AppearanceTarget;
  display_name: string;
  model: SkinModel;
  source: "default" | "local";
  image_digest?: string;
}
export interface UpdateAppearanceRequest {
  target: AppearanceTarget;
  model: SkinModel;
  png?: Uint8Array;
}
export interface NativeAppearanceGateway {
  get(target: AppearanceTarget): Promise<AppearanceSnapshot>;
  update(request: UpdateAppearanceRequest): Promise<AppearanceSnapshot>;
}

export const nativeAppearance: NativeAppearanceGateway = {
  async get(target) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("get_appearance", { target });
  },
  async update(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    const { png, ...metadata } = request;
    return invoke("update_appearance", png ?? new Uint8Array(), {
      headers: { "x-appearance": encodeURIComponent(JSON.stringify(metadata)) },
    });
  },
};

export function appearanceTargetKey(target: AppearanceTarget): string {
  return JSON.stringify(target);
}

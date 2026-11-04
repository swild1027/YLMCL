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
  png?: number[];
}
export interface UpdateAppearanceRequest {
  target: AppearanceTarget;
  model: SkinModel;
  png?: number[];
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
    return invoke("update_appearance", { request });
  },
};

export function appearanceTargetKey(target: AppearanceTarget): string {
  return JSON.stringify(target);
}

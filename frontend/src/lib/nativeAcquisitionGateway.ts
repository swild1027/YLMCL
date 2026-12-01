import type { CreateInstanceRequest } from "./nativeInstancesGateway";
import { refreshTaskObservation } from "./nativeTransferActivity";

// Mirrors contract/acquisition.rs. The app owns deduplication and installation.
export interface CreateAndInstallRequest {
  dedupe_key: string;
  installer_java?: string;
  instance: CreateInstanceRequest;
  source_mode?: "auto" | "official" | "bmclapi";
}
export interface CreateAndInstallResponse {
  dedupe_key: string;
  instance_id: string;
  job_id: string;
  created_now: boolean;
  resumed: boolean;
  request_fingerprint: string;
}
export function createAcquisitionGateway(
  invoke: (
    command: string,
    args: { request: CreateAndInstallRequest },
  ) => Promise<CreateAndInstallResponse>,
) {
  return {
    submit: (request: CreateAndInstallRequest) =>
      invoke("create_and_install", { request }),
  };
}
export const nativeAcquisitionGateway = createAcquisitionGateway(
  async (command, args) => {
    const { invoke } = await import("@tauri-apps/api/core");
    const result = await invoke<CreateAndInstallResponse>(command, args);
    refreshTaskObservation();
    return result;
  },
);

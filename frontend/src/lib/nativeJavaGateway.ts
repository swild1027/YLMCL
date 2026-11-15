import { invoke } from "@tauri-apps/api/core";
import { refreshTaskObservation } from "./nativeTransferActivity";
import type { DownloadTaskSnapshot } from "./nativeDownloadTasks";
export interface JavaRuntime {
  path: string;
  source: string;
  version: string | null;
  major: number | null;
  architecture: string | null;
  vendor: string | null;
  early_access: boolean;
  available: boolean;
  diagnostic: string | null;
  managed_id: string | null;
}
export interface JavaRelease {
  id: string;
  major: number;
  version: string;
  image_type: "jre" | "jdk";
  architecture: string;
  os: string;
  release_channel: string;
  published_at: string | null;
  size: number;
  sha256: string;
  url: string;
}
interface Inventory {
  runtimes: JavaRuntime[];
}
export const nativeJava = {
  list: () => invoke<Inventory>("list_java"),
  scan: () => invoke<Inventory>("scan_java"),
  add: (path: string) => invoke<Inventory>("add_java", { path }),
  forget: (path: string) => invoke<Inventory>("forget_java", { path }),
  remove: (id: string) => invoke<void>("remove_managed_java", { id }),
  catalog: (major: number, image_type: "jre" | "jdk", early_access: boolean) =>
    invoke<JavaRelease[]>("java_catalog", {
      request: { major, image_type, early_access },
    }),
  choose: () => invoke<string | null>("choose_java_executable"),
  install: async (release: JavaRelease) => {
    await invoke<DownloadTaskSnapshot>("start_download", {
      recipe: {
        kind: "java",
        request: { release },
      },
    });
    refreshTaskObservation();
  },
};

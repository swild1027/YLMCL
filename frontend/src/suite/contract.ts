export type Scope = { cobblemon: string; beconomy: string };
export type Parts = { world: boolean; pokemon: boolean; balance: boolean };
export type Intent = { requestId: string; name: string };
export type Mode = {
  state: string;
  supported: boolean;
  installed: boolean;
  active: boolean;
  enabled: boolean;
  platform: string | null;
  probing: boolean;
  slowProbe: boolean;
  problem: string | null;
  pending: (Intent & { sealed: boolean }) | null;
};
export type Point = {
  id: string;
  name: string;
  createdAt: number;
  worlds: Record<string, string>;
  fileCount: number;
  stagingRetained?: boolean;
  logicalBytes: number;
  addedPackedBytes: number;
  assetScope?: Scope;
  assetScopeSource?: string;
};
export type Activity = Intent &
  (
    | { phase: "capturing" | "packing" | "interrupted" }
    | { phase: "saved"; addedPackedBytes: number }
    | { phase: "failed"; error: string }
  );
export type Preferences = {
  jvmArgs?: string;
  memoryMib?: number;
  java?: string | null;
  jar?: string;
  [key: string]: unknown;
};
type None = Record<string, never>;
type Api = {
  pointActivity: [None, Activity | null];
  onlinePointMode: [None, Mode];
  worldPoints: [None, { points: Point[]; repositoryBytes: number }];
  worldPointAssetSettings: [None, Scope];
  worldPointRestoreOptions: [
    { point: string },
    { current: Scope; available: Parts },
  ];
  createWorldPoint: [Intent, Point];
  createOnlinePoint: [Intent, Point];
  discardOnlinePoint: [{ task: string; requestId: string }, unknown];
  setOnlinePoints: [{ enabled: boolean; requestId: string }, unknown];
  applyWorldPoint: [
    {
      point: string;
      name: string;
      requestId: string;
      reviewedAssetSettings: Scope;
      restoreParts: Parts;
    },
    { restoredParts: Parts },
  ];
  forgetWorldPoint: [{ point: string; requestId: string }, unknown];
  restoreWorldPoint: [
    { point: string; destination: string; requestId: string },
    { destination: string },
  ];
  compactWorldPoints: [{ requestId: string }, { releasedBytes: number }];
  localMemoryCapacity: [None, { total_mb: number; available_mb: number }];
  details: [None, { launchJar?: string; version?: string; managed?: boolean }];
  preferences: [None, Preferences];
  savePreferences: [{ preferences: Preferences }, unknown];
  javaInventory: [None, { path: string; version: string }[]];
  prepareJava: [{ version: string }, string];
  pick: [{ kind: "java" | "folder" }, string | null];
};
export type SuiteRPC = <K extends keyof Api>(
  op: K,
  ...args: None extends Api[K][0] ? [] : [Api[K][0]]
) => Promise<Api[K][1]>;
export type PageContext = {
  id: string;
  caption: string;
  current: () => boolean;
  rpc: SuiteRPC;
  notify: (message: string) => void;
  draft: (key: string) => string | undefined;
  edit: (key: string, value: string | undefined) => void;
  stateChanged: (state: string) => void;
};
export const intent = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
export const reason = (error: unknown) =>
  error instanceof Error ? error.message : String(error);

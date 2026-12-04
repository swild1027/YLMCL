import type {GroupPlan, FileDifference} from "../lib/environmentTypes";
import type {
  ResourceQuery,
  ResourceQueryResult,
  ResourceSource,
  ResourceFilesResponse,
  PageRequest,
} from "../lib/acquisition";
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
export type ExtensionChoice = {
  source?: ResourceSource;
  project_id: string;
  file_id: string;
  game_version: string;
  loader: string;
  sha1: string;
  file_name: string;
};
export type LibraryItem = {
  key: string;
  iconUrl?: string | null;
  title: string;
  choice: ExtensionChoice;
  at: number;
  available?: boolean;
};
export type InstalledExtension = {
  type: "plugin" | "mod";
  name: string;
  file: string;
  version?: string | number | null;
  description?: string | null;
  authors?: string[];
  depends?: string[];
  commands?: string[];
  modIds?: string[];
  clientOnly?: boolean;
  enabledOnDisk: boolean;
  error?: string;
};
export type Change = {
  kind: string;
  name: string;
  target: string;
  choice?: ExtensionChoice | null;
};
export type DownloadProgress = {
  key: string;
  name: string;
  task: number;
  phase:
    "checking" | "downloading" | "paused" | "cancelling" | "saving" | "staging";
  downloaded: number;
  total: number | null;
};
export type CreationTask = {
  id: string;
  attempt: number;
  started: number;
  actions: ("pause" | "resume" | "stop" | "retry")[];
  status:
    | "running"
    | "pausing"
    | "paused"
    | "stopping"
    | "stopped"
    | "interrupted"
    | "failed"
    | "done";
  phase:
    | "resolve"
    | "java"
    | "handoff"
    | "core"
    | "archive"
    | "mods"
    | "extract"
    | "loaderDownload"
    | "installer"
    | "publish";
  input: {
    kind?: string;
    pack?: { project_id: string };
    title?: string;
    version: string;
  };
  bytes: [number, number | null] | null;
  result: { id: string; name: string } | null;
  error: string | null;
};
type Api = {
  gameVersions: [None, { versions: { id: string; kind: string; released?: string }[] }];
  creationList: [None, CreationTask[]];
  creationControl: [
    { job: string; attempt: number; action: "pause" | "resume" | "stop" },
    CreationTask,
  ];
  creationRetry: [{ job: string; attempt: number }, CreationTask];
  serverRequirements: [None,{requirements:ServerRule[]}|null];
  saveServerRequirements: [{requestId:string;requirements:ServerRule[];expected:ServerRule[]},{format:number;source:string;requirements:ServerRule[]}];
  extensionEnvironment: [None, { observed: {components:[string,string][];files:Record<string,string|null>}; groups:GroupPlan;share:unknown }];
  compareExtensionEnvironments: [{base:unknown;local:unknown;candidate:unknown}, FileDifference[]];
  extensionInventory: [
    None,
    { items: InstalledExtension[]; kind?: string; version?: string },
  ];
  pending: [None, { revision: string; changes: Change[] }];
  toggleExtension: [
    { target: string; enable: boolean; revision: string },
    unknown,
  ];
  discard: [{ target: string; revision: string }, unknown];
  stageLocalExtension: [{ jar: string }, unknown];
  extensionLabels: [{ ids: string[]; source?: ResourceSource }, Record<string, string>];
  extensionSearch: [{ query: ResourceQuery }, ResourceQueryResult];
  extensionFiles: [
    {
      pin?: string;
      query: {
        source?: ResourceSource;
        project_id: string;
        game_version: string;
        loader: string;
        page: PageRequest;
      };
    },
    ResourceFilesResponse & { title: string },
  ];
  extensionAcquire: [
    { choice: ExtensionChoice; stage?: boolean },
    LibraryItem | { cancelled: true },
  ];
  extensionControl: [
    { key: string; task: number; action: "pause" | "resume" | "cancel" },
    { active: DownloadProgress[] },
  ];
  extensionRemove: [{ key: string }, null];
  extensionStage: [{ key: string; game?: string }, unknown];
  extensionReveal: [{ key: string }, unknown];
  extensionActivity: [None, { active: DownloadProgress[] }];
  extensionLibrary: [
    None,
    {
      items: LibraryItem[];
      issues: string[];
      active?: DownloadProgress[];
      lastFailure?: string;
    },
  ];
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
  details: [
    None,
    { launchJar?: string; version?: string; kind?: string; managed?: boolean },
  ];
  preferences: [None, Preferences];
  savePreferences: [{ preferences: Preferences }, unknown];
  javaInventory: [None, { path: string; version: string }[]];
  prepareJava: [{ version: string }, string];
  pick: [{ kind: "java" | "folder" | "jar" }, string | null];
};
export type SuiteRPC = <K extends keyof Api>(
  op: K,
  ...args: None extends Api[K][0] ? [] : [Api[K][0]]
) => Promise<Api[K][1]>;
export type PageContext = {
  id: string;
  caption: string;
  remote: boolean;
  openCreation: () => void;
  openCreated: (id: string) => Promise<void>;
  syncCreated: (ids: string[]) => Promise<void>;
  openDownloads: () => void;
  openPlugins: () => void;
  openServers: () => void;
  focusFile?: string;
  startupFocus?: "java" | "core";
  attachTodo: (parent: HTMLElement, file: string) => void;
  openMaintenance: () => void;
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

export type ServerRule = {mod_id:string;version?:string|null;sha1?:string|null};

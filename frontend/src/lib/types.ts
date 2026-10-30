export type Loader = "Vanilla" | "Fabric" | "Forge" | "NeoForge" | "Quilt";
export type Cover = "forest" | "mountain" | "cherry" | "ocean";

export interface Instance {
  id: string;
  name: string;
  version: string;
  loader: Loader;
  description: string;
  cover: Cover;
  lastPlayed?: string;
  playTimeMinutes: number;
  memoryMb: number;
  javaPath?: string;
  jvmArgs?: string;
  favorite: boolean;
}

export type NewInstance = Pick<
  Instance,
  "name" | "version" | "loader" | "cover"
> &
  Partial<Pick<Instance, "description" | "memoryMb" | "javaPath" | "jvmArgs">>;

export type TaskStatus =
  "queued" | "downloading" | "paused" | "completed" | "cancelled" | "failed";
export interface Task {
  id: string;
  name: string;
  version: string;
  progress: number;
  status: TaskStatus;
  downloadedMb: number;
  totalMb: number;
  speedMbps: number;
  error?: string;
}

export interface Settings {
  theme: "dark" | "light" | "system";
  biome?: "forest" | "cherry" | "desert" | "snow" | "nether" | "end";
  memoryMb: number;
  javaPath: string;
  gameDirectory: string;
  downloadSource: "auto" | "official" | "bmclapi";
  concurrency: "guarded" | "auto" | "64" | "128";
  reduceMotion: boolean;
  closeBehavior: "minimize" | "exit";
  advanced?: {
    autoMemory: boolean;
    jvmArguments: string;
    downloadLimitMbps: number;
    proxyUrl: string;
  };
}

/** Frontend skin view model; online resolution waits for the auth contract. */
export interface PlayerSkin {
  source: string;
  model: "classic" | "slim";
  origin: "local" | "account";
  label: string;
}

export interface Account {
  name: string;
  type: "offline" | "microsoft" | "littleskin";
  serverUrl?: string;
  skin?: PlayerSkin;
}

export interface Resource {
  id: string;
  name: string;
  author: string;
  description: string;
  category: "modpack" | "mod" | "shader" | "resourcepack" | "datapack";
  downloads: number;
  version: string;
  color: string;
  source?: "modrinth" | "curseforge";
  loaders?: Loader[];
}

// Frontend-only view models. These are deliberately not an IPC contract.
export type GatewayMode = "preview" | "native";
export interface MockOperationResult {
  message: string;
}
export interface LauncherGateway {
  readonly mode: GatewayMode;
  listInstances(): Promise<Instance[]>;
  createInstance(input: NewInstance): Promise<Instance>;
  updateInstance(
    id: string,
    patch: Partial<Omit<Instance, "id">>,
  ): Promise<Instance>;
  deleteInstance(id: string): Promise<void>;
  listTasks(): Promise<Task[]>;
  pauseTask(id: string): Promise<void>;
  resumeTask(id: string): Promise<void>;
  cancelTask(id: string): Promise<void>;
  listResources(): Promise<Resource[]>;
  getSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<Settings>;
  getAccount(): Promise<Account>;
  listAccounts(): Promise<Account[]>;
  saveAccount(account: Account): Promise<Account>;
  updateAccountSkin(account: Account, skin: PlayerSkin | null): Promise<void>;
  removeAccount(profile: Account): Promise<void>;
  launchInstance(id: string): Promise<void>;
  installResource(id: string): Promise<void>;
  runOperation(
    operation: string,
    input: Record<string, unknown>,
  ): Promise<MockOperationResult>;
}

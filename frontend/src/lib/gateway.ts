import {
  DEFAULT_SETTINGS,
  INITIAL_ACCOUNT,
  INITIAL_INSTANCES,
  INITIAL_TASKS,
  PREVIEW_RESOURCES,
} from "./data";
import type {
  Account,
  Instance,
  LauncherGateway,
  NewInstance,
  Settings,
  Task,
} from "./types";
import { validPlayerSkin } from "./skins";

export { DEFAULT_SETTINGS } from "./data";
export const PREVIEW_STORAGE_KEY = "ylmcl-rust:preview:v1";

export class GatewayError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "GatewayError";
    this.code = code;
  }
}

export function getErrorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  if (
    error &&
    typeof error === "object" &&
    "message" in error &&
    typeof error.message === "string"
  )
    return error.message;
  return "操作未完成，请重试。";
}

export interface PreviewStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

interface PreviewState {
  schema: 1;
  instances: Instance[];
  tasks: Task[];
  settings: Settings;
  account: Account;
  accounts: Account[];
}

const clone = <T>(value: T): T => structuredClone(value);
const loaders = ["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"];
const covers = ["forest", "mountain", "cherry", "ocean"];
const taskStatuses = [
  "queued",
  "downloading",
  "paused",
  "completed",
  "cancelled",
  "failed",
];
const isObject = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);
const isNumber = (value: unknown, min: number, max: number): value is number =>
  typeof value === "number" &&
  Number.isFinite(value) &&
  value >= min &&
  value <= max;
const isString = (value: unknown, max = 1024): value is string =>
  typeof value === "string" &&
  value.length <= max &&
  !/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(value);
const isName = (value: unknown): value is string =>
  isString(value, 48) && value.trim().length > 0;

function validInstance(value: unknown): value is Instance {
  return (
    isObject(value) &&
    isString(value.id, 100) &&
    value.id.length > 0 &&
    isName(value.name) &&
    isString(value.version, 64) &&
    value.version.trim().length > 0 &&
    loaders.includes(value.loader as string) &&
    covers.includes(value.cover as string) &&
    isString(value.description) &&
    typeof value.favorite === "boolean" &&
    isNumber(value.playTimeMinutes, 0, Number.MAX_SAFE_INTEGER) &&
    isNumber(value.memoryMb, 512, 65536) &&
    (value.javaPath === undefined || isString(value.javaPath)) &&
    (value.jvmArgs === undefined || isString(value.jvmArgs, 2048)) &&
    (value.lastPlayed === undefined ||
      (isString(value.lastPlayed) &&
        Number.isFinite(Date.parse(value.lastPlayed))))
  );
}

function validTask(value: unknown): value is Task {
  return (
    isObject(value) &&
    isString(value.id, 100) &&
    isString(value.name) &&
    isString(value.version) &&
    taskStatuses.includes(value.status as string) &&
    isNumber(value.progress, 0, 100) &&
    isNumber(value.totalMb, 0, Number.MAX_SAFE_INTEGER) &&
    isNumber(value.downloadedMb, 0, value.totalMb as number) &&
    isNumber(value.speedMbps, 0, 100000) &&
    (value.error === undefined || isString(value.error))
  );
}

export function validateSettings(value: unknown): asserts value is Settings {
  if (
    !isObject(value) ||
    !["dark", "light", "system"].includes(value.theme as string) ||
    !isNumber(value.memoryMb, 512, 65536) ||
    !Number.isInteger(value.memoryMb) ||
    !isString(value.javaPath) ||
    !isString(value.gameDirectory) ||
    !value.gameDirectory.trim() ||
    !["auto", "official", "bmclapi"].includes(value.downloadSource as string) ||
    !["guarded", "auto", "64", "128"].includes(value.concurrency as string) ||
    typeof value.reduceMotion !== "boolean" ||
    !["minimize", "exit"].includes(value.closeBehavior as string)
  ) {
    throw new GatewayError(
      "VALIDATION",
      "设置格式不正确。内存应为 512–65536 MB，游戏目录不能为空。",
    );
  }
  if (
    value.advanced !== undefined &&
    (!isObject(value.advanced) ||
      typeof value.advanced.autoMemory !== "boolean" ||
      !isString(value.advanced.jvmArguments, 2048) ||
      !isNumber(value.advanced.downloadLimitMbps, 0, 10000) ||
      !isString(value.advanced.proxyUrl))
  ) {
    throw new GatewayError(
      "VALIDATION",
      "高级设置格式不正确。下载限速应为 0–10000 MB/s。",
    );
  }
  if (
    value.biome !== undefined &&
    !["forest", "cherry", "desert", "snow", "nether", "end"].includes(
      value.biome as string,
    )
  ) {
    throw new GatewayError("VALIDATION", "请选择有效的生物群系主题。");
  }
}

function validSkinServer(value: unknown): value is string {
  if (
    !isString(value) ||
    !value.trim() ||
    /[\u0000-\u0020\u007f]/.test(value.trim())
  )
    return false;
  try {
    const url = new URL(value.trim());
    return (
      url.protocol === "https:" &&
      !!url.hostname &&
      !url.username &&
      !url.password
    );
  } catch {
    return false;
  }
}

function validAccount(value: unknown): value is Account {
  return (
    isObject(value) &&
    isName(value.name) &&
    ["offline", "microsoft", "littleskin"].includes(value.type as string) &&
    (value.type !== "offline" ||
      /^[A-Za-z0-9_]{3,16}$/.test(value.name.trim())) &&
    (value.type !== "littleskin" || validSkinServer(value.serverUrl)) &&
    (value.skin === undefined || validPlayerSkin(value.skin))
  );
}

function normalizeAccount(profile: Account): Account {
  return {
    name: profile.name.trim(),
    type: profile.type,
    ...(profile.type === "littleskin"
      ? { serverUrl: profile.serverUrl!.trim() }
      : {}),
    ...(profile.skin ? { skin: { ...profile.skin } } : {}),
  };
}

function accountKey(profile: Account) {
  return JSON.stringify([
    profile.type,
    profile.name,
    profile.type === "littleskin" ? profile.serverUrl : "",
  ]);
}

function initialState(): PreviewState {
  return {
    schema: 1,
    instances: clone(INITIAL_INSTANCES),
    tasks: clone(INITIAL_TASKS),
    settings: clone(DEFAULT_SETTINGS),
    account: { ...INITIAL_ACCOUNT },
    accounts: [{ ...INITIAL_ACCOUNT }],
  };
}

function readState(storage?: PreviewStorage): PreviewState {
  if (!storage) return initialState();
  let saved: unknown;
  try {
    const raw = storage.getItem(PREVIEW_STORAGE_KEY);
    if (!raw) return initialState();
    saved = JSON.parse(raw);
    if (
      !isObject(saved) ||
      saved.schema !== 1 ||
      !Array.isArray(saved.instances) ||
      !Array.isArray(saved.tasks) ||
      !saved.instances.every(validInstance) ||
      !saved.tasks.every(validTask) ||
      !validAccount(saved.account) ||
      (saved.accounts !== undefined &&
        (!Array.isArray(saved.accounts) ||
          !saved.accounts.every(validAccount))) ||
      new Set(saved.instances.map((item) => item.id)).size !==
        saved.instances.length ||
      new Set(saved.tasks.map((item) => item.id)).size !== saved.tasks.length
    )
      return initialState();
    validateSettings(saved.settings);
    const restored = saved as unknown as PreviewState;
    restored.settings.biome ??= "forest";
    const current = normalizeAccount(restored.account);
    restored.accounts = [
      ...new Map(
        (restored.accounts ?? [current]).map((profile) => {
          const clean = normalizeAccount(profile);
          return [accountKey(clean), clean];
        }),
      ).values(),
    ];
    if (
      !restored.accounts.some(
        (profile) => accountKey(profile) === accountKey(current),
      )
    ) {
      restored.accounts.push(current);
    }
    restored.account = restored.accounts.find(
      (profile) => accountKey(profile) === accountKey(current),
    )!;
    return restored;
  } catch {
    // Stale or damaged preview data never prevents the shell from opening.
    return initialState();
  }
}

function browserStorage(): PreviewStorage | undefined {
  if (typeof window === "undefined") return undefined;
  // Access can throw when a WebView policy disables local storage. Keep read-only UI usable;
  // writes still report the policy failure through this deferred facade.
  return {
    getItem: (key) => window.localStorage.getItem(key),
    setItem: (key, value) => window.localStorage.setItem(key, value),
  };
}

export function createPreviewGateway(
  storage: PreviewStorage | undefined = browserStorage(),
): LauncherGateway {
  let state = readState(storage);
  const commit = (next: PreviewState) => {
    try {
      storage?.setItem(PREVIEW_STORAGE_KEY, JSON.stringify(next));
    } catch {
      throw new GatewayError(
        "PERSISTENCE",
        "无法保存更改。本地存储不可用或空间不足，请检查应用存储权限。",
      );
    }
    state = next;
  };
  const findInstance = (id: string) => {
    const instance = state.instances.find((item) => item.id === id);
    if (!instance)
      throw new GatewayError("NOT_FOUND", "这个游戏实例已不存在，请刷新列表。");
    return instance;
  };
  const changeTask = (
    id: string,
    status: Task["status"],
    allowed: Task["status"][],
  ) => {
    const task = state.tasks.find((item) => item.id === id);
    if (!task)
      throw new GatewayError("NOT_FOUND", "这个下载任务已不存在，请刷新列表。");
    if (!allowed.includes(task.status))
      throw new GatewayError("INVALID_STATE", "任务状态已变化，请刷新后重试。");
    commit({
      ...state,
      tasks: state.tasks.map((item) =>
        item.id === id ? { ...item, status, speedMbps: 0 } : item,
      ),
    });
  };

  return {
    mode: "preview",
    async listInstances() {
      return clone(state.instances);
    },
    async createInstance(input: NewInstance) {
      const instance: Instance = {
        ...input,
        id:
          globalThis.crypto?.randomUUID?.() ??
          `preview-${Date.now()}-${Math.random().toString(36).slice(2)}`,
        name: input.name.trim(),
        version: input.version.trim(),
        description: input.description?.trim() ?? "",
        memoryMb: input.memoryMb ?? state.settings.memoryMb,
        favorite: false,
        playTimeMinutes: 0,
      };
      if (!validInstance(instance))
        throw new GatewayError(
          "VALIDATION",
          "请填写有效的实例名称、游戏版本和内存配置。",
        );
      commit({ ...state, instances: [...state.instances, instance] });
      return clone(instance);
    },
    async updateInstance(id, patch) {
      const previous = findInstance(id);
      const instance = { ...previous, ...patch, id };
      if (!validInstance(instance))
        throw new GatewayError(
          "VALIDATION",
          "实例配置格式不正确，请检查输入。",
        );
      commit({
        ...state,
        instances: state.instances.map((item) =>
          item.id === id ? instance : item,
        ),
      });
      return clone(instance);
    },
    async deleteInstance(id) {
      findInstance(id);
      commit({
        ...state,
        instances: state.instances.filter((item) => item.id !== id),
      });
    },
    async listTasks() {
      return clone(state.tasks);
    },
    async pauseTask(id) {
      changeTask(id, "paused", ["queued", "downloading"]);
    },
    // In preview, resume queues the snapshot; it never invents file transfers or progress.
    async resumeTask(id) {
      changeTask(id, "queued", ["paused", "failed"]);
    },
    async cancelTask(id) {
      changeTask(id, "cancelled", [
        "queued",
        "downloading",
        "paused",
        "failed",
      ]);
    },
    async listResources() {
      return clone(PREVIEW_RESOURCES);
    },
    async getSettings() {
      return clone(state.settings);
    },
    async saveSettings(settings) {
      validateSettings(settings);
      const next = { ...clone(settings), biome: settings.biome ?? "forest" };
      commit({ ...state, settings: next });
      return clone(next);
    },
    async getAccount() {
      return clone(state.account);
    },
    async listAccounts() {
      return clone(state.accounts);
    },
    async saveAccount(account) {
      const offline = account.type === "offline";
      if (
        account.type === "littleskin" &&
        !validSkinServer(account.serverUrl)
      ) {
        throw new GatewayError(
          "VALIDATION",
          "皮肤站地址需使用 HTTPS，且不能包含账号或密码。",
        );
      }
      if (!validAccount(account))
        throw new GatewayError(
          "VALIDATION",
          offline
            ? "离线玩家名称需为 3–16 位英文字母、数字或下划线。"
            : "请输入 1–48 个字符的玩家名称。",
        );
      const existing = state.accounts.find(
        (profile) => accountKey(profile) === accountKey(account),
      );
      const next = normalizeAccount({
        ...account,
        ...(!account.skin && existing?.skin ? { skin: existing.skin } : {}),
      });
      const key = accountKey(next);
      const accounts = state.accounts.some(
        (profile) => accountKey(profile) === key,
      )
        ? state.accounts.map((profile) =>
            accountKey(profile) === key ? next : profile,
          )
        : [...state.accounts, next];
      commit({ ...state, account: next, accounts });
      return clone(next);
    },
    async updateAccountSkin(profile, skin) {
      const key = accountKey(profile);
      const previous = state.accounts.find((item) => accountKey(item) === key);
      if (!previous)
        throw new GatewayError("NOT_FOUND", "这个账号已不存在，请刷新后重试。");
      if (skin !== null && !validPlayerSkin(skin))
        throw new GatewayError(
          "VALIDATION",
          "皮肤资料无效，请使用本地 PNG 皮肤。",
        );
      const next = { ...previous };
      if (skin === null) delete next.skin;
      else next.skin = clone(skin);
      commit({
        ...state,
        accounts: state.accounts.map((item) =>
          accountKey(item) === key ? next : item,
        ),
        account: accountKey(state.account) === key ? next : state.account,
      });
    },
    async removeAccount(profile) {
      if (!validAccount(profile))
        throw new GatewayError("VALIDATION", "账号资料格式不正确。");
      const key = accountKey(normalizeAccount(profile));
      if (!state.accounts.some((account) => accountKey(account) === key)) {
        throw new GatewayError(
          "NOT_FOUND",
          "这个演示账号已不存在，请刷新账号列表。",
        );
      }
      if (state.accounts.length === 1) {
        throw new GatewayError(
          "LAST_ACCOUNT",
          "至少保留一个玩家账号，请先添加其他账号。",
        );
      }
      const accounts = state.accounts.filter(
        (account) => accountKey(account) !== key,
      );
      const account =
        accountKey(state.account) === key ? accounts[0] : state.account;
      commit({ ...state, accounts, account });
    },
    async launchInstance(id) {
      findInstance(id);
      // This exercises the UI flow only: no process, launch plan, session or play time is fabricated.
    },
    async installResource(id) {
      const resource = PREVIEW_RESOURCES.find((item) => item.id === id);
      if (!resource)
        throw new GatewayError("NOT_FOUND", "资源已不存在，请刷新列表。");
      if (
        state.tasks.some(
          (task) =>
            task.id === `resource-${id}` &&
            !["completed", "cancelled", "failed"].includes(task.status),
        )
      ) {
        throw new GatewayError(
          "ALREADY_QUEUED",
          "这个资源已在模拟下载队列中。",
        );
      }
      const task: Task = {
        id: `resource-${id}`,
        name: resource.name,
        version: resource.version,
        status: "queued",
        progress: 0,
        downloadedMb: 0,
        totalMb: 0,
        speedMbps: 0,
      };
      commit({
        ...state,
        tasks: [...state.tasks.filter((item) => item.id !== task.id), task],
      });
    },
    async runOperation(operation, input) {
      const instanceId =
        typeof input.instanceId === "string"
          ? input.instanceId
          : typeof input.id === "string"
            ? input.id
            : undefined;
      const requireInstance = () => {
        if (!instanceId)
          throw new GatewayError("VALIDATION", "请先选择游戏实例。");
        return findInstance(instanceId);
      };
      const requireText = (key: string, label: string) => {
        if (!isString(input[key], 4096) || !input[key].trim())
          throw new GatewayError("VALIDATION", `请填写${label}。`);
        return input[key].trim();
      };
      switch (operation) {
        case "clone_instance": {
          const original = requireInstance();
          const copied = {
            ...clone(original),
            id: crypto.randomUUID(),
            name: `${original.name.slice(0, 43)} · 副本`,
            favorite: false,
            lastPlayed: undefined,
            playTimeMinutes: 0,
          };
          commit({ ...state, instances: [...state.instances, copied] });
          return {
            message: "模拟复制完成，已创建实例配置副本，未复制游戏文件。",
          };
        }
        case "import_instance":
          requireText("path", "待导入文件路径");
          return { message: "模拟导入检查完成，未读取或导入实际文件。" };
        case "export_instance":
          requireInstance();
          return { message: "模拟导出检查完成，未生成实际文件。" };
        case "repair_instance":
          requireInstance();
          return { message: "模拟完整性检查完成，未校验或修改游戏文件。" };
        case "manage_content":
          requireInstance();
          return { message: "模拟内容管理操作完成，未修改游戏内容。" };
        case "create_backup":
          requireInstance();
          return { message: "模拟备份流程完成，未生成实际备份。" };
        case "restore_backup":
          requireText("path", "备份路径");
          return { message: "模拟还原流程完成，未覆盖游戏文件。" };
        case "list_backups":
          return { message: "模拟备份示例列表已载入，未读取本机文件。" };
        case "list_trash":
          return { message: "模拟回收站示例列表已载入，未读取本机文件。" };
        case "restore_trash":
          requireText("id", "回收项目");
          return { message: "模拟恢复流程完成，未修改实际文件。" };
        case "open_folder":
          return { message: "模拟打开文件夹完成，未调用系统文件管理器。" };
        case "list_java":
          return { message: "模拟运行环境示例已载入，未读取本机环境。" };
        case "scan_java":
          return {
            message: "模拟扫描完成，已载入演示环境，未扫描本机 Java 环境。",
          };
        case "add_java":
          requireText("path", "Java 路径");
          return { message: "模拟 Java 添加检查完成，未检测实际可执行文件。" };
        case "install_java":
          if (![8, 16, 17, 21, 25].includes(Number(input.major)))
            throw new GatewayError("VALIDATION", "请选择有效的 Java 版本。");
          return {
            message: `模拟 Java ${Number(input.major)} 下载流程完成，未下载实际文件。`,
          };
        case "list_logs":
          return { message: "模拟日志示例列表已载入，未读取本机文件。" };
        case "diagnose":
          if (!instanceId) requireText("logText", "待分析日志");
          else findInstance(instanceId);
          return {
            message: "模拟诊断流程完成。此结果仅演示交互，未执行真实日志诊断。",
          };
        case "sign_in":
          return {
            message: "模拟账号流程完成，未认证在线身份或保存登录令牌。",
          };
        case "check_updates":
          return { message: "模拟更新检查完成，未访问更新服务。" };
        default:
          throw new GatewayError("UNKNOWN_MOCK_ACTION", "未知的前端模拟操作。");
      }
    },
  };
}

// Frontend mock composition only. Real integration waits for the separately reviewed v1 contract.
export const gateway: LauncherGateway = createPreviewGateway();

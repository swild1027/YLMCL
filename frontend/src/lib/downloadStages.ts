import type { JobStatusSnapshot } from "./tauriGateway";

export interface DownloadStage {
  id: string;
  label: string;
  state: "done" | "active" | "paused" | "queued" | "incomplete";
  completed?: number;
  total?: number;
  unit?: "files" | "steps" | "bytes" | "components";
}

export const downloadFileRoles: Record<string, string> = {
  client: "游戏本体",
  library: "运行库",
  native: "本机运行库",
  asset_index: "资源索引",
  asset_object: "游戏资源（音效、语言与纹理）",
  logging: "日志配置",
};

export function formatProgressPercent(completed: number, total: number) {
  const percent = Math.floor((completed / total) * 1000) / 10;
  return completed > 0 && percent === 0 ? "<0.1%" : `${percent}%`;
}

export function installStages(snapshot: JobStatusSnapshot): DownloadStage[] {
  const activity = snapshot.activity;
  if (!activity) return [];
  const phase = activity.phase;
  const running = snapshot.state === "running";
  const committed = snapshot.state === "committed";
  const reached = new Set(activity.reached_phases);
  const planned = reached.has("staging");
  const assembling = reached.has("extracting_natives");
  const committing = reached.has("committing");
  const make = (
    id: string,
    label: string,
    done: boolean,
    active: boolean,
  ): DownloadStage => ({
    id,
    label,
    state: done
      ? "done"
      : !running
        ? "incomplete"
        : active
          ? "active"
          : "queued",
  });
  const prepareDone =
    reached.has("installing_loader") ||
    reached.has("recovering") ||
    reached.has("retrying");
  const stages = [
    make("prepare", "读取版本与加载器信息", prepareDone, phase === "preparing"),
  ];
  if (reached.has("installing_loader")) {
    stages.push({
      ...make(
        "loader",
        "安装 Forge / NeoForge 加载器",
        reached.has("recovering") || reached.has("retrying"),
        phase === "installing_loader",
      ),
      completed: activity.loader_progress?.completed,
      total: activity.loader_progress?.total,
      unit: "steps",
    });
  }
  stages.push(
    make(
      "plan",
      "读取资源索引、核对下载清单",
      planned,
      !planned &&
        [
          "retrying",
          "recovering",
          "planning",
          "resolving_sidecars",
          "transaction_open",
          "downloading",
          "hydrating_assets",
        ].includes(phase),
    ),
  );
  if (activity.file_groups.length) {
    for (const group of activity.file_groups) {
      stages.push({
        ...make(
          group.role,
          downloadFileRoles[group.role] ?? group.role,
          group.completed === group.total,
          group.in_progress > 0,
        ),
        completed: group.completed,
        total: group.total,
        unit: "files",
      });
    }
  } else {
    stages.push(make("files", "下载与校验游戏文件", false, false));
  }
  stages.push(
    make(
      "assemble",
      "解压运行库与生成启动配置",
      committing || committed,
      assembling && !committing,
    ),
    make("commit", "提交安装并更新实例", committed, committing),
  );
  return stages;
}

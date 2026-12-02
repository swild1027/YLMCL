import type { Mode, Scope } from "./contract";
export function backupSize(n: unknown) {
  if (typeof n !== "number" || !Number.isFinite(n) || n < 0) return "未知";
  let value = n;
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return (
    (unit
      ? value.toLocaleString("zh-CN", { maximumFractionDigits: 2 })
      : value) +
    " " +
    units[unit]
  );
}
export function pointAssets(scope?: Scope | null) {
  if (!scope) return ["这个旧点未记录资产范围，不能据此确认宝可梦或余额。"];
  const lines = [];
  const database: Record<string, string> = {
    mongodb: "MongoDB",
    mysql: "MySQL",
    postgresql: "PostgreSQL",
    sqlite: "SQLite",
  };
  if (scope.cobblemon === "nbt" || scope.cobblemon === "json")
    lines.push(
      "宝可梦队伍和盒子 · 随世界恢复（" + scope.cobblemon.toUpperCase() + "）",
    );
  else if (scope.cobblemon !== "none")
    lines.push(
      scope.cobblemon === "mongodb"
        ? "宝可梦队伍和盒子 · MongoDB 不随世界回退"
        : "宝可梦队伍和盒子 · 未核实存储，不能保证同步恢复",
    );
  if (scope.beconomy === "localJson")
    lines.push("玩家余额 · 本地 JSON 账本随世界恢复");
  else if (scope.beconomy !== "none")
    lines.push(
      database[scope.beconomy]
        ? "玩家余额 · " + database[scope.beconomy] + " 账本不随世界回退"
        : "玩家余额 · 未核实存储，不能保证同步恢复",
    );
  return lines;
}
export function assetChange(saved?: Scope | null, current?: Scope | null) {
  if (!current) return "当前存储设置未读到";
  const lines = [];
  if ((saved?.cobblemon ?? "none") !== current.cobblemon)
    lines.push("宝可梦存储设置已与取点时不同");
  if ((saved?.beconomy ?? "none") !== current.beconomy)
    lines.push("余额存储设置已与取点时不同");
  return lines.join("；");
}

export function presentStorage(scope?: Scope | null) {
  if (!scope) return "未核对";
  const labels: Record<string, string> = {
    none: "未检测到设置",
    unknown: "未核实",
    nbt: "本地 NBT",
    json: "本地 JSON",
    localJson: "本地 JSON",
    sqlite: "SQLite",
    mysql: "MySQL",
    mongodb: "MongoDB",
    postgresql: "PostgreSQL",
  };
  return (
    "宝可梦 " +
    (labels[scope.cobblemon] || "未核实") +
    " / 余额 " +
    (labels[scope.beconomy] || "未核实")
  );
}

export function pointModeHint(mode: Mode, stopped: boolean) {
  if (mode.pending)
    return mode.pending.sealed
      ? "上次的世界已固定。继续保存只处理那份副本。"
      : "还未确认世界已固定。继续检查原请求，不会另取一个点。";
  if (!mode.supported)
    return "当前启动入口已改变，不会向其他版本加载取点组件。";
  if (mode.active) return "无需停服；固定存档时游戏可能短暂停顿。";
  if (mode.problem)
    return "本次运行未确认安全保存能力，仍可停服取点：" + mode.problem;
  if (mode.slowProbe)
    return "服务器已启动，但还未确认安全取点边界。仍保留停服路线；收到有效回执后会自动更新。";
  if (mode.probing)
    return "正在与游戏线程核对保存接口和世界范围。收到回执前不会在线读取存档。";
  if (!mode.enabled)
    return stopped
      ? mode.platform + " · 可在下次开服时验证在线保存能力。"
      : "正常停服后可启用，不会替你重启。";
  if (!mode.installed)
    return "组件缺失或与内置版本不同。停服后可补装；不会覆盖已有的不同文件。";
  if (mode.state === "starting") return "正在等待服务器就绪，无需重复启动。";
  return stopped
    ? "下次从工作台启动 " + mode.platform + " 时自动验证，无需安装玩家端组件。"
    : "本次运行未启用组件，请停服核对启动入口。";
}

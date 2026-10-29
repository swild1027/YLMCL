import type { Account } from "./types";
import { skinManagementTarget } from "./skins";
import { isDesktop } from "../window";

export async function openSkinWebsite(account: Account) {
  const target = skinManagementTarget(account);
  if (target.kind !== "website") throw new Error("此玩家使用本地皮肤目录。");
  if (isDesktop()) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(target.url);
  } else {
    const opened = window.open(target.url, "_blank", "noopener,noreferrer");
    if (opened) opened.opener = null;
  }
}

export async function openOfflineSkinFolder(account: Account): Promise<string> {
  const target = skinManagementTarget(account);
  if (target.kind !== "folder") throw new Error("此账号在提供方网站管理皮肤。");
  if (!isDesktop())
    throw new Error(
      "浏览器预览不能打开系统文件夹，可在下方直接导入 PNG；原生窗口会打开此玩家的专属皮肤目录。",
    );
  const [{ dataDir, join }, { mkdir }, { openPath }] = await Promise.all([
    import("@tauri-apps/api/path"),
    import("@tauri-apps/plugin-fs"),
    import("@tauri-apps/plugin-opener"),
  ]);
  const directory = await join(
    await dataDir(),
    "YLMCL-rust",
    "skins",
    "offline",
    target.player,
  );
  await mkdir(directory, { recursive: true });
  await openPath(directory);
  return directory;
}

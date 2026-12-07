import { describeWindow, describeMemory } from "../lib/launchDefaults";
import { useState, useRef, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Archive,
  AudioLines,
  Bell,
  FolderOpen,
  ListFilter,
  PackageOpen,
  RotateCcw,
} from "lucide-react";
import {
  getWorkspace,
  initialWorkspace,
  setWorkspace,
  useWorkspace,
  httpsAddress,
} from "../lib/personalWorkspace";
import {
  readLaunchWindowPreference,
  saveLaunchWindowPreference,
} from "../lib/launchWindowPreference";
import {
  biomeOptions,
  type LauncherAppearance,
} from "../lib/launcherAppearance";
import {
  exportPrefs,
  paths,
  portable,
  previewPrefs,
  restore,
  type Locations,
} from "../lib/preferenceTransfer";
import { checkNotices, type NewsItem } from "../lib/workbenchFeeds";
import { exportMedia } from "../lib/mediaTransfer";
import { getErrorMessage } from "../lib/gateway";
import WorkbenchGroup from "./WorkbenchGroup";
import Dialog from "./Dialog";
import "./workbench.css";

function useAction() {
  const [notice, set] = useState(""),
    [busy, pending] = useState(false);
  const lock = useRef(false);
  async function run(fn: () => Promise<string | void>) {
    if (lock.current) return;
    lock.current = true;
    pending(true);
    set("");
    try {
      set((await fn()) || "");
    } catch (e) {
      set(getErrorMessage(e));
    } finally {
      lock.current = false;
      pending(false);
    }
  }
  return { notice, busy, run };
}
export function LibraryPreferences() {
  const p = useWorkspace();
  const [example, setExample] = useState("sodium-0.5.11.jar");
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setError("");
    if (p.naming === "original") {
      setExample("sodium-0.5.11.jar");
      return;
    }
    invoke<string>("resource_install_name", {
      original: "sodium-0.5.11.jar",
      label: { title: "钠", suffix: p.naming === "suffix" },
      dataPack: false,
    }).then(
      (v) => {
        if (live) setExample(v);
      },
      (e) => {
        if (live) setError(getErrorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [p.naming]);
  return (
    <div className="resource-prefs">
      <div className="workbench-lead">
        <h2>社区资源偏好</h2>
        <p>决定从哪里开始浏览，以及资源在磁盘和列表里各叫什么。</p>
      </div>
      <WorkbenchGroup
        icon={PackageOpen}
        title="资源浏览与文件名"
        value={
          p.catalog === "all"
            ? "全部来源"
            : p.catalog === "modrinth-v2"
              ? "Modrinth"
              : "CurseForge"
        }
        open
      >
        <label className="bench-control">
          默认浏览来源
          <select
            value={p.catalog}
            onChange={(e) =>
              setWorkspace({ catalog: e.target.value as typeof p.catalog })
            }
          >
            <option value="all">全部来源</option>
            <option value="modrinth-v2">Modrinth</option>
            <option value="curseforge-v1">CurseForge</option>
          </select>
        </label>
        <label className="bench-control">
          新下载文件命名
          <select
            value={p.naming}
            onChange={(e) =>
              setWorkspace({ naming: e.target.value as typeof p.naming })
            }
          >
            <option value="original">保留原文件名</option>
            <option value="prefix">项目名在前</option>
            <option value="suffix">项目名在后</option>
          </select>
        </label>
        <div className="file-example">
          <Archive size={20} />
          <div>
            <strong>{error || example}</strong>
            <small>
              新安装的 Mod、光影、材质和数据包采用此格式；已有文件不改名。
            </small>
          </div>
        </div>
      </WorkbenchGroup>
      <WorkbenchGroup
        icon={ListFilter}
        title="Mod 列表显示"
        value={p.modTitle === "file" ? "文件名优先" : "名称优先"}
      >
        <label className="bench-control">
          主标题
          <select
            value={p.modTitle}
            onChange={(e) =>
              setWorkspace({ modTitle: e.target.value as typeof p.modTitle })
            }
          >
            <option value="metadata">优先 Mod 声明的名称</option>
            <option value="file">优先磁盘文件名</option>
          </select>
        </label>
        <div className="file-example">
          <AudioLines size={20} />
          <div>
            <strong>
              {p.modTitle === "file" ? "sodium-0.5.11.jar" : "Sodium"}
            </strong>
            <small>
              {p.modTitle === "file" ? "Sodium" : "sodium-0.5.11.jar"} ·
              只改变列表，不改磁盘文件
            </small>
          </div>
        </div>
      </WorkbenchGroup>
    </div>
  );
}

export function Maintenance({
  appearance,
  onAppearance,
  onRestored,
}: {
  appearance: LauncherAppearance;
  onAppearance: (a: LauncherAppearance) => void;
  onRestored?: () => void;
}) {
  const p = useWorkspace(),
    file = useRef<HTMLInputElement>(null);
  const [info, setInfo] = useState<Locations>();
  const [loadErr, setLoadErr] = useState("");
  const [reload, retry] = useState(0);
  const [feed, setFeed] = useState(p.feed);
  const [items, setItems] = useState<NewsItem[]>([]);
  const [preview, setPreview] =
    useState<Awaited<ReturnType<typeof previewPrefs>>>();
  const [reset, askReset] = useState("");
  const work = useAction();
  useEffect(() => {
    let live = true;
    paths().then(
      (x) => {
        if (live) {
          setInfo(x);
          setLoadErr("");
        }
      },
      (e) => {
        if (live) setLoadErr(getErrorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [reload]);
  const groups = [
    "外观与首页",
    "音乐、窗口与导航",
    "社区资源",
    "通知订阅",
    "游戏默认值",
    "下载与隔离",
  ] as const;
  async function resetGroup() {
    const base = initialWorkspace;
    if (reset === groups[0]) {
      setWorkspace({
        picture: "",
        rotate: false,
        x: 50,
        y: 60,
        dim: 24,
        blur: 0,
        fit: "cover",
        layout: base.layout,
        homeMode: "preset",
        homeUrl: "",
      });
      onAppearance({ theme: "dark", biome: "forest", reduceMotion: false });
    }
    if (reset === groups[1]) {
      setWorkspace({
        volume: 45,
        autoplay: false,
        shuffle: false,
        pauseInGame: true,
        hidden: [],
        title: "",
        titleImage: "",
        titleAlign: "start",
      });
      window.dispatchEvent(
        new CustomEvent("workbench-music", { detail: "pause" }),
      );
      saveLaunchWindowPreference("close_when_ready");
    }
    if (reset === groups[2])
      setWorkspace({
        catalog: base.catalog,
        naming: base.naming,
        modTitle: base.modTitle,
      });
    if (reset === groups[3]) {
      setWorkspace({
        feed: "",
        releases: false,
        snapshots: false,
        updates: false,
        announcements: "off",
      });
      setFeed("");
      setItems([]);
    }
    if (reset === groups[4]) {
      const expected = await invoke("get_launch_defaults");
      await invoke("save_launch_defaults", { expected, defaults: {} });
    }
    if (reset === groups[5]) {
      const old = await portable();
      await restore(
        {
          ...old,
          isolation: "off",
          transfers: {
            sources: {
              file_downloads: "official_first",
              version_list: "official_first",
            },
            download: { concurrency: "guarded", speed_limit: "unlimited" },
          },
        },
        old,
      );
    }
    onRestored?.();
    askReset("");
    retry((x) => x + 1);
    return "已恢复本组默认，不删除游戏、世界或素材。";
  }
  async function apply() {
    if (!preview) return;
    const old = getWorkspace(),
      win = readLaunchWindowPreference();
    try {
      setWorkspace(preview.workspace);
      onAppearance(preview.appearance);
      saveLaunchWindowPreference(preview.windowPolicy);
      await restore(preview.next, preview.current);
    } catch (e) {
      setWorkspace(old);
      onAppearance(appearance);
      saveLaunchWindowPreference(win);
      throw e;
    }
    setPreview(undefined);
    setFeed(preview.workspace.feed);
    onRestored?.();
    retry((x) => x + 1);
    return "偏好已导入。账号、密钥、实例例外和启动前命令未更改。";
  }
  const feedback = work.notice && (
    <p className="bench-feedback" role="status">
      {work.notice}
    </p>
  );
  return (
    <div className="bench-maintenance">
      <header className="workbench-lead">
        <h2>通知与维护</h2>
        <p>
          YLMCL 桌面版{info ? " · " + info.version : ""}
          。查看更新消息、迁移偏好或找到本机数据。
        </p>
      </header>
      {loadErr && (
        <p role="alert">
          {loadErr}{" "}
          <button className="text-button" onClick={() => retry((x) => x + 1)}>
            重新读取
          </button>
        </p>
      )}
      <WorkbenchGroup
        icon={Bell}
        title="更新与公告"
        value={
          p.releases || p.snapshots || p.updates || p.announcements !== "off"
            ? "已选择订阅"
            : "未订阅"
        }
        open
      >
        <div className="bench-actions">
          {(
            [
              ["releases", "Minecraft 正式版"],
              ["snapshots", "Minecraft 快照"],
              ["updates", "启动器新版"],
            ] as const
          ).map(([k, l]) => (
            <label key={k}>
              <input
                type="checkbox"
                checked={p[k]}
                onChange={(e) => setWorkspace({ [k]: e.target.checked })}
              />{" "}
              {l}
            </label>
          ))}
        </div>
        <label className="bench-control">
          启动器公告
          <select
            value={p.announcements}
            onChange={(e) =>
              setWorkspace({
                announcements: e.target.value as typeof p.announcements,
              })
            }
          >
            <option value="off">不提醒</option>
            <option value="important">仅重要公告</option>
            <option value="all">全部公告</option>
          </select>
        </label>
        <label className="bench-control">
          发行者通知源
          <input
            value={feed}
            placeholder="https://…/notices.json"
            onChange={(e) => setFeed(e.target.value)}
          />
        </label>
        <small>
          此候选版未绑定官方发布源。可填发行者提供的 HTTPS JSON
          清单，只检查版本与公告，不自动安装程序。
        </small>
        <div className="bench-actions">
          <button
            className="button"
            disabled={work.busy || feed === p.feed}
            onClick={() =>
              void work.run(async () => {
                setWorkspace({ feed: httpsAddress(feed) });
                return "通知源已保存。";
              })
            }
          >
            保存通知源
          </button>
          <button
            className="text-button"
            onClick={() =>
              void work.run(async () => {
                await navigator.clipboard.writeText(
                  JSON.stringify(
                    {
                      format: "ylmcl-notices/1",
                      version: info?.version ?? "0.2.0-beta.1",
                      announcements: [
                        {
                          id: "welcome",
                          title: "示例公告",
                          text: "发行者说明",
                          important: false,
                        },
                      ],
                    },
                    null,
                    2,
                  ),
                );
                return "已复制通知源 JSON 示例。";
              })
            }
          >
            复制清单格式
          </button>
          <button
            className="button"
            disabled={work.busy}
            onClick={() =>
              void work.run(async () => {
                const r = await checkNotices(false);
                setItems(r.items);
                return (
                  r.errors.join("；") ||
                  (r.items.length
                    ? "检查完成 · " + new Date().toLocaleTimeString()
                    : !p.feed && (p.updates || p.announcements !== "off")
                      ? "未配置发行者通知源。"
                      : "没有可显示的订阅项目。")
                );
              })
            }
          >
            检查已选订阅
          </button>
        </div>
        {items.map((n) => (
          <div className="news-line" key={n.kind + n.id}>
            <b>{n.title}</b>
            <p>{n.detail}</p>
          </div>
        ))}
      </WorkbenchGroup>
      <WorkbenchGroup
        icon={FolderOpen}
        title="本机目录与日志"
        value={info?.version}
      >
        {info &&
          (
            [
              ["data", "启动器数据", info.data],
              ["instances", "实例库", info.instances],
              ["cache", "下载缓存", info.cache],
              ["target", "独立安装位置", info.target ?? "由安装目标决定"],
              ["logs", "启动器日志", info.logs],
            ] as const
          ).map(([k, l, v]) => (
            <div key={k} className="bench-path">
              <div>
                <b>{l}</b>
                <small>{v}</small>
              </div>
              <button
                className="text-button"
                disabled={k === "target" && !info.target}
                onClick={() =>
                  void work.run(async () => {
                    await invoke("open_workspace_folder", { kind: k });
                  })
                }
              >
                打开
              </button>
            </div>
          ))}
        <button
          className="button"
          disabled={!info}
          onClick={() =>
            void work.run(async () => {
              await navigator.clipboard.writeText(
                "YLMCL " +
                  info?.version +
                  " · 桌面版\n主题：" +
                  appearance.biome +
                  " / " +
                  appearance.theme +
                  "\n社区来源：" +
                  p.catalog,
              );
              return "已复制不含个人路径和账号的版本信息。";
            })
          }
        >
          复制诊断信息
        </button>
      </WorkbenchGroup>
      <WorkbenchGroup icon={Archive} title="迁移设置" value="JSON 备份">
        <p>
          包含外观、主页布局、通知开关、下载偏好和可迁移的游戏默认值。不会导出账号、密钥、订阅地址、Java
          路径、自定义参数、启动命令或媒体文件。
        </p>
        <div className="bench-actions">
          <button
            className="button"
            disabled={work.busy}
            onClick={() =>
              void work.run(async () =>
                (await exportPrefs(appearance))
                  ? "已导出设置。"
                  : "已取消导出。",
              )
            }
          >
            导出设置
          </button>
          <button
            className="button"
            disabled={work.busy}
            onClick={() => file.current?.click()}
          >
            导入并预览
          </button>
        </div>
        <input
          ref={file}
          hidden
          type="file"
          accept=".json,application/json"
          onChange={(e) => {
            const f = e.target.files?.[0];
            e.target.value = "";
            if (f)
              void work.run(async () => {
                setPreview(await previewPrefs(f));
              });
          }}
        />
      </WorkbenchGroup>
      <WorkbenchGroup icon={PackageOpen} title="迁入新版的媒体">
        <p>
          把首页图片、取景和背景音乐存成一个迁移包。在新版的「设置 →
          通知与维护」里打开它；旧版素材不受影响。
        </p>
        <button
          className="button"
          disabled={work.busy}
          onClick={() =>
            void work.run(async () => {
              await exportMedia(getWorkspace());
              return "已发起下载。下载完成后，用新版打开媒体迁移包。";
            })
          }
        >
          导出媒体迁移包
        </button>
      </WorkbenchGroup>
      <WorkbenchGroup
        icon={RotateCcw}
        title="分组恢复默认"
        value="保留实例与素材"
      >
        <div className="bench-actions">
          {groups.map((g) => (
            <button className="button" key={g} onClick={() => askReset(g)}>
              {g}
            </button>
          ))}
        </div>
      </WorkbenchGroup>
      {!preview && !reset && feedback}
      {preview && (
        <Dialog
          title="预览设置迁移"
          busy={work.busy}
          onClose={() => setPreview(undefined)}
        >
          <div className="dialog-body form-stack">
            <h3>将应用到本机启动器</h3>
            <dl className="migration-list">
              <div>
                <dt>外观</dt>
                <dd>
                  {
                    biomeOptions.find(
                      ([key]) => key === preview.appearance.biome,
                    )?.[1]
                  }{" "}
                  ·{" "}
                  {
                    { dark: "深色", light: "浅色", system: "跟随系统" }[
                      preview.appearance.theme
                    ]
                  }
                </dd>
              </div>
              <div>
                <dt>素材引用</dt>
                <dd>
                  {preview.workspace.pictures.length} 张背景 ·{" "}
                  {preview.workspace.tracks.length} 首音乐
                </dd>
              </div>
              <div>
                <dt>默认内存</dt>
                <dd>
                  {describeMemory(preview.current.memory)} →{" "}
                  {describeMemory(preview.next.memory)}
                </dd>
              </div>
              <div>
                <dt>游戏窗口</dt>
                <dd>
                  {describeWindow(preview.current.window)} →{" "}
                  {describeWindow(preview.next.window)}
                </dd>
              </div>
              <div>
                <dt>下载文件来源</dt>
                <dd>
                  {
                    {
                      official_first: "官方优先",
                      mirror_first: "镜像优先",
                      official_only: "仅官方",
                    }[preview.next.transfers.sources.file_downloads]
                  }
                </dd>
              </div>
            </dl>
            <small>
              只应用启动器偏好，不移动已有实例。订阅地址沿用本机记录。
            </small>
            {preview.notes.map((n) => (
              <p key={n} className="migration-note">
                {n}
              </p>
            ))}
            {feedback}
          </div>
          <footer className="dialog-footer">
            <button
              className="button"
              disabled={work.busy}
              onClick={(e) => e.currentTarget.closest("dialog")?.requestClose()}
            >
              取消
            </button>
            <button
              className="button button-primary"
              disabled={work.busy}
              onClick={() => void work.run(apply)}
            >
              应用这份偏好
            </button>
          </footer>
        </Dialog>
      )}
      {reset && (
        <Dialog
          title={"恢复「" + reset + "」"}
          busy={work.busy}
          onClose={() => askReset("")}
        >
          <div className="dialog-body">
            <p>只还原此组启动器配置。不会删除实例、世界、图片或音乐。</p>
            {feedback}
          </div>
          <footer className="dialog-footer">
            <button
              className="button"
              disabled={work.busy}
              onClick={(e) => e.currentTarget.closest("dialog")?.requestClose()}
            >
              取消
            </button>
            <button
              className="button button-primary"
              disabled={work.busy}
              onClick={() => void work.run(resetGroup)}
            >
              恢复本组默认
            </button>
          </footer>
        </Dialog>
      )}
    </div>
  );
}

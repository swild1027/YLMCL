import "./mod-workshop.css";
import {InstanceRibbon} from "./HomeLandscape";
import JavaPathField from "./JavaPathField";
import { lazy, Suspense, useEffect, useState } from "react";
import {
  ChevronLeft,
  Box,
  ChevronDown,
  Heart,
  Users,
  Camera,
  PencilLine,
  SlidersHorizontal,
  FolderOpen,
  Package,
  Puzzle,
  Wrench,
} from "lucide-react";
import Dialog from "./Dialog";
import NativeVersionOverrides from "./NativeVersionOverrides";
import NativeVersionExport from "./NativeVersionExport";
const MaterialOrigin = lazy(() => import("./MaterialOrigin"));
const PackUpdate = lazy(() => import("./PackUpdate"));
const PackRepair = lazy(() => import("./PackRepair"));
const PlayChecklist = lazy(() => import("./PlayChecklist"));
const NativeVersionMods = lazy(() => import("./NativeVersionMods"));
const InstanceMoments = lazy(() => import("./InstanceMoments"));
import PlayerNote from "./PlayerNote";
import NativeRuntime from "./NativeRuntime";
import {
  VersionCover,
  VersionArtwork,
  versionSubtitle,
} from "../pages/NativeVersionLibrary";
import { describeInstanceSource } from "../lib/instanceDisplay";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import {
  nativeInstances,
  type InstanceSummary,
} from "../lib/nativeInstancesGateway";
import {
  nativeVersions,
  type VersionCoverSource,
  type VersionOverrides,
} from "../lib/nativeVersionsGateway";
import { getErrorMessage } from "../lib/gateway";

const tabs = [
  { id: "overview", label: "概览", icon: Box },
  { id: "settings", label: "设置", icon: Wrench },
  { id: "mods", label: "Mod 管理", icon: Puzzle },
  { id: "export", label: "导出", icon: Package },
] as const;
export type VersionTab = (typeof tabs)[number]["id"];

// Keep unsaved edits scoped to this game while navigating inside the launcher.
const pendingEdits = new Map<string, VersionOverrides>();

export default function NativeInstanceEditor({
  instance,
  tab,
  onTabChange,
  commandRepair,
  fromDiagnostics,
  onRepairSaved,
  backLabel,
  onBackToLibrary,
  onOpenJob,
  onBrowseMods,
  onDelete,
  onGlobalSettings,
  onViewDiagnostics,
  onChanged,
}: {
  instance: InstanceSummary;
  tab: VersionTab;
  onTabChange: (tab: VersionTab) => void;
  commandRepair:boolean;
  fromDiagnostics:boolean;
  onRepairSaved: () => void;
  backLabel: string;
  onBackToLibrary: () => void;
  onOpenJob: (id: string) => void;
  onBrowseMods: (id: string) => void;
  onDelete: () => void;
  onGlobalSettings: () => void;
  onViewDiagnostics: (attempt?: string) => void;
  onChanged: () => Promise<void>;
}) {
  const external = instance.source.id === "local-version";
  const loader = instance.components.find((part) => part.id !== "game");
  const [saved, setSaved] = useState<VersionOverrides>();
  const [changes, setChanges] = useState<VersionOverrides>(() => pendingEdits.get(instance.id) ?? {});
  useEffect(() => {
    if (Object.keys(changes).length) pendingEdits.set(instance.id, changes);
    else pendingEdits.delete(instance.id);
  }, [changes, instance.id]);
  const draft = saved && { ...saved, ...changes };
  const [cover, setCover] = useState<VersionCoverSource>();
  const [moments, setMoments] = useState(false);
  const [checklist, setChecklist] = useState(false);
  const [repair, setRepair] = useState(false);
  const [update, setUpdate] = useState(false);
  const [origin, setOrigin] = useState(false);
  const [editing, setEditing] = useState<"display_name" | "description">();
  const [editingNote, setEditingNote] = useState(false);
  const [editedValue, setEditedValue] = useState("");
  const [coverRevision, setCoverRevision] = useState(0);
  const [settingsRevision, retrySettings] = useState(0);
  const [settingsError, setSettingsError] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  useEffect(() => {
    let active = true;
    void nativeVersions.getSettings(instance.id).then(
      (result) => {
        if (active) {
          setSaved(result.settings);
          setSettingsError("");
        }
      },
      (cause) => {
        if (active) setSettingsError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [instance.id, settingsRevision]);
  useEffect(() => {
    let active = true;
    void nativeVersions.cover(instance.id).then(
      (result) => {
        if (active) setCover(result);
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [instance.id, coverRevision]);

  async function perform(action: () => Promise<void>, success = "") {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
      if (success) setNotice(success);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  function edit<K extends keyof VersionOverrides>(
    key: K,
    value: VersionOverrides[K],
  ) {
    setChanges((current) => ({ ...current, [key]: value }));
    setNotice("");
  }
  async function save(patch: VersionOverrides) {
    const settings = { ...saved, ...patch };
    const result = await nativeVersions.setSettings(instance.id, {
      ...settings,
      window_title: settings.window_title?.trim() || undefined,
      custom_info: settings.custom_info?.trim() || undefined,
      java: settings.java?.kind === "path"
        ? (settings.java.path.trim() ? { kind: "path", path: settings.java.path.trim() } : undefined)
        : settings.java,
      auto_join_server: settings.auto_join_server?.trim() || undefined,
      pre_launch_command: settings.pre_launch_command?.trim() || undefined,
      game_arguments: settings.game_arguments?.filter((value) => value.trim()),
      jvm_arguments: settings.jvm_arguments?.filter((value) => value.trim()),
    });
    setSaved(result.settings);
    setChanges((current) =>
      Object.fromEntries(
        Object.entries(current).filter(([key]) => !Object.hasOwn(patch, key)),
      ),
    );
    await onChanged();
  }

  const label = editing === "description" ? "修改版本描述" : "修改版本名";
  return (
    <section className="version-editor" aria-label="版本设置">
      <div className="version-editor-heading page-enter">
        <button
          type="button"
          className="version-editor-back"
          onClick={onBackToLibrary}
        >
          <ChevronLeft size={16} /> {backLabel}
        </button>
        <header className="version-summary" data-mod-scene data-overview={tab === "overview" || undefined}>
          <InstanceRibbon/>
          {cover ? (
            <VersionArtwork
              key={coverRevision}
              packName={instance.name}
              game={instance.components.find(p => p.id === "game" || p.id === "minecraft")?.version}
              cover={cover}
              instanceId={instance.id}
              loaderId={loader?.id}
            />
          ) : (
            <VersionCover instance={instance} />
          )}
          <div className="version-summary-copy">
            <h1>{draft?.display_name ?? instance.name}</h1>
            <p>{versionSubtitle(instance)}</p>
            {draft?.description && <p>{draft.description}</p>}
          </div>
          {tab === "overview" && instance.installed && (
            <div className="version-summary-actions">

              <NativeRuntime
                instance={instance}
                compact
                instanceLogin={saved ? saved.login ?? "inherit" : settingsError ? "unknown" : "loading"}
                onViewDiagnostics={onViewDiagnostics}
              />
            </div>
          )}
        </header>
      </div>
      {moments && <Suspense fallback={null}><InstanceMoments instance={instance} onClose={() => setMoments(false)} /></Suspense>}
      {origin && <Suspense fallback={<p role="status">正在读取安装记录…</p>}>
        <MaterialOrigin id={instance.id} onClose={() => setOrigin(false)} /></Suspense>}
      {update && <Suspense fallback={<p role="status">正在打开版本来源…</p>}>
        <PackUpdate instance={instance} onJob={onOpenJob} onClose={() => setUpdate(false)} /></Suspense>}
      {repair && <Suspense fallback={<p role="status">正在读取修复材料…</p>}>
        <PackRepair id={instance.id} name={instance.name} onClose={() => setRepair(false)} /></Suspense>}
      {checklist && <Suspense fallback={<p role="status">正在打开清单…</p>}>
        <PlayChecklist id={instance.id} name={instance.name} onClose={() => setChecklist(false)} />
      </Suspense>}
      <div className="version-editor-layout">
        <nav
          className="version-editor-tabs"
          role="tablist"
          aria-label="版本设置栏目"
          onKeyDown={(event) => {
            const index = tabs.findIndex(({ id }) => id === tab);
            const offset = ["ArrowUp", "ArrowLeft"].includes(event.key)
              ? -1
              : 1;
            const next =
              event.key === "Home"
                ? tabs[0]
                : event.key === "End"
                  ? tabs[tabs.length - 1]
                  : [
                        "ArrowUp",
                        "ArrowDown",
                        "ArrowLeft",
                        "ArrowRight",
                      ].includes(event.key)
                    ? tabs[(index + offset + tabs.length) % tabs.length]
                    : undefined;
            if (next && !busy) {
              event.preventDefault();
              event.currentTarget
                .querySelector<HTMLButtonElement>("#version-tab-" + next.id)
                ?.focus();
              setNotice("");
              setError("");
              onTabChange(next.id);
            }
          }}
        >
          {tabs.map(({ id, label, icon: Icon }) => (
            <button
              id={`version-tab-${id}`}
              aria-controls="version-tab-content"
              key={id}
              role="tab"
              aria-selected={tab === id}
              tabIndex={tab === id ? 0 : -1}
              disabled={busy}
              onClick={() => {
                setNotice("");
                setError("");
                onTabChange(id);
              }}
            >
              <Icon size={22} strokeWidth={1.7} /> <span>{label}</span>
            </button>
          ))}
        </nav>
        <div
          className="version-editor-content page-enter"
          id="version-tab-content"
          role="tabpanel"
          aria-labelledby={`version-tab-${tab}`}
          key={tab}
        >
          {error && !editing && (
            <p className="inline-error version-panel" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p
              className="inline-success version-panel version-notice"
              role="status"
            >
              {notice}
            </p>
          )}
          {!draft && (tab === "overview" || tab === "settings") && (
            settingsError ? (
              <div className="inline-error version-panel" role="alert">
                <p>{settingsError}</p>
                <button className="button version-read-retry" onClick={() => {
                  setSettingsError("");
                  retrySettings((value) => value + 1);
                }}>重新读取版本设置</button>
              </div>
            ) : <p role="status">正在读取版本设置…</p>
          )}
          {tab === "overview" && (
            <>
              <section className="instance-workbench" aria-label="这份游戏">
                <button onClick={() => onTabChange("mods")}><Puzzle /><span><strong>管理模组</strong><small>启停、添加与兼容更新</small></span></button>
                {instance.installed && <button onClick={() => setChecklist(true)}><Users /><span><strong>开黑前对个单</strong><small>和朋友核对游戏与模组</small></span></button>}
                <button onClick={() => setMoments(true)}><Camera /><span><strong>游戏时刻</strong><small>记下这份游戏里的故事</small></span></button>
              </section>
              <section className="instance-folders" aria-label="游戏文件夹">
                <h3><FolderOpen size={16} aria-hidden="true" />游戏文件夹</h3>
                <div className="version-actions">
                  {(
                    [
                      ["version", "版本文件夹"],
                      ["saves", "存档文件夹"],
                      ["mods", "Mod 文件夹"],
                    ] as const
                  ).map(([directory, text]) => (
                    <button
                      key={directory}
                      className="button"
                      disabled={busy}
                      onClick={() =>
                        void perform(() =>
                          nativeVersions.openDirectory(instance.id, directory),
                        )
                      }
                    >
                      {text}
                    </button>
                  ))}
                </div>
              </section>
              {draft && <div className="instance-note">
                {draft.play_note && <p className="player-note">{draft.play_note}</p>}
                <button className="text-button" onClick={() => setEditingNote(true)} disabled={busy}>
                  <PencilLine size={15} />{draft.play_note ? "编辑便签" : "写张便签"}
                </button>
              </div>}
              {draft && (
                <details className="instance-fold">
                  <summary><SlidersHorizontal size={16} />个性化</summary>
                  <div className="version-fields">
                  <label className="version-field">
                    <span>图标</span>
                    <select
                      aria-describedby="version-cover-help"
                      disabled={busy || cover?.kind === "broken"}
                      value={cover?.kind === "custom_image" ? "custom" : "auto"}
                      onChange={(event) => {
                        const custom = event.target.value === "custom";
                        void perform(async () => {
                          const path = custom
                            ? await nativeVersions.chooseCover()
                            : null;
                          if (custom && !path) return;
                          await nativeVersions.setCover(instance.id, path);
                          setCoverRevision((value) => value + 1);
                          await onChanged();
                        });
                      }}
                    >
                      <option value="auto">自动</option>
                      <option value="custom">自选封面图片…</option>
                    </select>
                  </label>
                  <p id="version-cover-help" className="secondary-intro">自选图片优先，只改变这份游戏在启动器里的封面。支持 PNG、JPEG、WebP、GIF；切回「自动」即可恢复。</p>
                  {cover?.kind === "custom_image" && (
                    <button
                      className="button version-change-cover"
                      disabled={busy}
                      onClick={() =>
                        void perform(async () => {
                          const path = await nativeVersions.chooseCover();
                          if (!path) return;
                          await nativeVersions.setCover(instance.id, path);
                          setCoverRevision((value) => value + 1);
                          await onChanged();
                        })
                      }
                    >
                      更换图片
                    </button>
                  )}
                  <label className="version-field">
                    <span>分类</span>
                    <select
                      value={draft.category ?? ""}
                      disabled={busy || cover?.kind === "broken"}
                      onChange={(event) =>
                        void perform(
                          () =>
                            save({
                              category: (event.target.value ||
                                undefined) as VersionOverrides["category"],
                            }),
                          "分类已保存。",
                        )
                      }
                    >
                      <option value="">自动</option>
                      <option value="mod_capable">可安装 Mod</option>
                      <option value="vanilla">原版</option>
                    </select>
                  </label>
                  <div className="version-actions">
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => {
                        setEditing("display_name");
                        setEditedValue(draft.display_name ?? instance.name);
                        setError("");
                      }}
                    >
                      修改版本名
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => {
                        setEditing("description");
                        setEditedValue(draft.description ?? "");
                        setError("");
                      }}
                    >
                      修改版本描述
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      aria-pressed={draft.favorite === true}
                      onClick={() =>
                        void perform(() =>
                          save({ favorite: !draft.favorite || undefined }),
                        )
                      }
                    >
                      <Heart size={16} />{" "}
                      {draft.favorite ? "取消收藏" : "加入收藏"}
                    </button>
                  </div>
                  </div>
                </details>
              )}
              <details className="instance-fold">
                <summary><Wrench size={16} />修复与高级管理</summary>
                <div className="version-actions">
                  <button className="button" onClick={() => setOrigin(true)}>查看文件来历</button>
                  {instance.source.kind === "local" && <>
                    <button className="button" onClick={() => setRepair(true)}>核对修复材料</button>
                    <button className="button" onClick={() => setUpdate(true)}>版本来源与更新</button>
                  </>}
                  <button
                    className="button"
                    disabled={busy || !instance.installed}
                    onClick={() =>
                      void perform(async () => {
                        const path = await nativeVersions.chooseLaunchScript();
                        if (path) {
                          const result =
                            await nativeVersions.exportLaunchScript(
                              instance.id,
                              path,
                            );
                          setNotice("已导出启动脚本 " + result.target_path);
                        }
                      })
                    }
                  >
                    导出启动脚本
                  </button>
                  <button
                    className="button"
                    disabled={busy}
                    onClick={() =>
                      void perform(async () =>
                        onOpenJob(
                          (await nativeInstanceStore.install(instance.id))
                            .job_id,
                        ),
                      )
                    }
                  >
                    {external || instance.installed ? "补全文件" : "继续安装"}
                  </button>
                  <button
                    className="button version-danger"
                    disabled={busy}
                    onClick={onDelete}
                  >
                    删除版本
                  </button>
                </div>
              </details>
            </>
          )}
          {(tab === "overview" || tab === "settings") && draft && (
            <NativeVersionOverrides
              instanceId={instance.id}
              gameVersion={
                instance.components.find((part) => part.id === "game")?.version
              }
              instanceMemory={instance.memory_mb}
              draft={draft}
              edit={edit}
              busy={busy}
              onGlobalSettings={onGlobalSettings}
              dirty={Object.keys(changes).some(key => tab === "overview" ? key === "custom_info" : key !== "custom_info")}
              onDiscard={() => setChanges(current => Object.fromEntries(Object.entries(current).filter(([key]) => tab === "overview" ? key !== "custom_info" : key === "custom_info")))}
              overview={tab === "overview"}
              commandRepair={commandRepair}
              saveLabel={fromDiagnostics && tab==="settings" ? "保存并返回诊断" : undefined}
              onSave={() =>
                void perform(
                  async () => {
                    await save(
                      tab === "overview"
                        ? { custom_info: draft.custom_info }
                        : Object.fromEntries(
                            Object.entries(changes).filter(
                              ([key]) => key !== "custom_info",
                            ),
                          ),
                    );
                    if(fromDiagnostics && tab==="settings")onRepairSaved();
                  },
                  "已保存。",
                )
              }
            />
          )}
          {tab === "settings" && !external && (
            <ManagedInstallation instance={instance} onOpenJob={onOpenJob} />
          )}
          {tab === "mods" && (
            <Suspense fallback={<p role="status">正在读取本地 Mod…</p>}><NativeVersionMods
              instanceId={instance.id}
              onBrowseMods={onBrowseMods}
              external={external}
            /></Suspense>
          )}
          {tab === "export" && <NativeVersionExport instanceId={instance.id} />}
          {(tab === "overview" || tab === "settings") && !draft && !error && (
            <p role="status">正在读取版本设置…</p>
          )}
        </div>
      </div>
      {editingNote && draft && <PlayerNote id={instance.id} previous={draft.play_note} onClose={() => setEditingNote(false)}
        onSave={(settings) => { setSaved(settings); void onChanged(); }} />}
      {editing && draft && (
        <Dialog
          title={label}

          onClose={() => {
            setEditing(undefined);
            setError("");
          }}
        >
          <form
            className="dialog-body form-stack"
            onSubmit={(event) => {
              event.preventDefault();
              const value = editedValue.trim() || undefined;
              void perform(async () => {
                await save({ [editing]: value });
                setEditing(undefined);
              }, "已保存。");
            }}
          >
            <label className="field">
              {editing === "display_name" ? "显示名称" : "版本描述"}
              {editing === "display_name" ? (
                <input
                  autoFocus
                  value={editedValue}
                  maxLength={128}
                  onChange={(event) => setEditedValue(event.target.value)}
                />
              ) : (
                <textarea
                  autoFocus
                  value={editedValue}
                  maxLength={1024}
                  onChange={(event) => setEditedValue(event.target.value)}
                />
              )}
            </label>
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
            <button className="button button-primary" disabled={busy}>
              保存
            </button>
          </form>
        </Dialog>
      )}
    </section>
  );
}

function ManagedInstallation({
  instance,
  onOpenJob,
}: {
  instance: InstanceSummary;
  onOpenJob: (id: string) => void;
}) {
  const component = instance.components.find((part) => part.id !== "game");
  const [loader, setLoader] = useState(component?.id ?? "");
  const [version, setVersion] = useState(component?.version ?? "");
  const [player, setPlayer] = useState(instance.identity.name);
  const [java, setJava] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [sha, setSha] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  async function run(action: () => Promise<void>, success = "") {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
      setNotice(success);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <details
      className="version-panel version-advanced"
      onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}
    >
      <summary>
        组件与安装 <ChevronDown size={16} />
      </summary>
      <form
        className="version-fields"
        onSubmit={(event) => {
          event.preventDefault();
          void run(async () => {
            if (player.trim() !== instance.identity.name) {
              await nativeInstances.update({
                instance_id: instance.id,
                player_name: player.trim(),
              });
            }
            if (
              loader !== (component?.id ?? "") ||
              version !== (component?.version ?? "")
            ) {
              await nativeInstanceStore.setLoader(
                instance.id,
                loader ? { id: loader.trim(), version: version.trim() } : null,
              );
            } else {
              await nativeInstanceStore.refresh();
            }
          }, "组件设置已保存。");
        }}
      >
        <p className="version-help">
          {describeInstanceSource(instance.source)}
        </p>
        <label className="version-field">
          <span>离线玩家名称</span>
          <input
            required
            value={player}
            onChange={(event) => setPlayer(event.target.value)}
          />
        </label>
        <label className="version-field">
          <span>加载器</span>
          <select
            value={loader}
            onChange={(event) => setLoader(event.target.value)}
          >
            <option value="">原版</option>
            {Array.from(
              new Set([
                "fabric",
                "forge",
                "neoforge",
                ...(component ? [component.id] : []),
              ]),
            ).map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </select>
        </label>
        <label className="version-field">
          <span>加载器版本</span>
          <input
            value={version}
            required={!!loader.trim()}
            disabled={!loader.trim()}
            onChange={(event) => setVersion(event.target.value)}
          />
        </label>
        <div className="version-actions">
          <button className="button" disabled={busy}>
            保存组件设置
          </button>
        </div>
      </form>
      <div className="version-fields">
        {advancedOpen && (
          <JavaPathField
            purpose="installer"
            label="安装器 Java（可选）"
            value={java}
            onChange={setJava}
            choose={nativeVersions.chooseJava}
            placeholder="按安装要求选择 Java"
            disabled={busy}
            inline
          />
        )}
        <label className="version-field">
          <span>安装器 SHA-1（可选）</span>
          <input value={sha} onChange={(event) => setSha(event.target.value)} />
        </label>
        <div className="version-actions">
          <button
            className="button"
            disabled={busy}
            onClick={() =>
              void run(async () =>
                onOpenJob(
                  (
                    await nativeInstanceStore.install(instance.id, {
                      installer_java: java.trim() || undefined,
                      installer_sha1: sha.trim() || undefined,
                    })
                  ).job_id,
                ),
              )
            }
          >
            补全或安装组件
          </button>
        </div>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {notice && (
          <p className="inline-success" role="status">
            {notice}
          </p>
        )}
      </div>
    </details>
  );
}

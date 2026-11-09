import {
  readLauncherAppearance,
  saveLauncherAppearance,
  type LauncherAppearance,
} from "./lib/launcherAppearance";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  ArrowDownToLine,
  ArrowLeft,
  ArrowRight,
  Box,
  ChevronDown,
  Command,
  Coffee,
  Download,
  Home as HomeIcon,
  Maximize2,
  Minus,
  Search,
  Settings as SettingsIcon,
  Terminal,
  X,
} from "lucide-react";
import { useLauncher } from "./lib/store";
import type { Instance } from "./lib/types";
import Home from "./pages/Home";
import Dialog from "./components/Dialog";
import ErrorBoundary from "./components/ErrorBoundary";
import PlayerModel from "./components/PlayerModel";
import NativePlayer from "./components/NativePlayer";
const NativePlayerPreview = lazy(
  () => import("./components/NativePlayerPreview"),
);
import type { AppearanceTarget } from "./lib/nativeAppearanceGateway";
import { useNativeModpackDrop } from "./lib/nativeModpackDrop";
import {
  installPhase,
  useNativeInstallActivity,
} from "./lib/nativeInstallActivity";
import { useNativeTransferActivity } from "./lib/nativeTransferActivity";
import type { VersionTab } from "./components/NativeInstanceEditor";
import { parseDownloadHash } from "./lib/downloadCenter";
import "./components/account-native.css";
import { interceptClose, isDesktop, windowAction } from "./window";

const Instances = lazy(() => import("./pages/Instances"));
const Downloads = lazy(() => import("./pages/Downloads"));
const DownloadCenter = lazy(() => import("./pages/DownloadCenter"));
const Settings = lazy(() => import("./pages/Settings"));
const Runtime = lazy(() => import("./pages/Runtime"));
const Tools = lazy(() => import("./pages/Tools"));
const NativeConnection = lazy(() => import("./components/NativeConnection"));
const NativeWorkspace = lazy(() => import("./components/NativeWorkspace"));
const InstanceDialog = lazy(() => import("./components/InstanceDialog"));
const CreateDialog = lazy(() => import("./components/CreateDialog"));
const AccountDialog = lazy(() => import("./components/AccountDialog"));
const NativeAccountDialog = lazy(
  () => import("./components/NativeAccountDialog"),
);
const LaunchDialog = lazy(() => import("./components/LaunchDialog"));
const PlayerPreviewDialog = lazy(
  () => import("./components/PlayerPreviewDialog"),
);

const routes = [
  { id: "home", label: "开始游戏", icon: HomeIcon },
  { id: "instances", label: "游戏实例", icon: Box },
  { id: "download", label: "下载中心", icon: Download },
  { id: "java", label: "Java 环境", icon: Coffee },
  { id: "tools", label: "运行与诊断", icon: Terminal },
  { id: "settings", label: "设置", icon: SettingsIcon },
];
function getRoute(hash: string) {
  const r = hash.slice(1).split("?")[0];
  if (r === "resources" || r === "downloads") return "download";
  return routes.some((item) => item.id === r) ? r : "home";
}
function getSelectedId() {
  try {
    return localStorage.getItem("ylmcl:selected") ?? "";
  } catch {
    return "";
  }
}
function PageSkeleton() {
  return (
    <div className="page-skeleton" aria-label="正在加载页面" role="status">
      <div className="skeleton skeleton-title" />
      <div className="skeleton skeleton-line" />
      <div className="skeleton skeleton-panel" />
      <div className="skeleton skeleton-panel short" />
    </div>
  );
}

export default function App() {
  const { account, settings, tasks, instances, error, refresh, mode } =
    useLauncher();
  const [nativeAppearance, setNativeAppearance] = useState(
    readLauncherAppearance,
  );
  const appearance = mode === "native" ? nativeAppearance : settings;
  function applyAppearance(value: LauncherAppearance) {
    saveLauncherAppearance(value);
    setNativeAppearance(value);
  }
  const [hash, setHash] = useState(() => location.hash);
  const route = getRoute(hash);
  const versionPage = mode === "native" && route === "instances";
  const versionParams = new URLSearchParams(hash.split("?")[1]);
  const versionId = versionPage ? (versionParams.get("version") ?? "") : "";
  const requestedTab = versionParams.get("tab");
  const versionTab: VersionTab =
    requestedTab === "settings" ||
    requestedTab === "mods" ||
    requestedTab === "export"
      ? requestedTab
      : "overview";
  const [centerLocation, setCenterLocation] = useState(() =>
    parseDownloadHash(location.hash),
  );
  const [centerVisited, setCenterVisited] = useState(
    () => getRoute(location.hash) === "download",
  );
  const [nativeJobId, setNativeJobId] = useState("");
  const installJob = useNativeInstallActivity(nativeJobId);
  const transfer = useNativeTransferActivity();
  const [playerTarget, setPlayerTarget] = useState<AppearanceTarget | null>(
    null,
  );
  const [selectedId, setSelectedId] = useState(getSelectedId);
  const [dialog, setDialog] = useState<
    "create" | "import" | "account" | "command" | "player" | null
  >(null);
  const [managed, setManaged] = useState<Instance | null>(null);
  const [launch, setLaunch] = useState<Instance | null>(null);
  const [toast, setToast] = useState("");
  const [command, setCommand] = useState("");
  const mainRef = useRef<HTMLElement>(null);
  const libraryScroll = useRef(0);
  const showLibrary = versionPage && !versionId;
  const toastTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const notify = useCallback((message: string) => {
    setToast(message);
    if (toastTimer.current) clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(""), 4200);
  }, []);
  useEffect(
    () => () => {
      if (toastTimer.current) clearTimeout(toastTimer.current);
    },
    [],
  );
  useEffect(() => {
    if (mode !== "native") return;
    void import("./lib/nativeVersionsGateway")
      .then(({ startNativeVersionDiscovery }) => startNativeVersionDiscovery())
      .catch(() => notify("首次扫描未能启动，可在游戏实例中手动重试。"));
  }, [mode, notify]);
  const navigate = useCallback((r: string) => {
    location.hash = r;
    setDialog(null);
  }, []);
  const editVersion = (id: string, tab: VersionTab = "overview") => {
    navigate(`instances?${new URLSearchParams({ version: id, tab })}`);
    history.replaceState({ versionParent: route }, "");
  };
  const changeVersionTab = (tab: VersionTab) => {
    const next = `#instances?${new URLSearchParams({ version: versionId, tab })}`;
    history.replaceState(history.state, "", next);
    setHash(next);
  };
  const backToLibrary = () => {
    if (history.state?.versionParent === "instances") history.back();
    else navigate("instances");
  };
  const leaveVersionPage = () => {
    if (history.state?.versionParent) history.back();
    else navigate("instances");
  };
  const modpackDrop = useNativeModpackDrop(
    mode === "native",
    () => {
      setDialog(null);
      setToast("");
      navigate("downloads");
    },
    (id) => {
      setNativeJobId(id);
      navigate("downloads");
    },
    notify,
  );
  useEffect(() => {
    const listener = () => {
      const next = getRoute(location.hash);
      setHash(location.hash);
      if (next === "download") {
        setCenterVisited(true);
        setCenterLocation(parseDownloadHash(location.hash));
      }
    };
    window.addEventListener("hashchange", listener);
    return () => window.removeEventListener("hashchange", listener);
  }, []);
  useLayoutEffect(() => {
    mainRef.current?.scrollTo(0, showLibrary ? libraryScroll.current : 0);
    mainRef.current?.focus({ preventScroll: true });
  }, [route, versionId, showLibrary]);
  useLayoutEffect(() => {
    if (versionId) mainRef.current?.scrollTo(0, 0);
  }, [versionId, versionTab]);
  useLayoutEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const apply = () =>
      (document.documentElement.dataset.theme =
        appearance.theme === "system"
          ? media.matches
            ? "dark"
            : "light"
          : appearance.theme);
    apply();
    media.addEventListener("change", apply);
    document.documentElement.dataset.reduceMotion = String(
      appearance.reduceMotion,
    );
    document.documentElement.dataset.biome = appearance.biome ?? "forest";
    return () => media.removeEventListener("change", apply);
  }, [appearance.theme, appearance.reduceMotion, appearance.biome]);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void interceptClose(settings.closeBehavior)
      .then((cleanup) => {
        if (disposed) cleanup();
        else unlisten = cleanup;
      })
      .catch(() => notify("窗口关闭策略未能应用，请重新打开启动器。"));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [settings.closeBehavior, notify]);
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (mode !== "preview") return;
      if (
        (event.ctrlKey || event.metaKey) &&
        event.key.toLowerCase() === "k" &&
        dialog === "command"
      ) {
        event.preventDefault();
        setDialog(null);
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setDialog((d) => (d === "command" ? null : "command"));
      } else if (
        (event.ctrlKey || event.metaKey) &&
        event.key.toLowerCase() === "n"
      ) {
        event.preventDefault();
        navigate("download?category=game");
      } else if ((event.ctrlKey || event.metaKey) && event.key === ",") {
        event.preventDefault();
        navigate("settings");
      } else if (
        event.key === "/" &&
        !["INPUT", "TEXTAREA", "SELECT"].includes(
          (event.target as HTMLElement).tagName,
        ) &&
        !document.querySelector("dialog[open]")
      ) {
        const input = mainRef.current?.querySelector<HTMLInputElement>("input");
        if (input) {
          event.preventDefault();
          input.focus();
        }
      }
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [navigate, dialog, mode]);
  const select = (id: string) => {
    setSelectedId(id);
    try {
      localStorage.setItem("ylmcl:selected", id);
    } catch {
      /* Selection is session-local if storage is unavailable. */
    }
  };
  const activeSelectedId = instances.some((i) => i.id === selectedId)
    ? selectedId
    : (instances[0]?.id ?? "");
  const homeProps = {
    selectedId: activeSelectedId,
    onSelect: select,
    onCreate: () => navigate("download?category=game"),
    onManage: setManaged,
    onLaunch: setLaunch,
    onNavigate: navigate,
  };
  const nativeAction = (action: "minimize" | "maximize" | "close" | "drag") =>
    void windowAction(action, settings.closeBehavior).catch(() =>
      notify("窗口操作未完成，请重试。"),
    );
  return (
    <ErrorBoundary>
      <div className="app-shell">
        <aside className="sidebar">
          <div className="brand">
            <svg width="30" height="32" viewBox="0 0 30 32" aria-hidden="true">
              <path
                d="M2 4h7v8h5v6h3v-6h5V4h7v12h-6v6h-5v9h-8v-9H5v-6H2Z"
                fill="currentColor"
              />
            </svg>
            <div>
              <strong>
                YLMCL<span> RUST</span>
              </strong>
              <small>你的方块世界</small>
            </div>
          </div>
          <div className="workspace-label">
            <span className="status-dot" />
            个人游戏空间
          </div>
          <nav aria-label="主导航">
            <div className="nav-group-label">游玩</div>
            {routes.slice(0, 3).map(({ id, label, icon: Icon }) => (
              <a
                href={`#${id}`}
                key={id}
                aria-label={label}
                className={`nav-item ${route === id ? "active" : ""}`}
                aria-current={route === id ? "page" : undefined}
              >
                <Icon size={18} />
                <span>{label}</span>
                {id === "download" &&
                  tasks.some((t) => t.status === "downloading") && (
                    <span className="nav-badge">
                      {tasks.filter((t) => t.status === "downloading").length}
                    </span>
                  )}
              </a>
            ))}
            <div className="nav-group-label manage-label">管理</div>
            {routes.slice(3, 5).map(({ id, label, icon: Icon }) => (
              <a
                href={`#${id}`}
                key={id}
                aria-label={label}
                className={`nav-item ${route === id ? "active" : ""}`}
                aria-current={route === id ? "page" : undefined}
              >
                <Icon size={18} />
                <span>{label}</span>
              </a>
            ))}
          </nav>
          <div className="sidebar-bottom">
            <a
              href="#settings"
              aria-label="设置"
              className={`nav-item ${route === "settings" ? "active" : ""}`}
              aria-current={route === "settings" ? "page" : undefined}
            >
              <SettingsIcon size={18} />
              <span>设置</span>
              <kbd>Ctrl ,</kbd>
            </a>
            {mode === "preview" && (
              <div className="player-account-zone">
                <PlayerModel
                  account={account}
                  onClick={() => setDialog("player")}
                  reduceMotion={appearance.reduceMotion || dialog !== null}
                />
                <button
                  className="account-manage"
                  aria-label="玩家与账号"
                  onClick={() => setDialog("account")}
                >
                  <span>
                    {account.type === "offline"
                      ? "离线玩家"
                      : account.type === "microsoft"
                        ? "微软演示账号"
                        : "LittleSkin 演示账号"}
                  </span>
                  <span>
                    账号管理 <ChevronDown size={13} />
                  </span>
                </button>
              </div>
            )}
            {mode === "native" && (
              <NativePlayer
                onAccounts={() => setDialog("account")}
                onPlayer={(target) => {
                  setPlayerTarget(target);
                  setDialog("player");
                }}
                reduceMotion={appearance.reduceMotion || dialog !== null}
              />
            )}
          </div>
        </aside>
        <div className="workspace">
          <header className="titlebar">
            {!versionPage && (
              <div className="history-controls">
                <button
                  className="icon-button"
                  aria-label="后退"
                  onClick={() => history.back()}
                >
                  <ArrowLeft size={16} />
                </button>
                <button
                  className="icon-button"
                  aria-label="前进"
                  onClick={() => history.forward()}
                >
                  <ArrowRight size={16} />
                </button>
              </div>
            )}
            <div
              className="titlebar-drag"
              onMouseDown={(e) => {
                if (e.button === 0 && e.detail === 1 && isDesktop())
                  nativeAction("drag");
              }}
              onDoubleClick={() => nativeAction("maximize")}
            >
              {!versionPage && (
                <span className="breadcrumb">
                  个人空间 <span>/</span>{" "}
                  {routes.find((r) => r.id === route)?.label}
                </span>
              )}
            </div>
            <button
              className="command-trigger"
              aria-label="快速前往"
              onClick={() => setDialog("command")}
            >
              <Search size={14} />
              <span>快速前往</span>
              <kbd>Ctrl K</kbd>
            </button>
            {isDesktop() ? (
              <div className="window-controls">
                <button
                  aria-label="最小化窗口"
                  onClick={() => nativeAction("minimize")}
                >
                  <Minus size={14} />
                </button>
                <button
                  aria-label="最大化或还原窗口"
                  onClick={() => nativeAction("maximize")}
                >
                  <Maximize2 size={12} />
                </button>
                <button
                  aria-label="关闭窗口"
                  className="close-window"
                  onClick={() => nativeAction("close")}
                >
                  <X size={15} />
                </button>
              </div>
            ) : (
              <span className="browser-preview">
                {mode === "preview" ? "界面预览" : "JAVA EDITION"}
              </span>
            )}
          </header>
          <main
            className="main-content"
            ref={mainRef}
            tabIndex={-1}
            aria-label={routes.find((r) => r.id === route)?.label}
            onScroll={(event) => {
              if (showLibrary)
                libraryScroll.current = event.currentTarget.scrollTop;
            }}
          >
            {error && mode === "preview" && (
              <div className="error-banner" role="alert">
                <span>{error}</span>
                <button
                  className="text-button"
                  onClick={() => void refresh().catch(() => {})}
                >
                  重试
                </button>
              </div>
            )}
            <Suspense fallback={<PageSkeleton />}>
              {centerVisited && (
                <div className="page-enter" hidden={route !== "download"}>
                  <DownloadCenter
                    category={centerLocation.category}
                    instance={centerLocation.instance}
                    mode={mode}
                    onNavigate={navigate}
                    onOpenJob={(id) => {
                      setNativeJobId(id);
                      navigate("downloads");
                    }}
                  >
                    {mode === "native" ? (
                      <NativeConnection
                        key={nativeJobId}
                        job={installJob}
                        transfer={transfer}
                      />
                    ) : (
                      <Downloads notify={notify} />
                    )}
                  </DownloadCenter>
                </div>
              )}
              {mode === "native" ? (
                <NativeWorkspace
                  route={route}
                  importOpen={dialog === "import"}
                  onImport={() => setDialog("import")}
                  onCloseImport={() => setDialog(null)}
                  appearance={nativeAppearance}
                  onAppearanceChange={applyAppearance}
                  versionId={versionId}
                  versionTab={versionTab}
                  onEditVersion={editVersion}
                  onVersionTab={changeVersionTab}
                  onPlaySelected={() => navigate("home")}
                  onChooseVersion={() => navigate("instances")}
                  onBackToLibrary={backToLibrary}
                  onVersionDeleted={leaveVersionPage}
                  onGlobalSettings={() => navigate("settings")}
                  onDownloadGame={() => navigate("download?category=game")}
                  onBrowseMods={(id) =>
                    navigate(
                      "download?category=mod&instance=" +
                        encodeURIComponent(id),
                    )
                  }
                  onOpenJob={(id) => {
                    setNativeJobId(id);
                    navigate("downloads");
                  }}
                />
              ) : (
                route !== "download" && (
                  <div className="page-enter" key={route}>
                    {route === "home" ? (
                      <Home {...homeProps} />
                    ) : route === "instances" ? (
                      <Instances
                        {...homeProps}
                        onImport={() => setDialog("import")}
                      />
                    ) : route === "java" ? (
                      <Runtime notify={notify} />
                    ) : route === "tools" ? (
                      <Tools notify={notify} />
                    ) : (
                      <Settings notify={notify} />
                    )}
                  </div>
                )
              )}
            </Suspense>
          </main>
          <footer className="statusbar">
            <span>
              <span className="status-dot" />
              {mode === "preview" ? "本地模拟工作区" : "准备好下一次冒险"}
            </span>
            <span>
              <ArrowDownToLine size={12} />
              {mode === "preview"
                ? `${instances.length} 个实例`
                : "Minecraft Java Edition"}
              <span className="status-divider">|</span>
              v0.1.0
            </span>
          </footer>
        </div>
        <Suspense
          fallback={
            <Dialog
              title={
                dialog === "player"
                  ? "玩家外观"
                  : dialog === "account"
                    ? "玩家与账号"
                    : "正在打开"
              }
              wide
              onClose={() => {
                setDialog(null);
                setManaged(null);
                setLaunch(null);
              }}
            >
              <div className="dialog-body" aria-busy="true">
                <PageSkeleton />
              </div>
            </Dialog>
          }
        >
          {mode === "preview" &&
          (dialog === "create" || dialog === "import") ? (
            <CreateDialog
              importing={dialog === "import"}
              onClose={() => setDialog(null)}
              onCreated={select}
              notify={notify}
            />
          ) : dialog === "account" ? (
            mode === "native" ? (
              <NativeAccountDialog
                onClose={() => setDialog(null)}
                notify={notify}
              />
            ) : (
              <AccountDialog onClose={() => setDialog(null)} notify={notify} />
            )
          ) : dialog === "player" ? (
            mode === "native" && playerTarget ? (
              <NativePlayerPreview
                target={playerTarget}
                onClose={() => setDialog(null)}
                onAccounts={() => setDialog("account")}
              />
            ) : (
              <PlayerPreviewDialog
                profile={account}
                onClose={() => setDialog(null)}
                onAccounts={() => setDialog("account")}
              />
            )
          ) : null}
          {managed && (
            <InstanceDialog
              instance={managed}
              onClose={() => setManaged(null)}
              notify={notify}
              onLaunch={setLaunch}
            />
          )}
          {launch && (
            <LaunchDialog instance={launch} onClose={() => setLaunch(null)} />
          )}
        </Suspense>
        {dialog === "command" && (
          <Dialog
            title="快速前往"
            onClose={() => {
              setDialog(null);
              setCommand("");
            }}
          >
            <div className="command-search">
              <Search size={18} />
              <input
                autoFocus
                placeholder="搜索页面或操作…"
                aria-label="搜索页面或操作"
                value={command}
                onChange={(e) => setCommand(e.target.value)}
              />
              <kbd>Esc</kbd>
            </div>
            <div className="command-results">
              {[
                ...routes,
                ...(mode === "preview"
                  ? [{ id: "create", label: "下载游戏", icon: Box }]
                  : []),
                { id: "account", label: "切换玩家账号", icon: Command },
              ]
                .filter(
                  (r) =>
                    r.label.includes(command) ||
                    r.id.includes(command.toLowerCase()),
                )
                .map(({ id, label, icon: Icon }) => (
                  <button
                    key={id}
                    onClick={() => {
                      if (id === "create") navigate("download?category=game");
                      else if (id === "account") setDialog(id);
                      else navigate(id);
                      setCommand("");
                    }}
                  >
                    <Icon size={17} />
                    {label}
                    <ArrowRight size={14} />
                  </button>
                ))}
            </div>
            <div className="command-footer">
              Tab 切换选项 · Enter 打开 · Esc 关闭
            </div>
          </Dialog>
        )}
        {modpackDrop.dragging && (
          <div className="native-drop-overlay" role="status" aria-live="polite">
            <strong>松开以导入整合包</strong>
            <span>
              支持 .mrpack、整合包 .zip 和分发清单 .json；松开后直接安装。
            </span>
          </div>
        )}
        {mode === "native" &&
          (transfer ||
            modpackDrop.busy ||
            (nativeJobId &&
              (!installJob.snapshot ||
                installJob.snapshot.state === "running"))) &&
          !(route === "download" && centerLocation.category === "tasks") && (
            <button
              type="button"
              className="native-download-float page-enter"
              aria-label="查看下载任务"
              onClick={() => navigate("downloads")}
            >
              <Download size={19} aria-hidden="true" />
              <span>
                <strong>
                  {transfer?.title ??
                    installJob.snapshot?.activity?.title ??
                    "下载任务"}
                </strong>
                <small>
                  {transfer?.message ??
                    (installJob.error
                      ? "查看任务状态"
                      : installPhase(installJob.snapshot))}
                </small>
              </span>
            </button>
          )}
        <div
          className={`toast ${toast ? "toast-visible" : ""}`}
          role="status"
          aria-live="polite"
        >
          {toast}
          <button
            className="icon-button"
            aria-label="关闭通知"
            onClick={() => setToast("")}
          >
            <X size={14} />
          </button>
        </div>
      </div>
    </ErrorBoundary>
  );
}

import {
  readLauncherAppearance,
  saveLauncherAppearance,
  type LauncherAppearance,
} from "./lib/launcherAppearance";
import {
  lazy,
  Suspense,
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { refreshTaskObservation } from "./lib/nativeTransferActivity";
import {
  ArrowDownToLine,
  ArrowLeft,
  ArrowRight,
  Box,
  ChevronDown,
  Coffee,
  Download,
  Ellipsis,
  Gamepad2,
  Maximize2,
  Minus,
  PackagePlus,
  Search,
  Settings as SettingsIcon,
  Terminal,
  UserRound,
  X,
} from "lucide-react";
import { useLauncher } from "./lib/store";
import WorkspaceNav, { ExtensionsButton } from "./components/WorkspaceNav";
import { useExtensions } from "./lib/useExtensions";
import type { Instance } from "./lib/types";
const Home = lazy(() => import("./pages/Home"));
import Dialog from "./components/Dialog";
import {
  NativeDownloadIndicator,
  NativeInstallProvider,
} from "./components/NativeDownloadActivity";
import PlayerModel from "./components/PlayerModel";
import NativePlayer from "./components/NativePlayer";
import type { LauncherCommand } from "./components/QuickNavigate";
const QuickNavigate = lazy(() => import("./components/QuickNavigate"));
const NativePlayerPreview = lazy(
  () => import("./components/NativePlayerPreview"),
);
import type { AppearanceTarget } from "./lib/nativeAppearanceGateway";
import { useNativeModpackDrop } from "./lib/nativeModpackDrop";
import "./components/workbench.css";
import "./components/player-journey.css";
import { diagnosticsHash } from "./lib/playerJourney";
import {useAssetUrl} from "./lib/mediaLibrary";
import {useWorkspace} from "./lib/personalWorkspace";
import type { VersionTab } from "./components/NativeInstanceEditor";
import { downloadTaskHash, parseDownloadHash } from "./lib/downloadCenter";
import "./components/account-native.css";
import { interceptClose, isDesktop, windowAction } from "./window";

const Instances = lazy(() => import("./pages/Instances"));
const Downloads = lazy(() => import("./pages/Downloads"));
const DownloadCenter = lazy(() => import("./pages/DownloadCenter"));
const Settings = lazy(() => import("./pages/Settings"));
const ServerConsoleHost = lazy(() => import("./components/ServerConsoleHost"));
const ExtensionDrawer = lazy(() => import("./components/ExtensionDrawer"));
const Runtime = lazy(() => import("./pages/Runtime"));
const Tools = lazy(() => import("./pages/Tools"));
const NativeConnection = lazy(() => import("./components/NativeConnection"));
const WorkbenchRuntime = lazy(()=>import("./components/WorkbenchRuntime"));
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
  { id: "home", label: "开始游戏", icon: Gamepad2 },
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
    useLauncher("account", "settings", "tasks", "instances", "error", "refresh", "mode");
  const [nativeAppearance, setNativeAppearance] = useState(
    readLauncherAppearance,
  );
  const appearance = mode === "native" ? nativeAppearance : settings;
  function applyAppearance(value: LauncherAppearance) {
    saveLauncherAppearance(value);
    setNativeAppearance(value);
  }
  const [hash, setHash] = useState(() => location.hash);
  const nativeMode = mode === "native";
  const workbench=useWorkspace();const titleArt=useAssetUrl(nativeMode?workbench.titleImage:"");const [showAll,revealAll]=useState(false);
  const shown=(id:string)=>!nativeMode||showAll||!workbench.hidden.includes(id);

  const extensions = useExtensions(nativeMode);
  const [extensionOpen, setExtensionOpen] = useState(false);
  const suiteInstalled = extensions.installedExtensions.includes("server-suite");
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

  const [playerTarget, setPlayerTarget] = useState<AppearanceTarget | null>(
    null,
  );
  const [selectedId, setSelectedId] = useState(getSelectedId);
  const [dialog, setDialog] = useState<
    "create" | "import" | "account" | "command" | "player" | null
  >(null);
  const [droppedPack, setDroppedPack] = useState("");
  const [submittingPack, setSubmittingPack] = useState(false);
  function openImport() { setDroppedPack(""); setDialog("import"); }
  const [managed, setManaged] = useState<Instance | null>(null);
  const [launch, setLaunch] = useState<Instance | null>(null);
  const [toast, setToast] = useState<{ message: string; taskId?: string } | null>(null);
  const mainRef = useRef<HTMLElement>(null);
  const libraryScroll = useRef(0);
  const homeReturn = useRef<{ scroll: number; instanceId: string } | null>(null);
  const fromHome = !!versionId && history.state?.versionParent === "home";
  const showLibrary = versionPage && !versionId;
  const toastTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const notify = useCallback((message: string, taskId?: string) => {
    setToast({ message, taskId });
    if (toastTimer.current) clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(null), 4200);
  }, []);
  useEffect(()=>{
    if(!nativeMode)return;
    const reveal=(event:KeyboardEvent)=>{
      if(event.key!=="F12" || event.repeat || !workbench.hidden.length)return;
      event.preventDefault();revealAll(!showAll);
      notify(showAll?"已恢复你的导航偏好。":"已临时显示全部入口，再按 F12 恢复。");
    };
    window.addEventListener("keydown",reveal);return()=>window.removeEventListener("keydown",reveal);
  },[nativeMode,workbench.hidden.length,showAll,notify]);
  useEffect(
    () => () => {
      if (toastTimer.current) clearTimeout(toastTimer.current);
    },
    [],
  );
  const navigate = useCallback((r: string) => {
    location.hash = r;
    setDialog(null);
  }, []);
  const editVersion = (id: string, tab: VersionTab = "overview", attempt?: string,command?:import("./lib/playerJourney").CommandScope) => {
    if(route==="tools"){
      // Freeze even an implicit default target before leaving the selected failure.
      history.replaceState(history.state,"","#"+diagnosticsHash(id,attempt??versionParams.get("attempt")??undefined));
    }
    if (route === "home" && tab === "mods") {
      homeReturn.current = { scroll: mainRef.current?.scrollTop ?? 0, instanceId: id };
    }
    if(command==="global" && route==="tools")navigate("settings?section=defaults");
    else navigate(`instances?${new URLSearchParams({ version: id, tab })}`);
    history.replaceState({ versionParent: route, commandRepair: !!command, repairAttempt: route === "tools" ? (attempt ?? versionParams.get("attempt")) : null, repairInstance: id }, "");
  };
  const changeVersionTab = (tab: VersionTab) => {
    const params = new URLSearchParams(versionParams);
    params.set("tab", tab);
    const next = "#instances?" + params;
    history.replaceState(history.state, "", next);
    setHash(next);
  };
  const backToLibrary = () => {
    const sourceTask=versionParams.get("fromTask");
    if(sourceTask)navigate(downloadTaskHash(sourceTask));
    else if (fromHome || ["tools","java","instances","download"].includes(history.state?.versionParent)) history.back();
    else navigate("instances");
  };
  const leaveVersionPage = () => {
    if (history.state?.versionParent) history.back();
    else navigate("instances");
  };
  useEffect(() => {
    const failed = (event: Event) =>
      notify((event as CustomEvent<string>).detail);
    window.addEventListener("native-download-error", failed);
    return () => window.removeEventListener("native-download-error", failed);
  }, [notify]);
  const modpackDrop = useNativeModpackDrop(
    mode === "native" && hash !== "#server-console" && hash !== "#server-suite",
    (path) => { setDroppedPack(path); setDialog("import"); },
    notify,
  );
  useEffect(() => {
    const listener = () => {
      const hash = location.hash;
      // Keep the previous workspace painted while the destination module loads.
      startTransition(() => {
        setHash(hash);
        if (getRoute(hash) === "download") {
          setCenterVisited(true);
          setCenterLocation(parseDownloadHash(hash));
        }
      });
    };
    window.addEventListener("hashchange", listener);
    return () => window.removeEventListener("hashchange", listener);
  }, []);
  useLayoutEffect(() => {
    const resume = route === "home" ? homeReturn.current : null;
    if (!fromHome) homeReturn.current = null;
    if (route !== "download") {
      mainRef.current?.scrollTo(0, showLibrary ? libraryScroll.current : resume?.scroll ?? 0);
    }
    const launch = resume && mainRef.current?.querySelector<HTMLButtonElement>(
      `[data-launch-instance="${CSS.escape(resume.instanceId)}"] [data-action="launch"]:not(:disabled)`,
    );
    (launch || mainRef.current)?.focus({ preventScroll: true });
  }, [route, versionId, showLibrary, fromHome]);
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
      if (location.hash === "#server-console" || location.hash === "#server-suite" || event.isComposing || event.altKey) return;
      const modifier = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      if (modifier && key === "k" && dialog === "command") {
        event.preventDefault();
        setDialog(null);
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      if (modifier && key === "k") {
        event.preventDefault();
        setDialog("command");
      } else if (modifier && key === "n") {
        event.preventDefault();
        navigate("download?category=game");
      } else if (modifier && key === ",") {
        event.preventDefault();
        navigate("settings");
      } else if (
        !modifier && key === "/" &&
        !(event.target as HTMLElement)?.closest(
          "input, textarea, select, [contenteditable]",
        )
      ) {
        const inputs = mainRef.current?.querySelectorAll<HTMLInputElement>(
          "input[data-page-search]:not(:disabled), input[type=search]:not(:disabled)",
        );
        const input = inputs && [...inputs].find((field) => field.getClientRects().length);
        if (input) {
          event.preventDefault();
          input.focus();
        }
      }
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [navigate, dialog]);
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
    onImport: openImport,
    onLaunch: setLaunch,
    onNavigate: navigate,
  };
  const nativeAction = (action: "minimize" | "maximize" | "close" | "drag") =>
    void windowAction(action, settings.closeBehavior).catch(() =>
      notify("窗口操作未完成，请重试。"),
    );
  const pageName = route === "download" && centerLocation.category === "tasks"
    ? "下载任务"
    : routes.find((item) => item.id === route)?.label;
  const inServerWorkspace = hash === "#server-console" && suiteInstalled;
  const backToClient = () => {
    location.hash = sessionStorage.getItem("ylmcl.playerRoute") || "#home";
  };
  const openServerWorkspace = () => {
    if (hash !== "#server-console" && hash !== "#server-suite")
      sessionStorage.setItem("ylmcl.playerRoute", location.hash || "#home");
    setExtensionOpen(false);
    location.hash = "server-console";
  };
  const drawerOpen = extensionOpen || hash === "#server-suite" ||
    (hash === "#server-console" && extensions.ready && !suiteInstalled);
  const drawer = drawerOpen && (
    <Suspense fallback={null}>
      <ExtensionDrawer
        extensions={extensions}
        native={nativeMode}
        onClose={() => {
          setExtensionOpen(false);
          if (!inServerWorkspace && hash.startsWith("#server-")) backToClient();
        }}
        onOpenSuite={openServerWorkspace}
        onDeactivated={() => {
          setExtensionOpen(true);
          if (hash.startsWith("#server-")) backToClient();
        }}
      />
    </Suspense>
  );
  const commands: LauncherCommand[] = [
    ...routes.map(({ id, label, icon }) => ({
      id,
      label,
      icon,
      shortcut: id === "settings" ? "Ctrl ," : undefined,
      keywords: id === "tools" ? "日志 崩溃 排错" : undefined,
      run: () => navigate(id),
    })),
    {
      id: "install",
      label: "下载游戏",
      icon: Box,
      shortcut: "Ctrl N",
      keywords: "新建 原版 Minecraft",
      run: () => navigate("download?category=game"),
    },
    {
      id: "import",
      label: "导入整合包",
      icon: PackagePlus,
      keywords: "本地 mrpack zip",
      run: openImport,
    },
    {
      id: "tasks",
      label: "下载任务",
      icon: ArrowDownToLine,
      keywords: "进度 暂停 重试 历史",
      run: () => navigate("downloads"),
    },
    {
      id: "account",
      label: "玩家与账号",
      icon: UserRound,
      keywords: "切换 微软 登录 皮肤",
      run: () => setDialog("account"),
    },
  ];
  if (inServerWorkspace) {
    return (
      <Suspense fallback={<PageSkeleton />}>
        <ServerConsoleHost
          native={nativeMode}
          suspended={extensions.busy === "load" || extensions.busy === "remove"}
          onExtensions={() => setExtensionOpen(true)}
          onBack={backToClient}
        />
        {drawer}
      </Suspense>
    );
  }
  return (
    <NativeInstallProvider>
      <div className="app-shell" data-mode={mode}>
        {nativeMode&&<Suspense fallback={null}><WorkbenchRuntime notify={notify}/></Suspense>}
        <aside className="sidebar">
          <a href="#home" className="brand" aria-label="YLMCL 首页">
            <svg width="30" height="32" viewBox="0 0 30 32" aria-hidden="true">
              <path
                d="M2 4h7v8h5v6h3v-6h5V4h7v12h-6v6h-5v9h-8v-9H5v-6H2Z"
                fill="currentColor"
              />
            </svg>
            <div>
              <strong>YLMCL</strong>
              <small>Minecraft Java Edition</small>
            </div>
          </a>
          <nav aria-label="主导航">
            <div className="nav-group-label">游玩</div>
            {routes.slice(0, 3).filter(r=>shown(r.id)).map(({ id, label, icon: Icon }) => (
              <a
                href={`#${id}`}
                key={id}
                aria-label={label}
                title={label}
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
            {routes.slice(3, 5).filter(r=>shown(r.id)).map(({ id, label, icon: Icon }) => (
              <a
                href={`#${id}`}
                key={id}
                aria-label={label}
                title={label}
                className={`nav-item ${route === id ? "active" : ""}`}
                aria-current={route === id ? "page" : undefined}
              >
                <Icon size={18} />
                <span>{label}</span>
              </a>
            ))}
            <button
              type="button"
              className="nav-item nav-more"
              onClick={() => setDialog("command")}
            >
              <Ellipsis size={18} aria-hidden="true" />
              <span>更多</span>
            </button>
          </nav>
          <div className="sidebar-bottom">
            <a
              hidden={!shown("settings")}
              href="#settings"
              aria-label="设置"
              title="设置 (Ctrl+,)"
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
                  trackingPaused={dialog !== null}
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
                trackingPaused={dialog !== null}
              />
            )}
          </div>
        </aside>
        <div className="workspace">
          <header className="titlebar">
            <WorkspaceNav mode="client" serverInstalled={suiteInstalled} onServer={openServerWorkspace} />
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
              data-align={nativeMode?workbench.titleAlign:undefined}
              onMouseDown={(e) => {
                if (e.button === 0 && e.detail === 1 && isDesktop())
                  nativeAction("drag");
              }}
              onDoubleClick={() => {
                if (isDesktop()) nativeAction("maximize");
              }}
            >
              <span className="breadcrumb">
                {titleArt.url&&<img className="title-art" src={titleArt.url} alt=""/>}{nativeMode && workbench.title ? workbench.title+" · " : ""}{pageName}
                {versionId && <span> / 版本详情</span>}
              </span>
            </div>
            <ExtensionsButton onClick={() => setExtensionOpen(true)} />
            <button
              className="command-trigger"
              aria-label="快速前往"
              title="快速前往 (Ctrl+K)"
              onClick={() => setDialog("command")}
            >
              <Search size={14} />
              <span>快速前往</span>
              <kbd>Ctrl K</kbd>
            </button>
            {mode === "native" ? (
              <NativeDownloadIndicator
                busy={submittingPack}
                current={route === "download" && centerLocation.category === "tasks"}
                onOpen={() => navigate("downloads")}
              />
            ) : (
              <button
                className="command-trigger task-trigger"
                aria-label="查看下载任务"
                aria-current={route === "download" && centerLocation.category === "tasks" ? "page" : undefined}
                title="查看下载任务"
                onClick={() => navigate("downloads")}
              >
                <ArrowDownToLine size={17} />
                <span>下载任务</span>
              </button>
            )}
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
              mode === "preview" && <span className="browser-preview">界面预览</span>
            )}
          </header>
          <main
            className="main-content"
            data-route={route}
            ref={mainRef}
            tabIndex={-1}
            aria-label={pageName}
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
                <div className="download-page" hidden={route !== "download"}>
                  <DownloadCenter
                    category={centerLocation.category}
                    instance={centerLocation.instance}
                    visible={route === "download"}
                    mode={mode}
                    onNavigate={navigate}
                    onOpenJob={(id) => {
                      refreshTaskObservation();
                      if (centerLocation.category !== "game") notify("安装任务已提交。", id);
                    }}
                  >
                    {mode === "native" ? (
                      <NativeConnection
                        onImportLocal={openImport}
                        taskId={centerLocation.task}
                        onFocusTask={(id) => navigate(downloadTaskHash(id))}
                        onClearTask={(id) => {
                          if (parseDownloadHash(location.hash).task === id) navigate(downloadTaskHash(""));
                        }}
                        visible={
                          route === "download" &&
                          centerLocation.category === "tasks"
                        }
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
                  importPath={droppedPack}
                  onImportBusy={setSubmittingPack}
                  onImport={openImport}
                  onCloseImport={() => {
                    setDroppedPack("");
                    setDialog((current) => current === "import" ? null : current);
                  }}
                  appearance={nativeAppearance}
                  onAppearanceChange={applyAppearance}
                  notify={notify}
                  versionId={versionId}
                  versionTab={versionTab}
                  diagnosticsAttempt={route === "tools" ? versionParams.get("attempt") ?? "" : ""}
                  diagnosticsInstance={route === "tools" ? versionParams.get("instance") ?? "" : ""}
                  settingsSection={route === "settings" ? versionParams.get("section") ?? "" : ""}
                  onEditVersion={editVersion}
                  onVersionTab={changeVersionTab}
                  onPlaySelected={() => navigate("home")}
                  onChooseVersion={() => navigate("instances")}
                  backLabel={versionParams.get("fromTask")?"返回下载任务":fromHome ? "返回开始游戏" : history.state?.versionParent==="tools"?"返回运行与诊断":history.state?.versionParent==="java"?"返回 Java 环境":history.state?.versionParent==="download"?"返回资源详情":"游戏实例"}
                  commandRepair={history.state?.commandRepair===true}
                  fromDiagnostics={history.state?.versionParent==="tools"}
                  onBackToLibrary={backToLibrary}
                  onVersionDeleted={leaveVersionPage}
                  onGlobalSettings={() => navigate("settings?section=defaults")}
                  onDownloadGame={() => navigate("download?category=game")}
                  onInspectAttempt={(id,attempt)=>{
                    if(getRoute(location.hash)!=="tools")return;
                    const next="#"+diagnosticsHash(id,attempt);
                    history.replaceState(history.state,"",next);
                    setHash(next);
                  }}
                  onViewDiagnostics={(id, attempt) =>
                    navigate(
                      id ? `tools?${new URLSearchParams({ instance: id, ...(attempt ? { attempt } : {}) })}` : "tools",
                    )
                  }
                  onBrowseMods={(id) =>
                    navigate(
                      "download?category=mod&instance=" +
                        encodeURIComponent(id),
                    )
                  }
                  onOpenJob={(id) => {
                    refreshTaskObservation();
                    notify("安装任务已提交。", id);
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
                        onImport={openImport}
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
          <Suspense fallback={null}><QuickNavigate commands={commands} onClose={() => setDialog(null)} /></Suspense>
        )}
        {drawer}
        {modpackDrop.dragging && (
          <div className="native-drop-overlay" role="status" aria-live="polite">
            <strong>松开以导入整合包</strong>
            <span>
              可拖入 .mrpack、整合包 .zip 或分发清单 .json，松开后选择导入方式。
            </span>
          </div>
        )}
        <div
          className={`toast ${toast ? "toast-visible" : ""}`}
          role="status"
          aria-live="polite"
        >
          {toast && <>
            <span>{toast.message}</span>
            {toast.taskId && (
              <a className="text-button toast-task" href={"#" + downloadTaskHash(toast.taskId)}
                onClick={() => setToast(null)}>
                打开本次任务
              </a>
            )}
            <button className="icon-button" aria-label="关闭通知" onClick={() => setToast(null)}>
              <X size={14} />
            </button>
          </>}
        </div>
      </div>
    </NativeInstallProvider>
  );
}

import {
  Fragment,
  lazy,
  Suspense,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Box,
  Download,
  Images,
  Layers,
  Package,
  Puzzle,
  Sun,
} from "lucide-react";
import {
  downloadCategories,
  downloadHash,
  type DownloadCategory,
} from "../lib/downloadCenter";
import NativeCreateDialog from "../components/NativeCreateDialog";
import NativeGameCatalog from "./NativeGameCatalog";
import NativeResourceSearch from "./NativeResourceSearch";
import type { ResourceSource } from "../lib/acquisition";
import "./secondary.css";
import "./download-center.css";

const AcquisitionSample = __YLMCL_NATIVE__
  ? null
  : lazy(() => import("./AcquisitionSample"));

const categoryIcons = {
  game: Box,
  mod: Puzzle,
  modpack: Package,
  shader: Sun,
  resourcepack: Images,
  datapack: Layers,
  tasks: Download,
};

type Props = {
  category: DownloadCategory;
  instance: string;
  mode: "native" | "preview";
  onNavigate: (hash: string) => void;
  onOpenJob: (id: string) => void;
  children: ReactNode;
};

export default function DownloadCenter({
  category,
  instance,
  mode,
  onNavigate,
  onOpenJob,
  children,
}: Props) {
  const [creating, setCreating] = useState(false);
  const [source, setSource] = useState<ResourceSource>("modrinth-v2");
  const center = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    center.current?.closest(".main-content")?.scrollTo(0, 0);
  }, [category, instance]);
  return (
    <section
      ref={center}
      className="secondary-page download-center"
      aria-labelledby="download-center-title"
    >
      <header className="page-header secondary-header">
        <div>
          <h1 id="download-center-title">下载中心</h1>
          <p className="secondary-intro">
            安装 Minecraft，发现值得一试的社区资源。
          </p>
        </div>
      </header>
      <div className="center-layout">
        <nav className="center-nav" aria-label="下载分类">
          {downloadCategories.map(([id, name]) => {
            const Icon = categoryIcons[id];
            return (
              <Fragment key={id}>
                {id === "mod" && (
                  <span className="center-nav-caption">社区资源</span>
                )}
                <a
                  href={"#" + downloadHash(id, instance)}
                  className={id === "tasks" ? "center-nav-tasks" : undefined}
                  aria-current={id === category ? "page" : undefined}
                >
                  <Icon size={17} aria-hidden="true" />
                  {id === "game"
                    ? "游戏版本"
                    : id === "tasks"
                      ? "下载任务"
                      : name}
                </a>
              </Fragment>
            );
          })}
        </nav>
        <div className="center-pane">
          <div className="page-enter" hidden={category !== "tasks"}>
            {children}
          </div>
          {category === "game" && (
            <div className="center-content page-enter">
              <div className="center-heading">
                <h2>安装游戏</h2>
                <p>选择 Minecraft 版本和加载器，创建一个新实例。</p>
              </div>
              {mode === "native" ? (
                <>
                  <NativeGameCatalog onOpenJob={onOpenJob} />
                  <details className="acquisition-advanced">
                    <summary>手动创建实例</summary>
                    <button
                      className="button"
                      onClick={() => setCreating(true)}
                    >
                      创建游戏实例
                    </button>
                  </details>
                </>
              ) : (
                AcquisitionSample && (
                  <Suspense fallback={<p>正在加载预览样本…</p>}>
                    <AcquisitionSample />
                  </Suspense>
                )
              )}
            </div>
          )}
          {category !== "game" && category !== "tasks" && (
            <div className="page-enter" key={category + ":" + instance}>
              {mode === "native" ? (
                <NativeResourceSearch
                  instanceId={instance}
                  category={category}
                  source={source}
                  onSourceChange={setSource}
                  onOpenJob={onOpenJob}
                />
              ) : (
                <div className="secondary-empty" role="status">
                  <h2>社区资源需要桌面版</h2>
                  <p>在桌面启动器中浏览项目、选择发行版和下载安装。</p>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
      {mode === "native" && creating && (
        <NativeCreateDialog
          onClose={() => setCreating(false)}
          onCreated={() => onNavigate("instances")}
        />
      )}
    </section>
  );
}

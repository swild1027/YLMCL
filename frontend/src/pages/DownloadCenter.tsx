import {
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
  visible: boolean;
  mode: "native" | "preview";
  onNavigate: (hash: string) => void;
  onOpenJob: (id: string) => void;
  children: ReactNode;
};

export default function DownloadCenter({
  category,
  instance,
  visible,
  mode,
  onNavigate,
  onOpenJob,
  children,
}: Props) {
  const [creating, setCreating] = useState(false);
  const [source, setSource] = useState<ResourceSource>("modrinth-v2");
  const center = useRef<HTMLElement>(null);
  const lastBrowse = useRef<{ category: Exclude<DownloadCategory, "tasks">; instance: string } | null>(null);
  const scroll = useRef(new Map<string, number>());
  const viewingTasks = category === "tasks";
  const browse = category === "tasks" ? lastBrowse.current : { category, instance };
  useLayoutEffect(() => {
    if (category !== "tasks") lastBrowse.current = { category, instance };
    if (!visible) return;
    const main = center.current?.closest(".main-content");
    if (!main) return;
    const key = viewingTasks ? "tasks" : downloadHash(category, instance);
    main.scrollTo(0, scroll.current.get(key) ?? 0);
    const remember = () => scroll.current.set(key, main.scrollTop);
    main.addEventListener("scroll", remember, { passive: true });
    return () => main.removeEventListener("scroll", remember);
  }, [category, instance, viewingTasks, visible]);
  return (
    <section
      ref={center}
      className="secondary-page download-center"
      aria-labelledby="download-center-title"
    >
      <header className="page-header secondary-header">
        <div>
          <h1 id="download-center-title">{viewingTasks ? "下载任务" : "下载中心"}</h1>
        </div>
        {viewingTasks && browse && (
          <a className="button" href={"#" + downloadHash(browse.category, browse.instance)}>
            返回浏览
          </a>
        )}
      </header>
      <div className="center-layout">
        <nav className="center-nav" aria-label="下载分类">
          {downloadCategories.map(([id, name]) => {
            const Icon = categoryIcons[id];
            return (
              <a
                key={id}
                href={"#" + downloadHash(id, id === "tasks" ? "" : browse?.instance)}
                className={id === "tasks" ? "center-nav-tasks" : undefined}
                aria-current={id === category ? "page" : undefined}
              >
                <Icon size={16} aria-hidden="true" />
                {id === "game" ? "原版游戏" : id === "tasks" ? "下载任务" : name}
              </a>
            );
          })}
        </nav>
        <div className="center-pane">
          <div hidden={!viewingTasks}>
            {children}
          </div>
          {browse?.category === "game" && (
            <div className="center-content" hidden={viewingTasks}>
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
          {browse && browse.category !== "game" && (
            <div hidden={viewingTasks} key={downloadHash(browse.category, browse.instance)}>
              {mode === "native" ? (
                <NativeResourceSearch
                  instanceId={browse.instance}
                  category={browse.category}
                  visible={visible && !viewingTasks}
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
      {mode === "native" && creating && visible && !viewingTasks && (
        <NativeCreateDialog
          onClose={() => setCreating(false)}
          onCreated={() => onNavigate("instances")}
        />
      )}
    </section>
  );
}

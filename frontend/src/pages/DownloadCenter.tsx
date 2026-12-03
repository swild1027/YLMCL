import { actionHint } from "../lib/actionHints";
import {useWorkspace} from "../lib/personalWorkspace";
import {
  lazy,
  Suspense,
  useLayoutEffect,useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ArrowDownToLine } from "lucide-react";
import ResourceItem from "../components/ResourceItem";
import {
  downloadCategories,
  downloadHash,
  type CatalogSource,
  type DownloadCategory,
} from "../lib/downloadCenter";
import NativeCreateDialog from "../components/NativeCreateDialog";
import NativeGameCatalog from "./NativeGameCatalog";
import NativeResourceSearch from "./NativeResourceSearch";
import "./secondary.css";
import "./download-center.css";

const AcquisitionSample = __YLMCL_NATIVE__
  ? null
  : lazy(() => import("./AcquisitionSample"));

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
  const preferences=useWorkspace();
  const [overrideSource,setSource]=useState<CatalogSource>();
  const source=overrideSource??preferences.catalog;
  useEffect(()=>setSource(undefined),[preferences.catalog]);
  const pane = useRef<HTMLDivElement>(null);
  const lastBrowse = useRef<{ category: Exclude<DownloadCategory, "tasks">; instance: string } | null>(null);
  const scroll = useRef(new Map<string, number>());
  const viewingTasks = category === "tasks";
  const [gameVisited,visitGame]=useState(category==="game");
  useEffect(()=>{if(category==="game")visitGame(true)},[category]);
  const browse = category === "tasks" ? lastBrowse.current : { category, instance };
  useLayoutEffect(() => {
    if (category !== "tasks") lastBrowse.current = { category, instance };
    if (!visible) return;
    const main = pane.current;
    if (!main) return;
    const key = viewingTasks ? "tasks" : downloadHash(category, instance);
    main.scrollTo(0, scroll.current.get(key) ?? 0);
    const remember = () => scroll.current.set(key, main.scrollTop);
    main.addEventListener("scroll", remember, { passive: true });
    return () => main.removeEventListener("scroll", remember);
  }, [category, instance, viewingTasks, visible]);
  return (
    <section
      className="secondary-page download-center"
      aria-labelledby="download-center-title"
    >
      <header className="page-header secondary-header">
        <div>
          <h1 id="download-center-title">{viewingTasks ? "下载任务" : "下载中心"}</h1>
          <p className="page-purpose">{viewingTasks ? "查看下载到哪一步，以及完成后可以做什么。" : "获取游戏版本，或为已有的游戏添加模组与资源。"}</p>
        </div>
        {viewingTasks && (
          <a className="button" href={"#" + downloadHash(browse?.category ?? "game", browse?.instance)}>
            返回浏览
          </a>
        )}
      </header>
      <div className="center-layout" data-task-view={viewingTasks}>
        {!viewingTasks && <nav className="center-nav" aria-label="下载分类">
          {downloadCategories.map(([id, name]) => {
            return (
              <a
                key={id}
                href={"#" + downloadHash(id, id === "tasks" ? "" : browse?.instance)}
                className={id === "tasks" ? "center-nav-tasks" : undefined}
                aria-current={id === category ? "page" : undefined}
              >
                {id === "tasks" ? <ArrowDownToLine size={17} /> : <ResourceItem category={id} size={22} />}
                {id === "game" ? "原版游戏" : id === "tasks" ? "下载任务" : name}
              </a>
            );
          })}
        </nav>}
        <div className="center-pane" ref={pane}>
          <div hidden={!viewingTasks}>
            {children}
          </div>
          {(gameVisited || browse?.category==="game") && (
            <div className="center-content" hidden={viewingTasks || browse?.category!=="game"}>
              {mode === "native" ? (
                <>
                  <NativeGameCatalog onOpenJob={onOpenJob} />
                  <button className="text-button manual-instance-action"
                    onClick={() => setCreating(true)}
                    {...actionHint("自己指定 Minecraft 版本和加载器来创建实例；有整合包文件请使用导入。")}>
                    手动创建实例
                  </button>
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

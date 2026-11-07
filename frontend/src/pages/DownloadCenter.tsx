import { lazy, Suspense, useState, type ReactNode } from "react";
import { Download, Search } from "lucide-react";
import {
  downloadCategories,
  downloadHash,
  type DownloadCategory,
} from "../lib/downloadCenter";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { useLauncher } from "../lib/store";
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
  mode: "native" | "preview";
  onNavigate: (hash: string) => void;
  onOpenJob: (id: string) => void;
  children: ReactNode;
};
function NativeTargets({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const store = useNativeInstances();
  return (
    <label className="field">
      目标实例
      <select value={value} onChange={(e) => onChange(e.target.value)}>
        <option value="">请选择实例</option>
        {value && !store.instances.some((item) => item.id === value) && (
          <option value={value}>实例不可用（{value}）</option>
        )}
        {store.instances.map((item) => (
          <option key={item.id} value={item.id} disabled={!item.installed}>
            {item.name}
            {!item.installed ? "（请先完成游戏安装）" : ""}
          </option>
        ))}
      </select>
      {store.loading && <small>正在读取实例…</small>}
      {store.error && <small role="alert">实例读取失败：{store.error}</small>}
    </label>
  );
}
function PreviewTargets({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const { instances } = useLauncher();
  return (
    <label className="field">
      目标实例（预览）
      <select value={value} onChange={(e) => onChange(e.target.value)}>
        <option value="">请选择实例</option>
        {value && !instances.some((item) => item.id === value) && (
          <option value={value}>实例不可用（{value}）</option>
        )}
        {instances.map((item) => (
          <option key={item.id} value={item.id}>
            {item.name}
          </option>
        ))}
      </select>
    </label>
  );
}
export default function DownloadCenter({
  category,
  instance,
  mode,
  onNavigate,
  onOpenJob,
  children,
}: Props) {
  const [creating, setCreating] = useState(false);
  const [queries, setQueries] = useState<
    Partial<Record<DownloadCategory, string>>
  >({});
  const [filters, setFilters] = useState<
    Partial<Record<DownloadCategory, string>>
  >({});
  const label =
    downloadCategories.find(([id]) => id === category)?.[1] ?? "游戏";
  const changeTarget = (id: string) => onNavigate(downloadHash(category, id));
  return (
    <section
      className="secondary-page download-center"
      aria-labelledby="download-center-title"
    >
      <header className="page-header secondary-header">
        <div>
          <h1 id="download-center-title">下载中心</h1>
          <p className="secondary-intro">游戏与资源，都从这里开始。</p>
        </div>
        <Download size={26} aria-hidden="true" />
      </header>
      <nav className="line-tabs center-tabs" aria-label="下载分类">
        {downloadCategories.map(([id, name]) => (
          <a
            key={id}
            href={"#" + downloadHash(id, instance)}
            className={id === category ? "active" : ""}
            aria-current={id === category ? "page" : undefined}
          >
            {name}
          </a>
        ))}
      </nav>
      <div hidden={category !== "tasks"}>{children}</div>
      {category !== "tasks" && (
        <div className="center-content">
          <div className="center-heading">
            <h2>{label}</h2>
            <p>
              {category === "game"
                ? "选择版本和组件后，确认下载并安装。"
                : category === "datapack"
                  ? "选择实例与世界后，为世界添加数据包。"
                  : category === "modpack"
                    ? "选择整合包，或在这里导入本地 .mrpack。"
                    : "选择资源及目标实例，准备安装。"}
            </p>
          </div>
          {category !== "game" &&
            category !== "modpack" &&
            (mode === "native" ? (
              <NativeTargets value={instance} onChange={changeTarget} />
            ) : (
              <PreviewTargets value={instance} onChange={changeTarget} />
            ))}
          {category === "game" && mode === "preview" && AcquisitionSample && (
            <Suspense fallback={<p>正在加载预览样本…</p>}>
              <AcquisitionSample />
            </Suspense>
          )}
          {category === "game" && mode === "native" && (
            <NativeGameCatalog onOpenJob={onOpenJob} />
          )}
          {mode === "native" && category !== "game" && (
            <NativeResourceSearch
              instanceId={instance}
              category={category}
              onOpenJob={onOpenJob}
            />
          )}
          {category === "datapack" && mode === "preview" && (
            <label className="field">
              目标世界
              <select disabled>
                <option>等待世界列表接入</option>
              </select>
            </label>
          )}
          {mode === "preview" && (
            <div className="resource-filters">
              <label className="resource-search">
                <Search size={17} aria-hidden="true" />
                <span className="sr-only">搜索{label}</span>
                <input
                  type="search"
                  placeholder={"搜索" + label}
                  value={queries[category] ?? ""}
                  onChange={(e) =>
                    setQueries({ ...queries, [category]: e.target.value })
                  }
                />
              </label>
              <label className="resource-sort">
                <span className="sr-only">{label}筛选状态</span>
                <select
                  value={filters[category] ?? "all"}
                  onChange={(e) =>
                    setFilters({ ...filters, [category]: e.target.value })
                  }
                >
                  <option value="all">全部</option>
                  <option value="compatible">兼容当前目标</option>
                </select>
              </label>
            </div>
          )}
          {mode === "preview" && (
            <div className="secondary-empty center-pending" role="status">
              <h2>
                {category === "game"
                  ? "游戏下载流程正在接入"
                  : label + "目录正在接入"}
              </h2>
              <p>
                {category === "game"
                  ? "可查看版本与组件目录；一次确认安装流程正在接入。"
                  : "搜索与筛选为交互样本，目录、兼容性及安装能力尚未接入。"}
              </p>
              {category === "game" && (
                <>
                  <button className="button button-primary" disabled>
                    下载并安装
                  </button>
                </>
              )}
            </div>
          )}
        </div>
      )}
      {mode === "native" && category === "game" && (
        <details>
          <summary>手动创建实例</summary>
          <button className="button" onClick={() => setCreating(true)}>
            创建游戏实例
          </button>
        </details>
      )}
      {mode === "native" && creating && (
        <NativeCreateDialog
          onClose={() => setCreating(false)}
          onCreated={() => onNavigate("instances")}
        />
      )}
    </section>
  );
}

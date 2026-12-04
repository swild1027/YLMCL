import { nativeCatalogGateway } from "../lib/nativeCatalogGateway";
import { gameCatalogGroup } from "../lib/gameCatalogGroup";
import VersionChoice from "../components/VersionChoice";
import FileReceipt from "../components/FileReceipt";
import {resourceNextStep} from "../lib/playerJourney";
import type {ResourceReceipt} from "../lib/nativeResourceGateway";
import { publishedDate, releaseType } from "../components/VersionFacts";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { ArrowLeft, ArrowUpRight, ChevronRight } from "lucide-react";
import {
  availabilityLabel,
  type ResourceFile,
  type ResourceFilesResponse,
  type ResourceProject,
} from "../lib/acquisition";
import { nativeResourceGateway as gateway } from "../lib/nativeResourceGateway";
import { getErrorMessage } from "../lib/gateway";
import {
  downloadsLabel,
  gameVersions,
  loaderLabel,
  sourceLabel,
} from "../lib/resourcePresentation";
import {
  ProjectCover,
  ProjectMetrics,
  ProjectTags,
  ProjectTitle,
} from "./ResourceProjectSummary";
import ResourceDownloadDialog from "./ResourceDownloadDialog";
import type { PackDraft, ResourceCategory } from "./NativeResourceSearch";

export default function ResourceDetail({
  project,
  category,
  instanceId,
  preferredGame,
  preferredLoader,
  packDraft,
  visible,
  onBack,
  onOpenJob,
}: {
  project: ResourceProject;
  category: ResourceCategory;
  instanceId: string;
  preferredGame?: string;
  preferredLoader?: string;
  packDraft: RefObject<PackDraft | null>;
  visible: boolean;
  onBack: () => void;
  onOpenJob: (id: string) => void;
}) {
  const versions = gameVersions(project.game_versions);
  const [gameFacts,setGameFacts] = useState<ReadonlyMap<string,{channel?:string;published?:string}>>(new Map());
  const hasVersions = versions.length > 0;
  useEffect(() => {
    if (!visible || !hasVersions) return;
    let active = true;
    void nativeCatalogGateway.games({}).then(result => {
      if (active) setGameFacts(new Map(result.versions.map(v => [v.id,{channel:gameCatalogGroup(v),published:v.released}])));
    }, () => { /* Publication facts remain explicitly unavailable. */ });
    return () => { active = false; };
  },[visible,hasVersions]);
  const usesLoader = category === "mod" || category === "modpack";
  const [game, setGame] = useState(
    preferredGame && versions.includes(preferredGame)
      ? preferredGame
      : (versions[0] ?? ""),
  );
  const [loader, setLoader] = useState(preferredLoader ?? "");
  const [loaders, setLoaders] = useState<string[]>([]);
  const [offset, setOffset] = useState(0);
  const [retry, setRetry] = useState(0);
  const [results, setResults] = useState<ResourceFilesResponse | null>(null);
  const [loading, setLoading] = useState(Boolean(game));
  const [error, setError] = useState("");
  const [linkError, setLinkError] = useState("");
  const [receipt,setReceipt]=useState<ResourceReceipt>();
  const [notice, setNotice] = useState("");
  const [chosen, setChosen] = useState<ResourceFile | null>(null);
  const back = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    back.current?.focus({ preventScroll: true });
    back.current?.closest(".center-pane")?.scrollTo(0, 0);
  }, []);
  useEffect(() => {
    if (!visible) setChosen(null);
  }, [visible]);

  useEffect(() => {
    if (!game) return;
    let active = true;
    setLoading(true);
    setError("");
    void gateway
      .files({
        source: project.source_id,
        project_id: project.project_id,
        game_version: game,
        loader:
          category === "datapack" && project.source_id === "modrinth-v2"
            ? "datapack"
            : loader || undefined,
        page: { offset, limit: 30 },
      })
      .then((value) => {
        if (!active) return;
        const options = (value.available_loaders ?? []).filter(
          (id) => id !== "datapack",
        );
        setLoaders(options);
        if (loader && !options.includes(loader) && !value.files.length) {
          setLoader("");
          return;
        }
        setResults((previous) => ({
          ...value,
          files:
            offset && previous
              ? [...previous.files, ...value.files]
              : value.files,
        }));
      })
      .catch((cause) => {
        if (active) setError(getErrorMessage(cause));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [
    category,
    project.source_id,
    project.project_id,
    game,
    loader,
    offset,
    retry,
  ]);

  function resetResults() {
    setLoading(true);
    setResults(null);
    setOffset(0);
    setNotice("");
  }

  function externalLink(url: string, label: string) {
    return (
      <a
        className="button project-link"
        href={url}
        target="_blank"
        rel="noreferrer"
        onClick={(event) => {
          event.preventDefault();
          setLinkError("");
          void import("@tauri-apps/plugin-opener")
            .then(({ openUrl }) => openUrl(url))
            .catch((cause) => setLinkError(getErrorMessage(cause)));
        }}
      >
        {label}
        <ArrowUpRight size={15} aria-hidden="true" />
      </a>
    );
  }

  return (
    <article className="community-detail page-enter">
      <button className="button catalog-back" ref={back} onClick={onBack}>
        <ArrowLeft size={16} aria-hidden="true" /> 返回资源列表
      </button>
      <header className="project-detail-header">
        <ProjectCover project={project} />
        <div className="project-detail-main">
          <h2>
            <ProjectTitle project={project} />
          </h2>
          {project.summary && <p>{project.summary}</p>}
          <ProjectTags project={project} />
          <ProjectMetrics project={project} />
        </div>
        <div className="project-links">
          {project.project_url &&
            externalLink(
              project.project_url,
              `查看 ${sourceLabel(project.source_id)}`,
            )}
          {externalLink(
            project.mcmod_url ??
              "https://search.mcmod.cn/s?key=" +
                encodeURIComponent(project.localized_title ?? project.title),
            project.mcmod_url ? "MC 百科" : "在 MC 百科搜索",
          )}
        </div>
        {linkError && (
          <p className="inline-error" role="alert">
            无法打开链接：{linkError}
          </p>
        )}
      </header>
      <section aria-labelledby="resource-versions-heading">
        <div className="release-heading">
          <div>
            <h3 id="resource-versions-heading">可下载版本</h3>
            <p>先选 Minecraft 版本，再选下方的具体发行版。</p>
          </div>
          {versions.length > 0 && (
            <div className="release-filters">
              <div className="field"><span>游戏版本</span>
                <VersionChoice label="游戏版本" versions={versions} facts={gameFacts} value={game} onChange={next => {
                  if (next === game) return;
                  resetResults(); setGame(next); setLoader(""); setLoaders([]);
                }} />
              </div>
              {usesLoader && (loaders.length > 0 || loader) && (
                <label className="field">
                  加载器
                  <select
                    aria-label="加载器"
                    value={loader}
                    onChange={(event) => {
                      if (event.target.value === loader) return;
                      resetResults();
                      setLoader(event.target.value);
                    }}
                  >
                    <option value="">全部加载器</option>
                    {[
                      ...new Set([...loaders, ...(loader ? [loader] : [])]),
                    ].map((id) => (
                      <option value={id} key={id}>
                        {loaderLabel(id)}
                      </option>
                    ))}
                  </select>
                </label>
              )}
            </div>
          )}
        </div>
        {notice && (
          <div className="receipt-result"><p className="catalog-notice" role="status">{notice}</p>
            {receipt && receipt.project_id===project.project_id && receipt.source_id===project.source_id && <><p>{resourceNextStep(receipt.relative_path)}</p><FileReceipt key={receipt.receipt_id} receipt={receipt} /><button type="button" className="text-button" onClick={()=>{
              const mod=receipt.relative_path.replaceAll("\\","/").split("/").at(-2)?.toLowerCase()==="mods";
              location.hash="instances?"+new URLSearchParams({version:receipt.instance_id,tab:mod?"mods":"overview"});
              history.replaceState({versionParent:"download"},"");
            }}>打开目标实例</button></>}
          </div>
        )}
        {loading && !results && (
          <p className="catalog-state" role="status">
            正在读取发行版…
          </p>
        )}
        {error && (
          <div className="catalog-state">
            <p role="alert">发行版暂时无法读取：{error}</p>
            <button
              className="button"
              onClick={() => setRetry((value) => value + 1)}
            >
              重试
            </button>
          </div>
        )}
        {!loading && !error && !results?.files.length && (
          <p className="catalog-state" role="status">
            {game
              ? "这个游戏版本没有符合条件的发行文件。可以换一个游戏版本或加载器。"
              : "来源尚未公布可选的游戏版本。"}
          </p>
        )}
        {Boolean(results?.files.length) && (
          <ul className="release-list" aria-label="发行版（最新优先）">
            {results?.files.map((file) => (
              <li key={file.file_id}>
                <button
                  className="release-row"
                  onClick={() => {
                    setNotice("");
                    setChosen(file);
                  }}
                >
                  <span
                    className="release-channel"
                    data-channel={file.release_channel}
                  >
                    {releaseType(file.release_channel)}
                  </span>
                  <span className="release-name">
                    <strong>
                      {file.version_name ||
                        file.version_number ||
                        file.file_name}
                    </strong>
                    <small>
                      {file.version_number &&
                      file.version_number !== file.version_name
                        ? `${file.version_number} · `
                        : ""}
                      {usesLoader && file.loaders?.length
                        ? file.loaders.map(loaderLabel).join(" / ")
                        : file.file_name}
                      {file.availability === "source_restricted" &&
                        ` · ${availabilityLabel.source_restricted}`}
                    </small>
                  </span>
                  <span
                    className="release-stat"
                    title={
                      file.published_at
                        ? new Date(file.published_at).toLocaleString("zh-CN")
                        : undefined
                    }
                  >
                    <time dateTime={file.published_at}>
                      {publishedDate(file.published_at)}
                    </time>
                    {file.downloads !== undefined && (
                      <small>{downloadsLabel(file.downloads)} 次下载</small>
                    )}
                  </span>
                  <ChevronRight size={16} aria-hidden="true" />
                </button>
              </li>
            ))}
          </ul>
        )}
        {results?.page.has_more && !error && (
          <button
            className="button catalog-more"
            disabled={loading}
            onClick={() => setOffset(results.page.offset + results.page.limit)}
          >
            {loading ? "正在加载…" : "查看更多发行版"}
          </button>
        )}
      </section>
      {visible && chosen && (
        <ResourceDownloadDialog
          project={project}
          file={chosen}
          category={category}
          game={game}
          instanceId={instanceId}
          packDraft={packDraft}
          onClose={() => setChosen(null)}
          onInstalled={(message, record) => {
            setReceipt(record);
            setNotice(message);
          }}
          onOpenJob={(id) => {
            onOpenJob(id);
          }}
        />
      )}
    </article>
  );
}

import { reason } from "../contract";
import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowDownToLine, ArrowLeft, ChevronRight, Layers } from "lucide-react";
import type {
  ResourceProject,
  ResourceFile,
  ResourceSource,
} from "../../lib/acquisition";
import { gameVersions, dateLabel } from "../../lib/resourcePresentation";
import { backupSize } from "../pointPresentation";
import type { PageContext, ExtensionChoice } from "../contract";
import {
  Art,
  labels,
  canStage,
  useRead,
  type Target,
  type Filters,
  type Operate,
} from "./shared";
import { useCatalogFeed } from "../../lib/useCatalogFeed";
import { FeedEnd } from "./FeedEnd";
import { reserveScrollRoom } from "./scrollRoom";
type Dependency = { project: string; pin?: string; title?: string };
export function Releases({
  ctx,
  project,
  filters,
  catalogVersions,
  target,
  back,
  operate,
  busy,
}: {
  ctx: PageContext;
  project: ResourceProject;
  filters: Filters;
  catalogVersions: string[];
  target: Target;
  back: () => void;
  operate: Operate;
  busy: boolean;
}) {
  const [trail, follow] = useState<Dependency[]>([]);
  const dep = trail.at(-1);
  const versions = gameVersions(project.game_versions);
  const [game, setGame] = useState(filters.game || versions[0] || "");
  const region = useRef<HTMLDivElement>(null);
  const [resolved, setResolved] = useState<{ id: string; title: string }>();
  const onTitle = useCallback(
    (id: string, title: string) => setResolved({ id, title }),
    [],
  );
  const install = canStage(target, filters.loader, game);
  function acquire(file: ResourceFile, stage: boolean) {
    const accepted =
      filters.loader === "paper"
        ? ["paper", "spigot", "bukkit"]
        : filters.loader === "spigot"
          ? ["spigot", "bukkit"]
          : [filters.loader];
    // Bukkit Plugins is a separate CurseForge class. Untagged files have a
    // target selected by the operator, not a source-certified loader match.
    const classOnly = filters.group === "plugin" && project.source_id === "curseforge-v1" && !file.loaders?.length;
    const exact = classOnly ? filters.loader : accepted.find((l) => file.loaders?.includes(l));
    if (!exact) return;
    const choice: ExtensionChoice = {
      source: project.source_id,
      project_id: file.project_id,
      file_id: file.file_id,
      file_name: file.file_name,
      sha1: file.checksum!.value,
      game_version: game,
      loader: exact,
    };
    return operate(
      () => ctx.rpc("extensionAcquire", { choice, stage }),
      stage
        ? {
            kind: "staged",
            text:
              file.file_name +
              " 已下载并加入「" +
              ctx.caption +
              "」的待执行改动。执行维护后才生效。",
          }
        : {
            kind: "saved",
            text:
              "已下载并校验：" +
              file.file_name +
              "。保存在本机下载库，未安装到服务器。",
          },
    );
  }
  return (
    <section className="catalog-releases">
      <button
        className="catalog-back"
        onClick={() => {
          if (dep) {
            follow(trail.slice(0, -1));
            reserveScrollRoom(region.current);
          } else back();
        }}
      >
        <ArrowLeft size={16} />
        {dep ? "返回上一级项目" : "返回资源列表"}
      </button>
      <div className="catalog-project-heading">
        {dep ? (
          <span className="catalog-art">
            <Layers />
          </span>
        ) : (
          <Art p={project} />
        )}
        <div>
          <h2>
            {dep
              ? (resolved?.id === dep.project && resolved.title) ||
                dep.title ||
                "前置项目 · " + dep.project
              : project.localized_title || project.title}
          </h2>
          <p>
            {dep
              ? dep.pin
                ? "仅显示来源指定的前置发行文件。"
                : "前置项目 · 沿用原服的加载器与游戏版本。"
              : project.summary}
          </p>
        </div>
      </div>
      <div className="catalog-file-filter">
        <strong>
          可用发行文件 <small>正式版优先</small>
        </strong>
        <label>
          游戏版本{" "}
          <select
            aria-label="发行文件的游戏版本"
            disabled={!!dep}
            value={game}
            onChange={(e) => {
              reserveScrollRoom(region.current);
              setGame(e.target.value);
            }}
          >
            {!game && <option value="">选择游戏版本</option>}
            {[...new Set([game, ...versions].filter(Boolean))].map((v) => (
              <option key={v}>{v}</option>
            ))}
            {(project.source_id === "curseforge-v1" || !versions.length) && (
              <optgroup label="按其他游戏版本查询">
                {catalogVersions
                  .filter((v) => v !== game && !versions.includes(v))
                  .map((v) => (
                    <option key={v}>{v}</option>
                  ))}
              </optgroup>
            )}
          </select>
        </label>
      </div>
      <p className="catalog-caption">
        {project.source_id === "curseforge-v1" ? "CurseForge" : "Modrinth"} ·{" "}
        {labels[filters.loader]} ·{" "}
        {install
          ? "只下载不会改服；准备安装也不会立即停服，需到「待执行改动」确认执行。"
          : filters.group === "data"
            ? "只保存 ZIP，下载后核对世界数据；不会自动放进任何世界。"
            : "仅下载到本机，不写入世界、面板或服务器目录。"}
      </p>
      <div ref={region}>
        {game ? (
          <FileResults
            key={JSON.stringify([dep?.project, dep?.pin, game])}
            ctx={ctx}
            project={project}
            trail={trail}
            game={game}
            loader={filters.loader}
            install={install}
            busy={busy}
            acquire={acquire}
            onTitle={onTitle}
            openDependency={(item) => {
              reserveScrollRoom(region.current);
              follow([...trail, item]);
            }}
          />
        ) : (
          <p className="catalog-feedback">选择游戏版本后查看发行文件。</p>
        )}
      </div>
    </section>
  );
}

function fileIdentity(file: ResourceFile) {
  if (!file.file_id || !file.file_name) throw Error("发行文件缺少标识");
  return JSON.stringify([file.file_id, file.file_name]);
}
type FileOptions = {
  ctx: PageContext;
  project: ResourceProject;
  trail: Dependency[];
  install: boolean;
  busy: boolean;
  acquire: (file: ResourceFile, stage: boolean) => void;
  openDependency: (item: Dependency) => void;
};
function FileResults({
  ctx,
  project,
  trail,
  game,
  loader,
  onTitle,
  ...options
}: FileOptions & {
  game: string;
  loader: string;
  onTitle: (id: string, title: string) => void;
}) {
  const dep = trail.at(-1);
  const load = useCallback(
    async (source: ResourceSource, offset: number) => {
      const r = await ctx.rpc("extensionFiles", {
        pin: dep?.pin,
        query: {
          source,
          project_id: dep?.project ?? project.project_id,
          game_version: game,
          loader,
          page: { offset, limit: 8 },
        },
      });
      return { page: r.page, items: r.files, title: r.title };
    },
    [ctx, dep, project.project_id, game, loader],
  );
  const feed = useCatalogFeed({
    sources: [project.source_id],
    keyOf: fileIdentity,
    load,
    browsing: true,
    paneSelector: "main",
    describeError: reason,
  });
  const title = feed.catalog.title;
  useEffect(() => {
    if (dep && title) onTitle(dep.project, title);
  }, [dep, title, onTitle]);
  return (
    <>
      {feed.finished && !feed.catalog.batches.length && (
        <p className="catalog-feedback">
          这个游戏版本和加载器没有可下载的文件。可以换个版本或返回列表。
        </p>
      )}
      <ul className="catalog-file-list">
        {feed.catalog.batches.map((files) => (
          <FileBatch
            key={fileIdentity(files[0])}
            files={files}
            ctx={ctx}
            project={project}
            trail={trail}
            {...options}
          />
        ))}
      </ul>
      <FeedEnd {...feed} noun="发行文件" />
    </>
  );
}
function FileBatch({
  files,
  ctx,
  project,
  trail,
  install,
  busy,
  acquire,
  openDependency,
}: FileOptions & { files: ResourceFile[] }) {
  const ids = JSON.stringify(
    [
      ...new Set(
        files.flatMap((f) =>
          (f.dependencies ?? [])
            .filter((d) => d.kind === "required")
            .map((d) => d.project_id),
        ),
      ),
    ].slice(0, 32),
  );
  const namesLoad = useCallback(
    () =>
      ids === "[]"
        ? Promise.resolve({} as Record<string, string>)
        : ctx.rpc("extensionLabels", {
            ids: JSON.parse(ids),
            source: project.source_id,
          }),
    [ctx, ids, project.source_id],
  );
  const [names] = useRead(namesLoad);
  const namesById = names && "value" in names ? names.value : {};
  return (
    <>
      {files.map((file) => {
        const deps = (file.dependencies ?? []).filter(
          (d) => d.kind === "required",
        );
        const restricted = file.availability === "source_restricted";
        const verified =
          !restricted &&
          file.availability !== "not_adapted" &&
          file.checksum?.algorithm === "sha1" &&
          /^[a-f\d]{40}$/i.test(file.checksum.value);
        return (
          <li key={file.file_id + "/" + file.file_name}>
            <div>
              <strong>
                {file.version_number || file.version_name || file.file_name}
              </strong>{" "}
              <small>
                {file.file_name.toLowerCase().includes("-snapshot")
                  ? "快照构建"
                  : ((
                      {
                        release: "正式版",
                        beta: "测试版",
                        alpha: "预览版",
                      } as Record<string, string>
                    )[file.release_channel ?? ""] ?? "")}
              </small>
              {(file.version_number || file.version_name) && (
                <p>{file.file_name}</p>
              )}
              <small>
                {backupSize(file.size_bytes)} · {dateLabel(file.published_at)}
                {project.source_id === "curseforge-v1" && !file.loaders?.length && " · 来源未标注具体核心"}
              </small>
              {!!deps.length && (
                <div className="catalog-deps">
                  <small>必需前置 · 不会自动安装</small>
                  {deps.map((d) => (
                    <button
                      key={d.project_id + (d.file_id ?? "")}
                      disabled={
                        d.project_id === project.project_id ||
                        trail.some((t) => t.project === d.project_id)
                      }
                      onClick={() => {
                        openDependency({
                          project: d.project_id,
                          pin: d.file_id,
                          title: namesById[d.project_id],
                        });
                      }}
                      aria-label={
                        "查看前置项目 " +
                        (namesById[d.project_id] ?? d.project_id)
                      }
                    >
                      {namesById[d.project_id] ?? d.project_id}
                      <ChevronRight size={12} />
                    </button>
                  ))}
                </div>
              )}
            </div>
            <div className="catalog-actions">
              <button
                disabled={busy || !verified}
                className={install ? "" : "primary"}
                onClick={() => void acquire(file, false)}
              >
                <ArrowDownToLine size={15} />
                只下载
              </button>
              {install && (
                <button
                  className="primary"
                  disabled={busy || !verified}
                  onClick={() => void acquire(file, true)}
                >
                  下载并准备安装
                </button>
              )}
              {!verified && (
                <small>
                  {restricted
                    ? "作者或来源未开放第三方下载"
                    : "文件格式或校验值不满足下载条件"}
                </small>
              )}
            </div>
          </li>
        );
      })}
    </>
  );
}

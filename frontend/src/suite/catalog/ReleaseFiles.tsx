import { useCallback, useState } from "react";
import { ArrowDownToLine, ArrowLeft, ChevronRight, Layers } from "lucide-react";
import type { ResourceProject, ResourceFile } from "../../lib/acquisition";
import { gameVersions, dateLabel } from "../../lib/resourcePresentation";
import { backupSize } from "../pointPresentation";
import type { PageContext, ExtensionChoice } from "../contract";
import {
  Art,
  Feedback,
  Pager,
  labels,
  canStage,
  useRead,
  type Target,
  type Filters,
  type Operate,
} from "./shared";
export function Releases({
  ctx,
  project,
  filters,
  target,
  back,
  operate,
  busy,
}: {
  ctx: PageContext;
  project: ResourceProject;
  filters: Filters;
  target: Target;
  back: () => void;
  operate: Operate;
  busy: boolean;
}) {
  const [trail, follow] = useState<{ project: string; pin?: string }[]>([]);
  const dep = trail.at(-1);
  const versions = gameVersions(project.game_versions);
  const [game, setGame] = useState(filters.game || versions[0] || ""),
    [offset, setOffset] = useState(0);
  const load = useCallback(
    async () =>
      game
        ? ctx.rpc("extensionFiles", {
            pin: dep?.pin,
            query: {
              project_id: dep?.project ?? project.project_id,
              game_version: game,
              loader: filters.loader,
              page: { offset, limit: 8 },
            },
          })
        : null,
    [ctx, project, dep, game, filters.loader, offset],
  );
  const [data, retry] = useRead(load);
  const files = data && "value" in data ? data.value?.files : undefined;
  const ids = JSON.stringify(
    [
      ...new Set(
        (files ?? []).flatMap((f) =>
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
        : ctx.rpc("extensionLabels", { ids: JSON.parse(ids) }),
    [ctx, ids],
  );
  const [names] = useRead(namesLoad);
  const namesById = names && "value" in names ? names.value : {};
  const install = canStage(target, filters.loader, game);
  function acquire(file: ResourceFile, stage: boolean) {
    const accepted =
      filters.loader === "paper"
        ? ["paper", "spigot", "bukkit"]
        : filters.loader === "spigot"
          ? ["spigot", "bukkit"]
          : [filters.loader];
    const exact = accepted.find((l) => file.loaders?.includes(l));
    if (!exact) return;
    const choice: ExtensionChoice = {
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
        : { kind: "saved", text: "已下载并校验：" + file.file_name + "。保存在本机下载库，未安装到服务器。" },
    );
  }
  return (
    <section className="catalog-releases">
      <button
        className="catalog-back"
        onClick={() => {
          if (dep) {
            follow(trail.slice(0, -1));
            setOffset(0);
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
              ? (data && "value" in data && data.value?.title) ||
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
              setGame(e.target.value);
              setOffset(0);
            }}
          >
            {[...new Set([game, ...versions].filter(Boolean))].map((v) => (
              <option key={v}>{v}</option>
            ))}
          </select>
        </label>
      </div>
      <p className="catalog-caption">
        {labels[filters.loader]} ·{" "}
        {install
          ? "只下载不会改服；准备安装也不会立即停服，需到「待执行改动」确认执行。"
          : filters.group === "data"
            ? "只保存 ZIP，下载后核对世界数据；不会自动放进任何世界。"
            : "仅下载到本机，不写入世界、面板或服务器目录。"}
      </p>
      {!data || "error" in data ? (
        <Feedback data={data} waiting="正在核对发行文件…" retry={retry} />
      ) : !data.value?.files.length ? (
        <p className="catalog-feedback">
          这个游戏版本和加载器没有可下载的文件。可以换个版本或返回列表。
        </p>
      ) : (
        <>
          <ul className="catalog-file-list">
            {data.value.files.map((file) => {
              const deps = (file.dependencies ?? []).filter(
                (d) => d.kind === "required",
              );
              const verified =
                file.checksum?.algorithm === "sha1" &&
                /^[a-f\d]{40}$/i.test(file.checksum.value);
              return (
                <li key={file.file_id + "/" + file.file_name}>
                  <div>
                    <strong>
                      {file.version_number ||
                        file.version_name ||
                        file.file_name}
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
                    <p>{file.file_name}</p>
                    <small>
                      {backupSize(file.size_bytes)} ·{" "}
                      {dateLabel(file.published_at)}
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
                              follow([
                                ...trail,
                                { project: d.project_id, pin: d.file_id },
                              ]);
                              setOffset(0);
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
                    {!verified && <small>来源缺少可核对的校验值</small>}
                  </div>
                </li>
              );
            })}
          </ul>
          <Pager
            offset={offset}
            hasMore={!!data.value.page.has_more}
            limit={8}
            move={setOffset}
          />
        </>
      )}
    </section>
  );
}

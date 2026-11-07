import { useEffect, useRef, useState } from "react";
import {
  useNativeInstances,
  nativeInstanceStore,
} from "../lib/nativeInstanceStore";
import {
  nativeResourceGateway as gateway,
  type ResourceReceipt,
  type ResourceTarget,
} from "../lib/nativeResourceGateway";
import {
  categoryToWire,
  availabilityLabel,
  type ResourceQueryResult,
  type ResourceFilesResponse,
} from "../lib/acquisition";
import type { DownloadCategory } from "../lib/downloadCenter";
import { getErrorMessage } from "../lib/gateway";

type Category = Exclude<DownloadCategory, "game" | "tasks">;
type Props = {
  instanceId: string;
  category: Category;
  onOpenJob: (id: string) => void;
};
export default function NativeResourceSearch(props: Props) {
  const { instances } = useNativeInstances();
  const target = instances.find((x) => x.id === props.instanceId);
  const game = target?.components.find((x) => x.id === "game")?.version ?? "";
  const loader = target?.components.find((x) => x.id !== "game")?.id;
  return (
    <ResourceContent
      key={[props.category, props.instanceId, game, loader].join(":")}
      {...props}
      game={game}
      loader={props.category === "mod" ? loader : undefined}
      targetName={target?.installed ? target.name : undefined}
    />
  );
}
function ResourceContent({
  instanceId,
  category,
  onOpenJob,
  game,
  loader,
  targetName,
}: Props & { game: string; loader?: string; targetName?: string }) {
  const pack = category === "modpack";
  const [search, setSearch] = useState("");
  const [version, setVersion] = useState(game);
  const [offset, setOffset] = useState(0);
  const [reload, setReload] = useState(0);
  const [projects, setProjects] = useState<ResourceQueryResult | null>(null);
  const [project, setProject] = useState("");
  const [files, setFiles] = useState<ResourceFilesResponse | null>(null);
  const [selected, setSelected] = useState("");
  const [receipts, setReceipts] = useState<ResourceReceipt[]>([]);
  const [world, setWorld] = useState("");
  const [worlds, setWorlds] = useState<string[]>([]);
  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const operationLock = useRef(false);
  const [packDraft, setPackDraft] = useState<{
    key: string;
    instanceId: string;
  } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (category !== "datapack" || !instanceId) return;
    let active = true;
    void gateway
      .worlds(instanceId)
      .then((items) => {
        if (active) setWorlds(items);
      })
      .catch((e) => {
        if (active) setError(getErrorMessage(e));
      });
    return () => {
      active = false;
    };
  }, [category, instanceId]);
  useEffect(() => {
    let active = true;
    setProjects(null);
    setProject("");
    setSelected("");
    setFiles(null);
    setError("");
    if (!pack && (!targetName || !version)) return;
    setLoading(true);
    const timer = setTimeout(
      () =>
        void gateway
          .search({
            category: categoryToWire[category],
            search,
            ...(version ? { game_version: version } : {}),
            ...(loader ? { loader } : {}),
            page: { offset, limit: 20 },
          })
          .then((v) => {
            if (active) setProjects(v);
          })
          .catch((e) => {
            if (active) setError(getErrorMessage(e));
          })
          .finally(() => {
            if (active) setLoading(false);
          }),
      250,
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [category, search, version, loader, offset, reload, targetName, pack]);
  useEffect(() => {
    let active = true;
    setFiles(null);
    setSelected("");
    if (!project || !version) return;
    setLoading(true);
    setError("");
    void gateway
      .files({
        project_id: project,
        game_version: version,
        ...(loader ? { loader } : {}),
        page: { offset: 0, limit: 100 },
      })
      .then((v) => {
        if (active) setFiles(v);
      })
      .catch((e) => {
        if (active) setError(getErrorMessage(e));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [project, version, loader, reload]);
  useEffect(() => {
    let active = true;
    setReceipts([]);
    if (!pack && instanceId)
      void gateway
        .installed(instanceId)
        .then((v) => {
          if (active) setReceipts(v.receipts ?? []);
        })
        .catch((e) => {
          if (active) setError(getErrorMessage(e));
        });
    return () => {
      active = false;
    };
  }, [instanceId, pack, reload]);
  async function operate(operation: () => Promise<void>) {
    if (operationLock.current) return;
    operationLock.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await operation();
      setReload((v) => v + 1);
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      operationLock.current = false;
      setBusy(false);
    }
  }
  const chosen = files?.files.find((f) => f.file_id === selected);
  async function install() {
    if (!chosen) return;
    await operate(async () => {
      const hash =
        chosen.checksum.algorithm.toLowerCase() === "sha1"
          ? chosen.checksum.value
          : undefined;
      if (pack) {
        const key = JSON.stringify([
          chosen.project_id,
          chosen.file_id,
          name.trim(),
        ]);
        let createdId = packDraft?.key === key ? packDraft.instanceId : "";
        if (!createdId) {
          const response = await gateway.pack({
            project_id: chosen.project_id,
            file_id: chosen.file_id,
            ...(name.trim() ? { name: name.trim() } : {}),
            expected_sha1: hash,
          });
          createdId = response.instance.id;
          setPackDraft({ key, instanceId: createdId });
        }
        await nativeInstanceStore.refresh();
        const job = await nativeInstanceStore.install(createdId);
        onOpenJob(job.job_id);
      } else {
        const kind = {
          mod: "mods",
          shader: "shader_packs",
          resourcepack: "resource_packs",
          datapack: "data_packs",
        }[category];
        const target: ResourceTarget =
          kind === "data_packs"
            ? { kind, instance_id: instanceId, world_id: world.trim() }
            : {
                kind: kind as "mods" | "shader_packs" | "resource_packs",
                instance_id: instanceId,
              };
        const response = await gateway.install({
          instance_id: instanceId,
          project_id: chosen.project_id,
          game_version: version,
          ...(loader ? { loader } : {}),
          file_id: chosen.file_id,
          expected_sha1: hash,
          target,
        });
        setNotice(
          response.reused
            ? "已安装，已复用相同文件。"
            : "安装完成，已记录受管文件。",
        );
      }
    });
  }
  return (
    <section aria-label="资源目录" className="resource-workspace">
      {packDraft && (
        <p role="status">
          整合包实例已创建；本页重试将继续该实例。也可从实例页继续安装。
        </p>
      )}
      {pack ? (
        <>
          <p>整合包默认创建新实例；实际游戏版本与组件由包清单决定。</p>
          <label className="field">
            游戏版本筛选
            <input
              value={version}
              disabled={busy}
              onChange={(e) => {
                setVersion(e.target.value);
                setOffset(0);
              }}
              placeholder="输入精确版本后查看匹配文件"
            />
          </label>
          <label className="field">
            新实例名称（可选）
            <input
              value={name}
              disabled={busy}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
        </>
      ) : (
        <p>
          目标：{targetName ?? "请选择实例"} · {version} {loader ?? ""}
        </p>
      )}
      {category === "datapack" && (
        <label className="field">
          目标世界
          <select
            aria-label="目标世界"
            value={world}
            disabled={busy}
            onChange={(e) => {
              setWorld(e.target.value);
              setSelected("");
            }}
          >
            <option value="">
              {worlds.length
                ? "选择要安装数据包的世界"
                : "此实例还没有世界，请先在游戏中创建"}
            </option>
            {worlds.map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
          </select>
          <small>写入所选世界；正在运行的实例需先退出。</small>
        </label>
      )}
      {!pack && !targetName && (
        <p className="resource-help" role="status">
          先选择目标实例，才能查找适合它的资源。还没有实例？
          <a className="text-button" href="#download?category=game">
            下载游戏
          </a>
        </p>
      )}
      <label className="field">
        搜索资源
        <input
          type="search"
          value={search}
          disabled={busy || (!pack && !targetName)}
          onChange={(e) => {
            setSearch(e.target.value);
            setOffset(0);
          }}
        />
      </label>
      {loading && <p role="status">正在查询…</p>}
      {error && (
        <p role="alert" className="inline-error">
          {error}{" "}
          <button
            className="button"
            disabled={busy}
            onClick={() => setReload((v) => v + 1)}
          >
            重新查询
          </button>
        </p>
      )}
      {notice && <p role="status">{notice}</p>}
      {projects?.items.map((p) => (
        <article className="resource-project" key={p.source_id + p.project_id}>
          <h3>{p.title}</h3>
          <p>{p.summary}</p>
          <button
            className="button"
            disabled={busy || !version}
            aria-pressed={project === p.project_id}
            onClick={() => setProject(p.project_id)}
          >
            查看兼容文件
          </button>
        </article>
      ))}
      {projects && !projects.items.length && (
        <p>{projects.empty_reason ?? "没有匹配的资源"}</p>
      )}
      {projects && (
        <div>
          <button
            className="button"
            disabled={busy || offset === 0}
            onClick={() => setOffset((v) => Math.max(0, v - 20))}
          >
            上一页
          </button>
          <button
            className="button"
            disabled={busy || !projects.page.has_more}
            onClick={() => setOffset((v) => v + 20)}
          >
            下一页
          </button>
        </div>
      )}
      {files?.failures?.map((f, i) => (
        <p role="alert" key={i}>
          {f.message}
        </p>
      ))}
      {files && !files.files.length && (
        <p>{files.empty_reason ?? "没有兼容文件"}</p>
      )}
      {files?.files.map((file) => (
        <article
          className="resource-file"
          key={file.file_id}
          data-selected={selected === file.file_id}
        >
          <label>
            <input
              type="radio"
              name="resource-file"
              disabled={busy}
              checked={selected === file.file_id}
              onChange={() => setSelected(file.file_id)}
            />
            {file.file_name}
          </label>
          <p>
            {availabilityLabel[file.availability]} ·{" "}
            {file.release_channel ?? "发行文件"}
            {file.size_bytes
              ? ` · ${(file.size_bytes / 1048576).toFixed(1)} MB`
              : ""}
          </p>
          <details className="resource-file-details">
            <summary>来源与校验信息</summary>
            <p>
              {file.source_id} · {file.checksum.algorithm}:{" "}
              <code>{file.checksum.value}</code>
            </p>
          </details>
          <ul>
            {file.dependencies?.map((d, i) => (
              <li key={i}>
                {
                  {
                    required: "必需依赖",
                    optional: "可选依赖",
                    incompatible: "互斥依赖",
                    embedded: "内含",
                  }[d.kind]
                }
                ：{d.project_id}
              </li>
            ))}
          </ul>
        </article>
      ))}
      {chosen && (
        <button
          className="button button-primary"
          disabled={
            busy ||
            (!pack && !targetName) ||
            (category === "datapack" && !world.trim())
          }
          onClick={() => void install()}
        >
          {busy ? "正在安装…" : pack ? "下载整合包并安装" : "安装所选文件"}
        </button>
      )}
      {!pack && (
        <>
          <h3 className="resource-installed-heading">
            此实例的受管内容 <span>{receipts.length}</span>
          </h3>
          {!receipts.length && (
            <p className="resource-empty">
              还没有通过启动器安装的资源。已有的个人文件会保留。
            </p>
          )}
          {receipts.map((r) => (
            <article className="resource-installed" key={r.receipt_id}>
              <strong>{r.file_name}</strong>
              <p>
                {r.enabled
                  ? category === "mod"
                    ? "已启用"
                    : "文件已就绪"
                  : "已停用"}{" "}
                · {r.relative_path}
              </p>
              <button
                className="button"
                disabled={busy}
                onClick={() =>
                  void operate(async () => {
                    await gateway.toggle({
                      instance_id: instanceId,
                      receipt_id: r.receipt_id,
                      enabled: !r.enabled,
                    });
                  })
                }
              >
                {r.enabled ? "停用" : "启用"}
              </button>
              <button
                className="button"
                disabled={busy}
                onClick={() =>
                  void operate(async () => {
                    await gateway.remove({
                      instance_id: instanceId,
                      receipt_id: r.receipt_id,
                    });
                  })
                }
              >
                移除
              </button>
            </article>
          ))}
        </>
      )}
      {category === "shader" && (
        <p className="resource-help">
          文件下载到光影文件夹后，需在游戏内用兼容的 Iris、Oculus 或 OptiFine
          选择启用；下载完成不代表光影引擎已经安装。
        </p>
      )}
      {category === "resourcepack" && (
        <p className="resource-help">
          下载后请在游戏的“资源包”设置中选择启用。
        </p>
      )}
      {pack && (
        <details>
          <summary>导入本地 .mrpack</summary>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void operate(async () => {
                const result = await nativeInstanceStore.importAndInstall(
                  path.trim(),
                );
                onOpenJob(result.jobId);
              });
            }}
          >
            <label className="field">
              整合包本地路径
              <input
                required
                value={path}
                disabled={busy}
                onChange={(e) => setPath(e.target.value)}
              />
            </label>
            <button className="button" disabled={busy || !path.trim()}>
              导入并安装
            </button>
          </form>
        </details>
      )}
    </section>
  );
}

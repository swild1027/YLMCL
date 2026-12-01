import VersionFacts from "../components/VersionFacts";
import {invoke} from "@tauri-apps/api/core";
import {useWorkspace} from "../lib/personalWorkspace";
import JavaPathField from "../components/JavaPathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { useEffect, useState, type RefObject } from "react";
import { ArrowUpRight, Download } from "lucide-react";
import Dialog from "../components/Dialog";
import {
  availabilityLabel,
  type ResourceFile,
  type ResourceProject,
} from "../lib/acquisition";
import { downloadHash } from "../lib/downloadCenter";
import { getErrorMessage } from "../lib/gateway";
import { backgroundDownload } from "../lib/nativeTransferActivity";
import {
  nativeInstanceStore,
  useNativeInstances,
} from "../lib/nativeInstanceStore";
import {
  nativeResourceGateway as gateway,
  type ResourceTarget,
} from "../lib/nativeResourceGateway";
import { loaderLabel, sourceLabel } from "../lib/resourcePresentation";
import type { PackDraft, ResourceCategory } from "./NativeResourceSearch";

const targetKinds = {
  mod: "mods",
  shader: "shader_packs",
  resourcepack: "resource_packs",
} as const;

function Worlds({
  instanceId,
  world,
  onChange,
}: {
  instanceId: string;
  world: string;
  onChange: (world: string) => void;
}) {
  const [worlds, setWorlds] = useState<string[] | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    void gateway
      .worlds(instanceId)
      .then((items) => {
        if (active) setWorlds(items);
      })
      .catch((cause) => {
        if (active) setError(getErrorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [instanceId, attempt]);
  return (
    <div className="resource-worlds">
      <label className="field">
        目标世界
        <select
          value={world}
          disabled={!worlds?.length}
          onChange={(event) => onChange(event.target.value)}
        >
          <option value="">
            {error
              ? "读取失败"
              : worlds === null
                ? "正在读取世界…"
                : worlds.length
                  ? "选择一个世界"
                  : "没有可用的世界"}
          </option>
          {worlds?.map((entry) => (
            <option key={entry}>{entry}</option>
          ))}
        </select>
      </label>
      {error && (
        <p role="alert">
          无法读取世界：{error}{" "}
          <button
            type="button"
            className="button"
            onClick={() => {
              setError("");
              setAttempt(attempt + 1);
            }}
          >
            重试
          </button>
        </p>
      )}
      {worlds?.length === 0 && (
        <p className="resource-note">
          先进入该实例创建一个世界，再回来安装数据包。
        </p>
      )}
    </div>
  );
}

export default function ResourceDownloadDialog({
  project,
  file,
  category,
  game,
  instanceId,
  packDraft,
  onClose,
  onInstalled,
  onOpenJob,
}: {
  project: ResourceProject;
  file: ResourceFile;
  category: ResourceCategory;
  game: string;
  instanceId: string;
  packDraft: RefObject<PackDraft | null>;
  onClose: () => void;
  onInstalled: (message: string, receipt: import("../lib/nativeResourceGateway").ResourceReceipt) => void;
  onOpenJob: (id: string) => void;
}) {
  const {
    instances,
    selectedInstanceId,
    loading,
    error: instanceError,
  } = useNativeInstances();
  const isPack = category === "modpack";
  const isData = category === "datapack";
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [targetChoice, setTargetChoice] = useState("");
  const [world, setWorld] = useState("");
  const title = project.localized_title ?? project.title;
  const {naming}=useWorkspace();
  const [planned,setPlanned]=useState("");
  useEffect(()=>{let live=true;setPlanned("");if(!isPack&&naming!=="original")invoke<string>("resource_install_name",{original:file.file_name,label:{title,suffix:naming==="suffix"},dataPack:isData}).then(n=>{if(live)setPlanned(n)},e=>{if(live)setError(getErrorMessage(e))});return()=>{live=false}},[file.file_name,naming,title,isData,isPack]);
  const [name, setName] = useState(`${title} ${file.version_number ?? game}`);
  const [installerJava, setInstallerJava] = useState("");
  const hasInstaller =
    isPack &&
    file.loaders?.some((loader) => loader === "forge" || loader === "neoforge");
  const targets = isPack
    ? []
    : instances.filter((entry) => {
        if (
          !entry.installed ||
          !entry.components.some(
            (item) => item.id === "game" && item.version === game,
          )
        )
          return false;
        return (
          category !== "mod" ||
          entry.components.some(
            (item) => item.id !== "game" && file.loaders?.includes(item.id),
          )
        );
      });
  const requestedInstance = targetChoice || instanceId;
  const target = requestedInstance
    ? targets.find((entry) => entry.id === requestedInstance)
    : targets.find((entry) => entry.id === selectedInstanceId) ??
      (targets.length === 1 ? targets[0] : undefined);
  // Source compatibility is a declaration. AppService validates installation
  // against the instance and the current file, including dependencies.
  const downloadable =
    file.availability === "supported" ||
    file.availability === "compatibility_unknown";
  const canDownload =
    downloadable &&
    (isPack ? Boolean(name.trim()) : Boolean(target && (!isData || world)));
  const packKey = JSON.stringify([
    file.source_id,
    file.project_id,
    file.file_id,
    name.trim(),
  ]);
  const resuming = isPack && packDraft.current?.key === packKey;
  const dependencies =
    file.dependencies?.filter((dependency) => dependency.kind !== "embedded") ??
    [];

  async function download() {
    if (busy || !canDownload) return;
    setBusy(true);
    setError("");
    try {
      const expected_sha1 =
        file.checksum?.algorithm.toLowerCase() === "sha1"
          ? file.checksum.value
          : undefined;
      if (isPack) {
        const result = await gateway.pack(
          {
            source: file.source_id,
            project_id: file.project_id,
            file_id: file.file_id,
            name: name.trim(),
            expected_sha1,
          },
          installerJava.trim() || undefined,
        );
        void nativeInstanceStore.refresh().catch(() => {});
        packDraft.current = null;
        onOpenJob(result.task_id);
        return;
      }
      if (!target) return;
      const destination: ResourceTarget = isData
        ? { kind: "data_packs", instance_id: target.id, world_id: world }
        : { kind: targetKinds[category], instance_id: target.id };
      const response = await gateway.install({
        ...(naming==="original"?{}:{file_label:{title,suffix:naming==="suffix"}}),
        source: file.source_id,
        instance_id: target.id,
        project_id: file.project_id,
        game_version: game,
        loader:
          category === "mod"
            ? target.components.find((entry) => entry.id !== "game")?.id
            : undefined,
        file_id: file.file_id,
        expected_sha1,
        target: destination,
      });
      if(response.receipt.instance_id!==target.id) throw new Error("安装收据与所选实例不一致，请在下载任务中核对结果。");
      onInstalled(
        response.reused
          ? `已安装，已复用「${response.receipt.file_name}」。`
          : `已将「${response.receipt.file_name}」安装到「${isData ? world : target.name}」。`,
        response.receipt,
      );
    } catch (cause) {
      if (isPack) void nativeInstanceStore.refresh().catch(() => {});
      throw cause;
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog title={isPack ? "下载整合包" : "确认下载"} onClose={onClose}>
      <form
        className="form-stack resource-confirm"
        onSubmit={(event) => {
          event.preventDefault();
          backgroundDownload(download);
          onClose();
        }}
      >
        <div className="resource-confirm-item">
          <strong>{title}</strong>
          {planned&&<p className="version-path">新文件名：{planned}（已安装的文件保留原名）</p>}
          <p>
            {file.version_name || file.version_number || file.file_name} ·
            Minecraft {game}
          </p>
          <VersionFacts
            published={file.published_at}
            channel={file.release_channel}
          />
        </div>
        {isPack && downloadable && (
          <label className="field">
            版本名称
            <input
              autoFocus
              required
              value={name}
              disabled={busy}
              onChange={(event) => setName(event.target.value)}
            />
            <small>这个名称会显示在你的游戏实例中。</small>
          </label>
        )}
        {hasInstaller && downloadable && (
          <JavaPathField
            purpose="installer"
            label="安装器 Java"
            value={installerJava}
            onChange={setInstallerJava}
            choose={nativeVersions.chooseJava}
            placeholder="选择 Java，或粘贴路径"
            disabled={busy}
          />
        )}
        {!isPack && downloadable && (
          <>
            {targets.length > 0 ? (
              <label className="field">
                目标实例
                <select
                  value={target?.id ?? ""}
                  disabled={busy}
                  onChange={(event) => {
                    setTargetChoice(event.target.value);
                    setWorld("");
                  }}
                >
                  {!target && (
                    <option value="" disabled>
                      选择一个已安装实例
                    </option>
                  )}
                  {targets.map((entry) => {
                    const loader = entry.components.find(
                      (component) => component.id !== "game",
                    );
                    return (
                      <option key={entry.id} value={entry.id}>
                        {entry.name}
                        {loader ? " · " + loaderLabel(loader.id) : ""}
                      </option>
                    );
                  })}
                </select>
              </label>
            ) : loading ? (
              <p className="resource-note" role="status">
                正在读取实例…
              </p>
            ) : instanceError ? (
              <p role="alert">无法读取实例：{instanceError}</p>
            ) : (
              <p className="resource-note">
                还没有适配 Minecraft {game}
                {category === "mod" && file.loaders?.length
                  ? " / " + file.loaders.map(loaderLabel).join("、")
                  : ""}{" "}
                的已安装实例。{" "}
                <a href={"#" + downloadHash("game")} onClick={onClose}>
                  去安装游戏
                </a>
              </p>
            )}
            {isData && target && (
              <fieldset disabled={busy} className="world-fieldset">
                <Worlds
                  key={target.id}
                  instanceId={target.id}
                  world={world}
                  onChange={setWorld}
                />
              </fieldset>
            )}
          </>
        )}
        {dependencies.some(d => d.kind === "required" || d.kind === "incompatible") && (
          <p className="resource-note">作者声明了{[dependencies.some(d => d.kind === "required") && "必需前置", dependencies.some(d => d.kind === "incompatible") && "不兼容项目"].filter(Boolean).join("和")}，请在安装前核对。</p>
        )}
        {dependencies.length > 0 && (
          <details className="resource-dependencies">
            <summary>查看项目依赖（{dependencies.length}）</summary>
            <ul>
              {dependencies.map((entry, index) => (
                <li key={index}>
                  {entry.kind === "incompatible"
                    ? "不兼容项目"
                    : entry.kind === "required"
                      ? "必需依赖"
                      : "可选依赖"}
                  ：{entry.project_id}
                </li>
              ))}
            </ul>
          </details>
        )}
        {!downloadable && (
          <p className="resource-note">
            {file.availability === "source_restricted"
              ? "来源未开放此版本的第三方下载，可以去项目页面查看。"
              : availabilityLabel[file.availability]}
          </p>
        )}
        {resuming && (
          <p className="resource-note" role="status">
            实例已创建，继续会从游戏安装开始。
          </p>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        <div className="resource-confirm-actions">
          <button className="button" type="button" onClick={e=>e.currentTarget.closest("dialog")?.requestClose()}>
            {downloadable ? "取消" : "关闭"}
          </button>
          {downloadable && (
            <button
              className="button button-primary"
              type="submit"
              disabled={busy || !canDownload}
            >
              <Download size={16} aria-hidden="true" />
              {busy
                ? "处理中…"
                : resuming
                  ? "继续安装"
                  : isPack
                    ? "下载整合包并安装"
                    : "开始下载"}
            </button>
          )}
          {!downloadable && project.project_url && (
            <button
              className="button button-primary"
              type="button"
              onClick={() => {
                const url = project.project_url;
                if (url)
                  void import("@tauri-apps/plugin-opener")
                    .then(({ openUrl }) => openUrl(url))
                    .catch((cause) => setError(getErrorMessage(cause)));
              }}
            >
              查看 {sourceLabel(project.source_id)}
              <ArrowUpRight size={15} aria-hidden="true" />
            </button>
          )}
        </div>
      </form>
    </Dialog>
  );
}

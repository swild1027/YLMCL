import benchImage from "../assets/covers/crafting_table.png";
import JavaPathField from "./JavaPathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { useRef, useState } from "react";
import {
  nativeAcquisitionGateway,
  type CreateAndInstallRequest,
} from "../lib/nativeAcquisitionGateway";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";
import { downloadTaskHash } from "../lib/downloadCenter";
import { loaderLabel } from "../lib/resourcePresentation";

const draftKey = "ylmcl:acquisition-draft";
function restoreDraft(): CreateAndInstallRequest | null {
  try {
    const draft = JSON.parse(localStorage.getItem(draftKey) || "null");
    return typeof draft?.dedupe_key === "string" &&
      typeof draft.instance?.name === "string" &&
      typeof draft.instance?.version === "string"
      ? draft
      : null;
  } catch {
    return null;
  }
}

export default function NativeAcquireForm({
  version,
  componentId,
  componentVersion,
  onOpenJob,
  blockedReason,
}: {
  version: string;
  componentId: string;
  componentVersion: string;
  onOpenJob: (id: string) => void;
  blockedReason?: string;
}) {
  const [edits, setEdits] = useState(
    new Map<string, { name?: string; java: string }>(),
  );
  const { name, java } = edits.get(version) ?? { java: "" };
  const suggestedName = (
    `Minecraft ${version}` +
    (componentId ? ` · ${loaderLabel(componentId)}` : "")
  )
    .slice(0, 48)
    .trimEnd();
  const update = (patch: Partial<{ name: string; java: string }>) =>
    setEdits((old) =>
      new Map(old).set(version, {
        ...(old.get(version) ?? { java: "" }),
        ...patch,
      }),
    );
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [savedDraft, setDraft] = useState(restoreDraft);
  // Do not overwrite a pending confirmation just because the player browsed another version.
  const draft = savedDraft;
  const blocked = !draft && (!version || Boolean(blockedReason));
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [error, setError] = useState("");
  const [submitted, setSubmitted] = useState<{
    name: string;
    id: string;
    version: string;
    componentId: string;
    componentVersion: string;
  } | null>(null);
  if (
    !draft &&
    submitted &&
    (!version ||
      (submitted.version === version &&
        submitted.componentId === componentId &&
        submitted.componentVersion === componentVersion))
  )
    return (
      <section
        className="journey-result acquire-confirmation"
        aria-label="已提交安装"
      >
        <div>
          <small>
            Minecraft {submitted.version} ·{" "}
            {submitted.componentId
              ? submitted.componentId + " " + submitted.componentVersion
              : "原版"}
          </small>
          <h3 role="status">已提交「{submitted.name}」的安装任务。</h3>
          <p>可以继续浏览。安装成功后，从这条任务启动新实例。</p>
        </div>
        <div className="journey-actions">
          <a
            className="button button-primary"
            href={"#" + downloadTaskHash(submitted.id)}
          >
            查看下载任务
          </a>
          <button
            type="button"
            className="text-button"
            onClick={() => setSubmitted(null)}
          >
            继续创建实例
          </button>
        </div>
      </section>
    );
  if (!version && !draft) return null;
  return (
    <form
      className="form-stack acquire-journey"
      onSubmit={async (event) => {
        event.preventDefault();
        if (blocked || lock.current) return;
        lock.current = true;
        setBusy(true);
        setError("");
        setSubmitted(null);
        try {
          const request = draft ?? {
            dedupe_key: crypto.randomUUID(),
            ...(java.trim() ? { installer_java: java.trim() } : {}),
            instance: {
              name: name?.trim() || suggestedName,
              version,
              ...(componentId
                ? {
                    components: [
                      { id: componentId, version: componentVersion },
                    ],
                  }
                : {}),
            },
          };
          // Only the confirmation draft is persisted here; job truth stays in AppService.
          localStorage.setItem(draftKey, JSON.stringify(request));
          setDraft(request);
          const result = await nativeAcquisitionGateway.submit(request);
          localStorage.removeItem(draftKey);
          setDraft(null);
          update({ name: undefined, java: "" });
          setSubmitted({
            name: request.instance.name,
            id: result.job_id,
            version: request.instance.version,
            componentId: request.instance.components?.[0]?.id ?? "",
            componentVersion: request.instance.components?.[0]?.version ?? "",
          });
          void nativeInstanceStore.refresh().catch(() => {});
          onOpenJob(result.job_id);
        } catch (cause) {
          setError(getErrorMessage(cause));
        } finally {
          lock.current = false;
          setBusy(false);
        }
      }}
    >
      <header className="install-bench-heading journey-plan">
        <img src={benchImage} width={36} height={36} alt="" />
        <div>
          <h3>安装方案</h3>
          <p>{draft ? "待继续的安装" : componentId ? loaderLabel(componentId) + " · " + componentVersion : "原版 · 不安装加载器"} · {draft?.instance.version ?? version}</p>
        </div>
      </header>
      {draft ? (
        <>
          <p>
            已保留确认：{draft.instance.name} · {draft.instance.version}
            {draft.instance.components
              ?.map((c) => " · " + c.id + " " + c.version)
              .join("")}
            。继续将复用同一实例与安装请求。
          </p>
          <button
            type="button"
            className="button"
            disabled={busy}
            onClick={() => {
              try {
                localStorage.removeItem(draftKey);
                setDraft(null);
                setError("");
              } catch (cause) {
                setError(getErrorMessage(cause));
              }
            }}
          >
            开始新的安装
          </button>
        </>
      ) : (
        <>
          <label className="field">
            实例名称（可选）
            <input
              maxLength={48}
              placeholder={suggestedName}
              value={name ?? suggestedName}
              disabled={busy}
              onChange={(e) => update({ name: e.target.value })}
            />
          </label>
          <details
            className="acquisition-advanced"
            onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}
          >
            <summary>高级选项</summary>
            {advancedOpen && (
              <JavaPathField
                purpose="installer"
                label="安装器 Java（可选）"
                value={java}
                onChange={(java) => update({ java })}
                choose={nativeVersions.chooseJava}
                hint="仅用于需要 Java 的安装器，不会更改游戏启动时使用的 Java。"
                placeholder="按安装要求选择 Java"
                disabled={busy}
              />
            )}
          </details>
          <button type="button" className="text-button install-customize" onClick={() => document.getElementById("loader-heading")?.focus()}>选择模组加载器</button>
          <small className="install-after">安装后从游戏库手动启动</small>
        </>
      )}
      {error && (
        <p role="alert" className="inline-error">
          {error}
        </p>
      )}
      {!draft && blockedReason && (
        <p role="status" className="muted">
          {blockedReason}
        </p>
      )}
      <button className="button button-primary" disabled={busy || blocked}>
        {busy ? "正在提交…" : draft ? "继续安装" : "下载并安装"}
      </button>
    </form>
  );
}

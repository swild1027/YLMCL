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
  disabled = false,
}: {
  version: string;
  componentId: string;
  componentVersion: string;
  onOpenJob: (id: string) => void;
  disabled?: boolean;
}) {
  const [name, setName] = useState("");
  const [java, setJava] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [savedDraft, setDraft] = useState(restoreDraft);
  const component = savedDraft?.instance.components?.[0];
  const draft =
    savedDraft &&
    (!version ||
      (savedDraft.instance.version === version &&
        (component?.id ?? "") === componentId &&
        (component?.version ?? "") === componentVersion))
      ? savedDraft
      : null;
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [error, setError] = useState("");
  const [submitted, setSubmitted] = useState<{ name: string; id: string } | null>(null);
  const confirmation = submitted && (
    <div className="button-group acquire-confirmation">
      <p className="inline-success" role="status">已提交「{submitted.name}」的安装任务。</p>
      <a className="button" href={"#" + downloadTaskHash(submitted.id)}>查看下载任务</a>
    </div>
  );
  if (!version && !draft) return confirmation || null;
  return (
    <form
      className="form-stack"
      onSubmit={async (event) => {
        event.preventDefault();
        if (disabled || lock.current) return;
        lock.current = true;
        setBusy(true);
        setError("");
        setSubmitted(null);
        try {
          const request = draft ?? {
            dedupe_key: crypto.randomUUID(),
            instance: {
              name: name.trim(),
              version,
              ...(java.trim() ? { java: java.trim() } : {}),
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
          setName("");
          setJava("");
          setSubmitted({ name: request.instance.name, id: result.job_id });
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
      {draft ? (
        <>
          <p>
            已保留确认：{draft.instance.name} · {draft.instance.version}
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
            实例名称
            <input
              required
              maxLength={48}
              placeholder={version ? `例如：${version} 生存` : "先选择游戏版本"}
              value={name}
              disabled={busy}
              onChange={(e) => setName(e.target.value)}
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
                onChange={setJava}
                choose={nativeVersions.chooseJava}
                placeholder="按安装要求选择 Java"
                disabled={busy}
              />
            )}
          </details>
          <p>
            {version || "请选择游戏版本"} ·{" "}
            {componentId ? `${componentId} ${componentVersion}` : "原版"}
          </p>
        </>
      )}
      {error && (
        <p role="alert" className="inline-error">
          {error}
        </p>
      )}
      <button
        className="button button-primary"
        disabled={disabled || busy || (!draft && (!version || !name.trim()))}
      >
        {busy ? "正在提交…" : draft ? "继续安装" : "下载并安装"}
      </button>
      {confirmation}
    </form>
  );
}

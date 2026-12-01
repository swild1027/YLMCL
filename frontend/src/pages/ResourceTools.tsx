import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./download-center.css";
import Dialog from "../components/Dialog";
import PackDownloadEstimate from "../components/PackDownloadEstimate";
import PathField from "../components/PathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeInstanceStore,
  useNativeInstances,
} from "../lib/nativeInstanceStore";
import {
  nativeResourceGateway as gateway,
  type ResourceReceipt,
} from "../lib/nativeResourceGateway";

export function InstalledResourceDialog({
  instanceId,
  receiptId,
  onClose,
}: {
  instanceId: string;
  receiptId?: string;
  onClose: () => void;
}) {
  const { instances, selectedInstanceId, loading, error } =
    useNativeInstances();
  const [target, setTarget] = useState("");
  const choices = instances.filter((entry) => entry.installed);
  const requested = target || instanceId;
  const id = requested
    ? choices.find((entry) => entry.id === requested)?.id
    : (choices.find((entry) => entry.id === selectedInstanceId)?.id ??
      choices[0]?.id);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog title="已安装资源" onClose={onClose} wide>
      <div className="form-stack resource-confirm">
        {id ? (
          <>
            <label className="field">
              目标实例
              <select
                value={id}
                onChange={(event) => setTarget(event.target.value)}
                disabled={busy}
              >
                {choices.map((entry) => (
                  <option value={entry.id} key={entry.id}>
                    {entry.name}
                  </option>
                ))}
              </select>
            </label>
            <ManagedResources
              key={id}
              instanceId={id}
              receiptId={id === instanceId ? receiptId : undefined}
              busy={busy}
              setBusy={setBusy}
            />
          </>
        ) : error ? (
          <p role="alert">无法读取实例：{error}</p>
        ) : requested && !loading && choices.length ? (
          <label className="field">
            原实例当前不可用，请重新选择
            <select
              value=""
              onChange={(event) => setTarget(event.target.value)}
            >
              <option value="" disabled>
                选择实例
              </option>
              {choices.map((entry) => (
                <option value={entry.id} key={entry.id}>
                  {entry.name}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <p className="resource-note" role="status">
            {loading ? "正在读取实例…" : "还没有已安装的游戏实例。"}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function ReceiptFileCheck({ receipt }: { receipt: ResourceReceipt }) {
  const [status, setStatus] = useState("正在比对磁盘文件与安装收据…");
  const [retry, refresh] = useState(0);
  useEffect(() => {
    let active = true;
    setStatus("正在比对磁盘文件与安装收据…");
    const messages = {
      verified: "文件大小和摘要与收据一致。",
      modified: "磁盘文件已改变，与本次安装的内容不一致。",
      missing: "磁盘上未找到收据中的文件。",
      placement_mismatch: "文件位置与收据中的启停状态不一致。",
    };
    invoke<keyof typeof messages>("check_resource_file", {
      request: {
        instance_id: receipt.instance_id,
        receipt_id: receipt.receipt_id,
      },
    }).then(
      (result) => {
        if (active) setStatus(messages[result] ?? "没有收到可识别的核对结果。");
      },
      (cause) => {
        if (active) setStatus(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [
    receipt.instance_id,
    receipt.receipt_id,
    receipt.enabled,
    receipt.sha1,
    retry,
  ]);
  return (
    <div className="receipt-file-check">
      <span role="status">{status}</span>
      <button
        type="button"
        className="text-button"
        onClick={() => refresh((n) => n + 1)}
      >
        重新核对
      </button>
    </div>
  );
}

function ManagedResources({
  instanceId,
  receiptId,
  busy,
  setBusy,
}: {
  instanceId: string;
  receiptId?: string;
  busy: boolean;
  setBusy: (value: boolean) => void;
}) {
  const [receipts, setReceipts] = useState<ResourceReceipt[] | null>(null);
  const [error, setError] = useState("");
  const [removing, setRemoving] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let active = true;
    void gateway
      .installed(instanceId)
      .then((result) => {
        if (active) setReceipts(result.receipts ?? []);
      })
      .catch((cause) => {
        if (active) setError(getErrorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [instanceId, retry]);
  async function change(receipt: ResourceReceipt, remove: boolean) {
    setBusy(true);
    setError("");
    try {
      const request = {
        instance_id: instanceId,
        receipt_id: receipt.receipt_id,
      };
      if (remove) {
        const result = await gateway.remove(request);
        setReceipts(result.receipts ?? []);
        setRemoving("");
      } else {
        const result = await gateway.toggle({
          ...request,
          enabled: !receipt.enabled,
        });
        setReceipts(
          (items) =>
            items?.map((item) =>
              item.receipt_id === result.receipt_id ? result : item,
            ) ?? [],
        );
      }
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  const focused = receiptId
    ? receipts?.find((r) => r.receipt_id === receiptId)
    : undefined;
  const rows = focused
    ? [focused, ...receipts!.filter((r) => r !== focused)]
    : receipts;
  return (
    <>
      {error && (
        <p role="alert" className="inline-error">
          {error}
          {receipts === null && (
            <>
              {" "}
              <button
                className="button"
                onClick={() => {
                  setError("");
                  setRetry(retry + 1);
                }}
              >
                重试
              </button>
            </>
          )}
        </p>
      )}
      {!error && receipts === null && (
        <p className="resource-note" role="status">
          正在读取已安装资源…
        </p>
      )}
      {receipts?.length === 0 && !receiptId && (
        <p className="resource-note">
          这个实例还没有通过启动器安装的社区资源。
        </p>
      )}
      {receipts &&
        receiptId &&
        !receipts.some((r) => r.receipt_id === receiptId) && (
          <p role="status">此实例中已找不到本次安装记录，文件可能已被移除。</p>
        )}
      {Boolean(receipts?.length) && (
        <ul className="managed-resource-list">
          {rows?.map((receipt) => (
            <li
              key={receipt.receipt_id}
              data-received={receipt.receipt_id === receiptId || undefined}
            >
              <div>
                {receipt.receipt_id === receiptId && (
                  <small className="journey-mark">本次安装</small>
                )}
                <strong>{receipt.file_name}</strong>
                <p>
                  {receipt.enabled ? "登记位置" : "停用位置"} ·{" "}
                  {receipt.relative_path}
                  {receipt.enabled ? "" : ".disabled"}
                </p>
                {receipt.receipt_id === receiptId && (
                  <ReceiptFileCheck receipt={receipt} />
                )}
              </div>
              <div className="managed-resource-actions">
                {removing === receipt.receipt_id ? (
                  <>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => setRemoving("")}
                    >
                      取消
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => void change(receipt, true)}
                    >
                      确认移除
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => void change(receipt, false)}
                    >
                      {receipt.enabled ? "停用" : "启用"}
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => setRemoving(receipt.receipt_id)}
                    >
                      移除
                    </button>
                  </>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

export function ImportLocalPack({
  onClose,
  onOpenJob,
  initialPath = "",
  onBusy,
}: {
  onClose: () => void;
  onOpenJob: (id: string) => void;
  initialPath?: string;
  onBusy?: (busy: boolean) => void;
}) {
  const [path, setPath] = useState(initialPath);
  const [keep, setKeep] = useState(false);
  const [estimate, setEstimate] = useState("");
  useEffect(() => {
    setKeep(false);
    setEstimate("");
    if (!path.trim()) return;
    let active = true;
    const timer = setTimeout(() => {
      void invoke<{ archive_bytes: number; declared_bytes: number | null }>(
        "pack_reserve_estimate",
        { path: path.trim() },
      ).then(
        (size) => {
          if (!active) return;
          const mib = (bytes: number) =>
            (bytes / 1048576).toLocaleString("zh-CN", {
              maximumFractionDigits: 1,
            });
          setEstimate(
            size.declared_bytes === null
              ? `原包 ${mib(size.archive_bytes)} MiB，另需保存的外链资源大小暂未知。`
              : `预计额外占用 ${mib(size.archive_bytes + size.declared_bytes)} MiB，实际大小按保存结果计算。`,
          );
        },
        () => {
          if (active) setEstimate("暂时无法估算额外空间。");
        },
      );
    }, 200);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [path]);
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function install() {
    if (busy) return;
    setError("");
    setBusy(true);
    onBusy?.(true);
    try {
      const result = await nativeInstanceStore.importAndInstall(
        path.trim(),
        name.trim() || undefined,
        keep,
      );
      onOpenJob(result.jobId);
      onClose();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
      onBusy?.(false);
    }
  }
  return (
    <Dialog title="导入本地整合包" onClose={onClose} busy={busy}>
      <form
        className="form-stack resource-confirm"
        onSubmit={(event) => {
          event.preventDefault();
          void install();
        }}
      >
        <PathField
          label="整合包文件"
          required
          value={path}
          onChange={setPath}
          choose={nativeVersions.chooseModpack}
          placeholder="选择或粘贴 .mrpack、.zip 或 .json 文件路径"
        />
        <label className="field">
          版本名称（可选）
          <input
            placeholder="留空使用整合包自带的名称"
            value={name}
            disabled={busy}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        {path.trim() && (
          <div className="form-stack">
            {/\.(?:mrpack|zip)$/i.test(path.trim()) && (
              <PackDownloadEstimate key={path.trim()} archive={path.trim()} />
            )}
            <label>
              <input
                type="checkbox"
                checked={keep}
                onChange={(e) => setKeep(e.target.checked)}
              />{" "}
              在本机保留原包和可核对的修复材料
            </label>
            <small>
              {estimate || "正在估算额外空间…"}{" "}
              以后即使原链接失效，也能补回留有副本的 Mod 和资源包。
            </small>
          </div>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
        <div className="resource-confirm-actions">
          <button
            className="button"
            type="button"
            onClick={(event) =>
              event.currentTarget.closest("dialog")?.requestClose()
            }
          >
            取消
          </button>
          <button
            className="button button-primary"
            type="submit"
            disabled={busy || !path.trim()}
          >
            {busy ? "正在导入…" : "导入并安装"}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

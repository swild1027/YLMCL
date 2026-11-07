import { useEffect, useState } from "react";
import Dialog from "../components/Dialog";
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
  onClose,
}: {
  instanceId: string;
  onClose: () => void;
}) {
  const { instances, selectedInstanceId, loading, error } =
    useNativeInstances();
  const [target, setTarget] = useState("");
  const choices = instances.filter((entry) => entry.installed);
  const id =
    [target, instanceId, selectedInstanceId].find((candidate) =>
      choices.some((entry) => entry.id === candidate),
    ) ?? choices[0]?.id;
  const [busy, setBusy] = useState(false);
  return (
    <Dialog title="已安装资源" onClose={onClose} wide dismissible={!busy}>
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
              busy={busy}
              setBusy={setBusy}
            />
          </>
        ) : error ? (
          <p role="alert">无法读取实例：{error}</p>
        ) : (
          <p className="resource-note" role="status">
            {loading ? "正在读取实例…" : "还没有已安装的游戏实例。"}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function ManagedResources({
  instanceId,
  busy,
  setBusy,
}: {
  instanceId: string;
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
      {receipts?.length === 0 && (
        <p className="resource-note">
          这个实例还没有通过启动器安装的社区资源。
        </p>
      )}
      {Boolean(receipts?.length) && (
        <ul className="managed-resource-list">
          {receipts?.map((receipt) => (
            <li key={receipt.receipt_id}>
              <div>
                <strong>{receipt.file_name}</strong>
                <p>
                  {receipt.enabled ? "已启用" : "已停用"} ·{" "}
                  {receipt.relative_path}
                </p>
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
}: {
  onClose: () => void;
  onOpenJob: (id: string) => void;
}) {
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function install() {
    setError("");
    setBusy(true);
    try {
      const result = await nativeInstanceStore.importAndInstall(
        path.trim(),
        name.trim() || undefined,
      );
      onClose();
      onOpenJob(result.jobId);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title="导入本地整合包" onClose={onClose} dismissible={!busy}>
      <form
        className="form-stack resource-confirm"
        onSubmit={(event) => {
          event.preventDefault();
          void install();
        }}
      >
        <label className="field">
          整合包文件路径
          <input
            autoFocus
            required
            placeholder="输入 .mrpack 文件的完整路径"
            value={path}
            disabled={busy}
            onChange={(event) => setPath(event.target.value)}
          />
        </label>
        <label className="field">
          版本名称（可选）
          <input
            placeholder="留空使用整合包自带的名称"
            value={name}
            disabled={busy}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
        <div className="resource-confirm-actions">
          <button
            className="button"
            type="button"
            onClick={onClose}
            disabled={busy}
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

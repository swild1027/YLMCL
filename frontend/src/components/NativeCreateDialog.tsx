import PathField from "./PathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { useEffect, useState } from "react";
import { Plus } from "lucide-react";
import Dialog from "./Dialog";
import { nativeTransport } from "../lib/tauriGateway";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";

type LoaderId = "" | "fabric" | "forge" | "neoforge";

export default function NativeCreateDialog({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const [version, setVersion] = useState("");
  const [versions, setVersions] = useState<string[]>([]);
  const [loader, setLoader] = useState<LoaderId>("");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [player, setPlayer] = useState("");
  const [java, setJava] = useState("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void nativeTransport
      .listVersions()
      .then((result) => {
        if (!active) return;
        const releases = result.versions
          .filter((item) => item.kind === "release")
          .map((item) => item.id);
        setVersions(releases);
        setVersion((current) => current || releases[0] || "");
        setLoading(false);
      })
      .catch((cause) => {
        if (active) {
          setError(
            `版本目录读取失败：${getErrorMessage(cause)}。仍可输入已知精确版本，创建后再检查安装能力。`,
          );
          setLoading(false);
        }
      });
    return () => {
      active = false;
    };
  }, []);
  return (
    <Dialog title="创建游戏实例" onClose={onClose} busy={busy}>
      <form
        className="dialog-body form-stack"
        onSubmit={(event) => {
          event.preventDefault();
          if (busy) return;
          setBusy(true);
          setError("");
          void nativeInstanceStore
            .create({
              name: name.trim(),
              version: version.trim(),
              ...(player.trim() ? { player_name: player.trim() } : {}),
              ...(java.trim() ? { java: java.trim() } : {}),
              ...(loader
                ? {
                    components: [{ id: loader, version: loaderVersion.trim() }],
                  }
                : {}),
            })
            .then(async (instance) => {
              await nativeInstanceStore.select(instance.id);
              onCreated(instance.id);
              onClose();
            })
            .catch((cause) => setError(getErrorMessage(cause)))
            .finally(() => setBusy(false));
        }}
      >
        <label className="field">
          实例名称
          <input
            autoFocus
            required
            maxLength={48}
            value={name}
            disabled={busy}
            onChange={(event) => setName(event.target.value)}
            placeholder="例如：我的生存世界"
          />
        </label>
        <label className="field">
          Minecraft 精确版本
          <input
            required
            list="native-release-versions"
            value={version}
            disabled={busy}
            onChange={(event) => setVersion(event.target.value)}
            placeholder={loading ? "正在读取官方版本目录…" : "例如 1.20.1"}
            aria-busy={loading}
          />
          <datalist id="native-release-versions">
            {versions.map((id) => (
              <option value={id} key={id} />
            ))}
          </datalist>
          <small>版本目录来自官方服务；这里不会用示例版本代替真实目录。</small>
        </label>
        <label className="field">
          组件
          <select
            value={loader}
            disabled={busy}
            onChange={(event) => setLoader(event.target.value as LoaderId)}
          >
            <option value="">原版</option>
            <option value="fabric">Fabric</option>
            <option value="forge">Forge</option>
            <option value="neoforge">NeoForge</option>
          </select>
        </label>
        {loader && (
          <label className="field">
            {loader} 精确版本
            <input
              required
              value={loaderVersion}
              disabled={busy}
              onChange={(event) => setLoaderVersion(event.target.value)}
            />
            <small>组件是否可安装由服务检查，界面不按名称假定兼容。</small>
          </label>
        )}
        <details>
          <summary>运行身份与 Java</summary>
          <div className="form-stack native-disclosure-body">
            <label className="field">
              离线玩家名称
              <input
                value={player}
                disabled={busy}
                onChange={(event) => setPlayer(event.target.value)}
                placeholder="Player"
              />
            </label>
            <PathField
              label="游戏 Java（可选）"
              value={java}
              onChange={setJava}
              choose={nativeVersions.chooseJava}
              placeholder="自动选择 Java"
              disabled={busy}
            />
          </div>
        </details>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        <footer className="dialog-footer">
          <button type="button" disabled={busy} className="button" onClick={e=>e.currentTarget.closest("dialog")?.requestClose()}>
            取消
          </button>
          <button
            className="button button-primary"
            disabled={
              busy ||
              !name.trim() ||
              !version.trim() ||
              Boolean(loader && !loaderVersion.trim())
            }
          >
            <Plus size={16} /> {busy ? "正在创建…" : "创建实例"}
          </button>
        </footer>
      </form>
    </Dialog>
  );
}

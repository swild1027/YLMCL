import { useRef, useState } from "react";
import { ExternalLink, FolderOpen, ImagePlus, RotateCcw } from "lucide-react";
import type { Account, PlayerSkin } from "../lib/types";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import { readSkinFile, resolveSkin, skinManagementTarget } from "../lib/skins";
import { openOfflineSkinFolder, openSkinWebsite } from "../lib/skinNavigation";

export default function SkinChangePanel({ account }: { account: Account }) {
  const { updateAccountSkin } = useLauncher("updateAccountSkin");
  const input = useRef<HTMLInputElement>(null);
  const [model, setModel] = useState<PlayerSkin["model"]>(
    resolveSkin(account).model,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const target = skinManagementTarget(account);
  async function perform(action: () => Promise<unknown>, success: string) {
    setError("");
    setMessage("");
    setBusy(true);
    try {
      await action();
      setMessage(success);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section
      className="skin-change-panel"
      aria-label={"更换 " + account.name + " 的皮肤"}
    >
      <h3>更换皮肤</h3>
      {target.kind === "folder" ? (
        <>
          <p>在此玩家的专属目录整理皮肤，选择 PNG 后即可更新人物和头像。</p>
          <code className="skin-directory">
            YLMCL-rust / skins / offline / {target.player}
          </code>
          <div className="button-group">
            <button
              className="button"
              disabled={busy}
              onClick={() =>
                void perform(
                  () => openOfflineSkinFolder(account),
                  "已打开此玩家的皮肤目录。",
                )
              }
            >
              <FolderOpen size={15} />
              打开皮肤文件夹
            </button>
            <button
              className="button button-primary"
              disabled={busy}
              onClick={() => input.current?.click()}
            >
              <ImagePlus size={15} />
              导入 PNG 皮肤
            </button>
          </div>
        </>
      ) : (
        <>
          <p>
            {account.type === "microsoft"
              ? "在 Minecraft 官方个人资料页更换 Java 皮肤。"
              : "前往该账号皮肤站的衣柜，上传或选择并应用皮肤。"}
          </p>
          <a
            className="button button-primary skin-provider-link"
            href={target.url}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(event) => {
              if ("__TAURI_INTERNALS__" in window) {
                event.preventDefault();
                void perform(
                  () => openSkinWebsite(account),
                  "已在浏览器打开皮肤管理页面。",
                );
              }
            }}
          >
            <ExternalLink size={15} />
            {account.type === "microsoft"
              ? "前往 Minecraft 皮肤设置"
              : "前往皮肤站衣柜"}
          </a>
          <small>
            网站更换后的自动同步等待真实账号服务接入。可导入本地文件预览外观，此操作不会上传到网站。
          </small>
          <button
            className="text-button"
            disabled={busy}
            onClick={() => input.current?.click()}
          >
            导入 PNG 作为预览
          </button>
        </>
      )}
      <input
        ref={input}
        type="file"
        className="sr-only"
        accept="image/png,.png"
        aria-label={"选择 " + account.name + " 的 PNG 皮肤"}
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file)
            void perform(async () => {
              const skin = await readSkinFile(file, model);
              await updateAccountSkin(account, skin);
            }, "已保存此账号的本地皮肤，人物与头像已同步。");
        }}
      />
      <label className="skin-model-field">
        手臂模型
        <select
          aria-label="皮肤手臂模型"
          value={model}
          disabled={busy}
          onChange={(event) => {
            const next = event.target.value as PlayerSkin["model"];
            setModel(next);
            if (account.skin)
              void perform(
                () =>
                  updateAccountSkin(account, {
                    ...resolveSkin(account),
                    model: next,
                  }),
                "手臂模型已更新。",
              );
          }}
        >
          <option value="classic">经典 · 4 像素</option>
          <option value="slim">纤细 · 3 像素</option>
        </select>
      </label>
      <p className="skin-file-help">
        支持 64×64、旧版 64×32
        PNG；帽子、衣服等外层会一同显示。仅保存到当前前端工作区。
      </p>
      {account.skin && (
        <button
          className="text-button"
          disabled={busy}
          onClick={() =>
            void perform(
              () => updateAccountSkin(account, null),
              "已恢复默认皮肤。",
            )
          }
        >
          <RotateCcw size={13} />
          恢复默认皮肤
        </button>
      )}
      {message && (
        <p className="inline-success" role="status">
          {message}
        </p>
      )}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

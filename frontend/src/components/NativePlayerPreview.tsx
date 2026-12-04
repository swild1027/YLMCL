import { useEffect, useRef, useState } from "react";
import { ExternalLink, ImagePlus } from "lucide-react";
import PlayerPreviewDialog from "./PlayerPreviewDialog";
import { useNativeAppearance } from "../lib/nativeAppearanceStore";
import {
  nativeAppearance,
  skinHistory,
  usesPreview,
  invalidateEquipped,
  setPreviewMode,
  appearanceTargetKey,
  type AppearanceTarget,
  type SkinModel,
} from "../lib/nativeAppearanceGateway";
import { nativeAccountKind } from "../lib/nativeAccountsGateway";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { readNativeSkin, ALEX_SKIN } from "../lib/skins";
import { openSkinWebsite } from "../lib/skinNavigation";
import { getErrorMessage } from "../lib/gateway";
import type { Account } from "../lib/types";

function SkinHistoryPanel() {
  const [enabled, setEnabled] = useState<boolean>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  return (
    <details
      onToggle={(event) => {
        if (!event.currentTarget.open || busy) return;
        setError("");
        void skinHistory
          .retention()
          .then(setEnabled, (cause) => setError(getErrorMessage(cause)));
      }}
    >
      <summary>皮肤历史</summary>
      <div className="form-stack">
        <label>
          <input
            type="checkbox"
            checked={enabled ?? false}
            disabled={busy || enabled === undefined}
            onChange={async (event) => {
              const next = event.target.checked;
              setBusy(true);
              setError("");
              try {
                await skinHistory.setRetention(next);
                setEnabled(next);
              } catch (cause) {
                setError(getErrorMessage(cause));
              } finally {
                setBusy(false);
              }
            }}
          />{" "}
          保留已同步的历史皮肤
        </label>
        <small>适用于在线账号。关闭只停止新增，不删除已经保存的 PNG。</small>
        <button
          className="button"
          onClick={() =>
            void skinHistory
              .open()
              .catch((cause) => setError(getErrorMessage(cause)))
          }
        >
          打开历史皮肤文件夹
        </button>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </details>
  );
}

export default function NativePlayerPreview({
  target,
  onClose,
  onAccounts,
}: {
  target: AppearanceTarget;
  onClose: () => void;
  onAccounts: () => void;
}) {
  return (
    <Wardrobe
      key={appearanceTargetKey(target)}
      target={target}
      onClose={onClose}
      onAccounts={onAccounts}
    />
  );
}
function Wardrobe({
  target,
  onClose,
  onAccounts,
}: {
  target: AppearanceTarget;
  onClose: () => void;
  onAccounts: () => void;
}) {
  const appearance = useNativeAppearance(target);
  const { accounts } = useNativeAccounts();
  const { selectedInstance } = useNativeInstances();
  const type = nativeAccountKind(
    target.kind === "account" ? target.id : undefined,
  );
  const online = type !== "offline";
  const fallback: Account = {
    type,
    name:
      target.kind === "account"
        ? accounts.find((a) => a.account_id === target.id)?.player_name ||
          "游戏角色"
        : (selectedInstance?.identity.name ?? "Player"),
  };
  const profile = appearance.account ?? fallback;
  const fileInput = useRef<HTMLInputElement>(null);
  const previewFile = useRef(false);
  const [model, setModel] = useState<SkinModel>("classic");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [saving, setSaving] = useState(false);
  const preview = usesPreview(target);
  useEffect(() => {
    setModel(profile.skin?.model ?? "classic");
  }, [profile.skin?.model]);
  async function act(fn: () => Promise<unknown>, message = "") {
    setError("");
    setNotice("");
    setSaving(true);
    try {
      await fn();
      setNotice(message);
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setSaving(false);
    }
  }
  function pick(localPreview: boolean) {
    previewFile.current = localPreview;
    fileInput.current?.click();
  }
  return (
    <PlayerPreviewDialog
      profile={profile}
      profiles={[profile]}
      onClose={onClose}
      onAccounts={onAccounts}
      unavailable={
        !appearance.account
          ? appearance.error || "正在读取此身份的皮肤…"
          : undefined
      }
      skinPanel={
        <section className="native-appearance-panel" aria-label="皮肤设置">
          <button
            className="button button-primary"
            disabled={saving}
            onClick={() =>
              online
                ? void act(async () => {
                    invalidateEquipped(target);
                    await openSkinWebsite(profile);
                  })
                : pick(false)
            }
          >
            {online ? <ExternalLink size={16} /> : <ImagePlus size={16} />}
            {online
              ? profile.type === "littleskin"
                ? "更换皮肤 · LittleSkin 衣柜"
                : "更换皮肤 · Minecraft 官网"
              : "更换离线皮肤 · 选择 PNG"}
          </button>
          <small>
            {online
              ? "在官网更换后，返回这里刷新即可。"
              : "仅保存到此离线身份，不会上传；服务器内不一定可见。"}
          </small>
          {!online && (
            <button
              className="text-button"
              disabled={saving}
              onClick={() =>
                void act(async () => {
                  await nativeAppearance.update({
                    target,
                    model: "classic",
                    preview: false,
                  });
                  window.dispatchEvent(new Event("ylmcl:offline-skin"));
                  await appearance.reload();
                }, "已恢复离线身份的默认造型。")
              }
            >
              恢复离线默认造型
            </button>
          )}
          {online && !preview && (
            <button
              className="text-button"
              disabled={saving || appearance.loading}
              onClick={() => void act(() => appearance.reload())}
            >
              刷新账号皮肤
            </button>
          )}
          <details className="wardrobe-options"><summary>预览与导入选项</summary>
          <label>
            <input
              type="checkbox"
              checked={preview}
              disabled={saving}
              onChange={(e) => {
                const enabled = e.target.checked;
                void act(async () => {
                  setPreviewMode(target, enabled);
                  await appearance.reload(true);
                });
              }}
            />{" "}
            仅在启动器中覆盖人物预览
          </label>
          {preview && (
            <small>
              仅影响此身份的人物模型，不改变游戏内皮肤或账号管理头像。关闭即恢复跟随身份。
            </small>
          )}
          {(preview || !online) && (
            <label className="field">
              导入 PNG 的手臂模型
              <select
                value={model}
                disabled={saving}
                onChange={(e) => setModel(e.target.value as SkinModel)}
              >
                <option value="classic">经典 · 4 像素</option>
                <option value="slim">纤细 · 3 像素</option>
              </select>
            </label>
          )}
          <input
            type="file"
            ref={fileInput}
            hidden
            accept="image/png,.png"
            aria-label="选择真实 PNG 皮肤"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (!file) return;
              const isPreview = previewFile.current;
              void act(
                async () => {
                  const skin = await readNativeSkin(file, model);
                  if (isPreview) await appearance.update(skin);
                  else {
                    await nativeAppearance.update({
                      target,
                      ...skin,
                      preview: false,
                    });
                    window.dispatchEvent(new Event("ylmcl:offline-skin"));
                    await appearance.reload();
                  }
                },
                isPreview ? "此身份的预览皮肤已保存。" : "离线皮肤已保存。",
              );
            }}
          />
          {preview && (
            <>
              <button
                className="button"
                disabled={saving}
                onClick={() => pick(true)}
              >
                选择预览 PNG
              </button>
              <div className="wardrobe-defaults">
                <button
                  className="button"
                  disabled={saving}
                  onClick={() => void act(() => appearance.update(null))}
                >
                  预览 Steve
                </button>
                <button
                  className="button"
                  disabled={saving}
                  onClick={() =>
                    void act(() =>
                      appearance.update({
                        source: ALEX_SKIN,
                        model: "slim",
                        origin: "local",
                        label: "Alex",
                      }),
                    )
                  }
                >
                  预览 Alex
                </button>
              </div>
            </>
          )}
          </details>
          <SkinHistoryPanel />
          {(error || appearance.error) && (
            <p className="inline-error" role="alert">
              {error || appearance.error}
            </p>
          )}
          {notice && <p role="status">{notice}</p>}
        </section>
      }
    />
  );
}

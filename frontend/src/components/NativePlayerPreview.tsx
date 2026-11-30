import { useEffect, useRef, useState } from "react";
import { ImagePlus } from "lucide-react";
import SkinAvatar from "./SkinAvatar";
import PlayerPreviewDialog from "./PlayerPreviewDialog";
import { useNativeAppearance } from "../lib/nativeAppearanceStore";
import type {
  AppearanceTarget,
  SkinModel,
} from "../lib/nativeAppearanceGateway";
import { readNativeSkin } from "../lib/skins";
import { openSkinWebsite } from "../lib/skinNavigation";
import { getErrorMessage } from "../lib/gateway";

export default function NativePlayerPreview({
  target,
  onClose,
  onAccounts,
}: {
  target: AppearanceTarget;
  onClose: () => void;
  onAccounts: () => void;
}) {
  const appearance = useNativeAppearance(target);
  const input = useRef<HTMLInputElement>(null);
  const [model, setModel] = useState<SkinModel>("classic");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  useEffect(() => {
    setModel(appearance.account?.skin?.model ?? "classic");
  }, [appearance.account?.skin?.model]);
  if (!appearance.account) {
    return (
      <PlayerPreviewDialog
        profile={{ name: "正在读取", type: "offline" }}
        profiles={[]}
        skinPanel={
          <p role="status">{appearance.error || "正在读取真实玩家外观…"}</p>
        }
        onClose={onClose}
        onAccounts={onAccounts}
      />
    );
  }
  const save = async (
    skin: Parameters<typeof appearance.update>[0],
    message: string,
  ) => {
    setError("");
    setNotice("");
    try {
      await appearance.update(skin);
      setNotice(message);
    } catch (cause) {
      setError(getErrorMessage(cause));
    }
  };
  return (
    <PlayerPreviewDialog
      profile={appearance.account}
      profiles={[appearance.account]}
      onClose={onClose}
      onAccounts={onAccounts}
      skinPanel={
        <section className="native-appearance-panel" aria-label="本地皮肤管理">
          <h4>导入本地皮肤</h4>
          <input
            ref={input}
            hidden
            type="file"
            accept="image/png,.png"
            aria-label="选择真实 PNG 皮肤"
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file)
                void readNativeSkin(file, model)
                  .then((skin) => save(skin, "皮肤已保存到这位玩家的本地衣柜。"))
                  .catch((cause) => setError(getErrorMessage(cause)));
            }}
          />
          <label className="field">
            手臂模型
            <select
              value={model}
              disabled={appearance.busy}
              onChange={(event) => setModel(event.target.value as SkinModel)}
            >
              <option value="classic">经典 · 4 像素</option>
              <option value="slim">纤细 · 3 像素</option>
            </select>
          </label>
          <button
            className="button button-primary"
            disabled={appearance.busy}
            onClick={() => input.current?.click()}
          >
            <ImagePlus size={16} /> 选择 PNG 皮肤
          </button>
          <small>只改变启动器里的外观，不会上传或修改游戏内皮肤。</small>
          <h4>默认造型</h4>
          <div className="wardrobe-defaults">
            <button
              className="button"
              disabled={appearance.busy}
              onClick={() => void save(null, "已恢复默认 Steve。")}
            >
              <SkinAvatar account={{ name: "Steve", type: "offline" }} /> Steve
            </button>
            <button
              className="button"
              disabled={appearance.busy}
              onClick={() =>
                void save(
                  {
                    source: "/minecraft/alex.png",
                    model: "slim",
                    origin: "local",
                    label: "默认 Alex",
                  },
                  "已恢复默认 Alex。",
                )
              }
            >
              <SkinAvatar account={{ name: "Alex", type: "offline", skin: { source: "/minecraft/alex.png", model: "slim", origin: "local", label: "Alex" } }} /> Alex
            </button>
          </div>

          {target.kind === "account" && (
            <button
              className="text-button"
              onClick={() =>
                void openSkinWebsite(appearance.account!).catch((cause) =>
                  setError(getErrorMessage(cause)),
                )
              }
            >
              前往 Minecraft 官方皮肤设置
            </button>
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p className="inline-success" role="status">
              {notice}
            </p>
          )}
        </section>
      }
    />
  );
}

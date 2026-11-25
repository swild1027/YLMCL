import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import commandBlock from "../assets/covers/command_block.png";
import type { useExtensions } from "../lib/useExtensions";
import Dialog from "./Dialog";
import "./extension-drawer.css";

type Props = {
  extensions: ReturnType<typeof useExtensions>;
  native: boolean;
  onClose(): void;
  onOpenSuite(): void;
  onDeactivated(): void;
};

export default function ExtensionDrawer({
  extensions,
  native,
  onClose,
  onOpenSuite,
  onDeactivated,
}: Props) {
  const { installedExtensions, ready, busy, error, notice, install, deactivate } =
    extensions;
  const installed = installedExtensions.includes("server-suite");
  const [message, setMessage] = useState("");
  const [shortcutBusy, setShortcutBusy] = useState(false);

  return (
    <Dialog title="扩展与模块" drawer busy={!!busy} onClose={onClose}>
      <section
        className="extension-module"
        aria-labelledby="server-extension-name"
        aria-busy={!!busy}
      >
        <img src={commandBlock} alt="" width={40} height={40} />
        <div>
          <h3 id="server-extension-name">服主端管理套件</h3>
          <p>
            新建或接入 Minecraft 服务端，管理运行状态、模组插件、配置与备份。
          </p>
        </div>
        <div className="extension-actions">
          {!ready ? (
            <p role="status">正在检查模块…</p>
          ) : !native ? (
            <p>请在 Windows 桌面启动器中载入签名模块。</p>
          ) : (
            <>
              <button
                className="button button-primary"
                disabled={!!busy}
                onClick={async () => {
                  setMessage("");
                  if (installed || (await install())) onOpenSuite();
                }}
              >
                {installed ? "进入服主端" : "载入此模块"}
              </button>
              {installed && (
                <>
                  <button
                    className="button"
                    disabled={!!busy}
                    onClick={async () => {
                      setMessage("");
                      if (await install()) onOpenSuite();
                    }}
                  >
                    安装其他版本
                  </button>
                  <button
                    className="button"
                    disabled={!!busy}
                    onClick={async () => {
                      setMessage("");
                      if (await deactivate()) onDeactivated();
                    }}
                  >
                    停用套件
                  </button>
                  <button
                    className="button"
                    disabled={!!busy || shortcutBusy}
                    onClick={async () => {
                      setShortcutBusy(true);
                      try {
                        await invoke("suite_shortcut");
                        setMessage("桌面快捷方式已创建。");
                      } catch (reason) {
                        setMessage(String(reason));
                      } finally {
                        setShortcutBusy(false);
                      }
                    }}
                  >
                    创建桌面快捷方式
                  </button>
                </>
              )}
            </>
          )}
        </div>
      </section>
      {busy && (
        <p className="extension-progress" role="status">
          {busy === "pick"
            ? "请选择签名套件 ZIP。"
            : busy === "load"
              ? "正在校验并载入模块…"
              : "正在停用套件…"}
        </p>
      )}
      {(error || message || notice) && (
        <p className="extension-feedback" role={error ? "alert" : "status"}>
          {error || message || notice}
        </p>
      )}
    </Dialog>
  );
}

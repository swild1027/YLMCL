import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft, FolderOpen, Maximize2, Minus, X } from "lucide-react";
import { windowAction } from "../window";
import { nativeInstances } from "../lib/nativeInstancesGateway";
import { nativeJava } from "../lib/nativeJavaGateway";
import commandBlock from "../assets/covers/command_block.png";
import "./server-console-host.css";

type Props = {
  onBack(): void;
  onSwitch(target: "server-console" | "server-suite"): void;
  managing: boolean;
  native: boolean;
};
type Message = {
  channel: string;
  serial: number;
  request: Record<string, unknown>;
};
let consoleSession: unknown;
let pendingCreation: Promise<unknown> | undefined;
const endpoint = "http://suiteasset.localhost/index.html";
function appearance() {
  const { theme, biome, reduceMotion } = document.documentElement.dataset;
  return { theme: theme || "dark", biome: biome || "forest", reduceMotion: reduceMotion || "false" };
}

async function joinLocal(request: Record<string, unknown>) {
  const { id, client } = request;
  const call = <T,>(op: string) =>
    invoke<T>("suite_request", { request: { id, op } });
  const [status, facts, prefs] = await Promise.all([
    call<{ state: string }>("status"),
    call<{ port: number; version: string | null }>("details"),
    call<{ clients: string[] }>("preferences"),
  ]);
  if (
    status.state !== "running" ||
    typeof client !== "string" ||
    !prefs.clients.includes(client)
  )
    throw Error("请选择已关联客户端并确认服务端已就绪");
  const instance = (await nativeInstances.list()).instances.find(
    (i) => i.id === client && i.installed,
  );
  if (!instance) throw Error("此客户端已移除或尚未安装完成");
  const version = instance.components.find(
    (c) => c.id === "minecraft",
  )?.version;
  if (version && facts.version && facts.version !== version)
    throw Error("服务端为 " + facts.version + "，请选择同版本的客户端");
  return invoke("launch_instance", {
    instanceId: client,
    localServerPort: facts.port,
  });
}
export default function ServerConsoleHost({ onBack, onSwitch, managing, native }: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [installed, setInstalled] = useState(false);
  const [busy, setBusy] = useState<"install" | "deactivate" | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!native) return;
    let mounted = true;
    invoke<{ installed: boolean }>("suite_info")
      .then((result) => {
        if (mounted) setInstalled(result.installed);
      })
      .catch((e) => {
        if (mounted) setError(String(e));
      });
    return () => {
      mounted = false;
    };
  }, [native]);
  useEffect(() => {
    async function receive(event: MessageEvent<Message>) {
      const source = frame.current?.contentWindow;
      const message = event.data;
      if (
        !source ||
        event.source !== source ||
        message?.channel !== "ylmcl.suite" ||
        !Number.isSafeInteger(message.serial) ||
        !message.request
      )
        return;
      const { serial, request } = message;
      try {
        if (request.op === "eula") {
          await (
            await import("@tauri-apps/plugin-opener")
          ).openUrl("https://www.minecraft.net/eula");
          source.postMessage({ serial, value: null }, "*");
          return;
        }
        if (request.op === "rememberView") {
          consoleSession = request.view;
          return;
        }
        if (request.op === "readView") {
          source.postMessage({ serial, value: consoleSession }, "*");
          return;
        }
        if (request.op === "appearance") {
          source.postMessage({ serial, value: appearance() }, "*");
          return;
        }
        const acquisition = {
          gameVersions: "list_versions",
          packSearch: "suite_pack_search",
          packReleases: "suite_pack_files",
        } as const;
        if (request.op === "creationPending" || request.op === "waitForCreation" || request.op === "createServer") {
          if (request.op === "createServer" && !pendingCreation) {
            pendingCreation = invoke("suite_create_server", { request: request.input })
              .finally(() => { pendingCreation = undefined; });
          }
          const value = request.op === "creationPending"
            ? !!pendingCreation
            : await (pendingCreation ?? null);
          if (source === frame.current?.contentWindow)
            source.postMessage({ serial, value }, "*");
          return;
        }
        if (typeof request.op === "string" && Object.hasOwn(acquisition, request.op)) {
          const command = acquisition[request.op as keyof typeof acquisition];
          const value = await invoke(command, { request: request.input });
          if (source === frame.current?.contentWindow)
            source.postMessage({ serial, value }, "*");
          return;
        }
        const value =
          request.op === "pick"
            ? await invoke("suite_pick", { kind: request.kind })
            : request.op === "javaInventory"
              ? (await nativeJava.list()).runtimes
                  .filter((item) => item.available)
                  .map(({ path, version }) => ({ path, version }))
              : request.op === "clients"
                ? (await nativeInstances.list()).instances
                    .filter((i) => i.installed)
                    .map((i) => ({
                      id: i.id,
                      name: i.name,
                      version:
                        i.components.find((c) => c.id === "minecraft")
                          ?.version || i.source.id,
                    }))
                : request.op === "join"
                  ? await joinLocal(request)
                  : await invoke("suite_request", { request });
        if (source === frame.current?.contentWindow)
          source.postMessage({ serial, value }, "*");
      } catch (e) {
        if (source === frame.current?.contentWindow)
          source.postMessage({ serial, error: String(e) }, "*");
      }
    }
    window.addEventListener("message", receive);
    const observer = new MutationObserver(() =>
      frame.current?.contentWindow?.postMessage({ channel: "ylmcl.appearance", value: appearance() }, "*"),
    );
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-biome", "data-theme", "data-reduce-motion"] });
    return () => {
      observer.disconnect();
      window.removeEventListener("message", receive);
    };
  }, []);
  async function install() {
    setBusy("install");
    setError("");
    setNotice("");
    try {
      const path = await invoke<string | null>("suite_pick", {
        kind: "package",
      });
      if (path) {
        await invoke("suite_install_local", { path });
        setInstalled(true);
        setNotice("套件已安装。");
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }
  async function deactivate() {
    setBusy("deactivate");
    setNotice("");
    setError("");
    try {
      await invoke("suite_deactivate");
      setInstalled(false);
      setNotice("套件已停用。");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }
  return (
    <div className="suite-shell">
      <header className="titlebar">
        <button className="command-trigger" onClick={onBack}>
          <ArrowLeft size={15} />
          玩家启动器
        </button>
        <div
          className="titlebar-drag"
          onMouseDown={(e) => {
            if (e.button === 0 && native) void windowAction("drag");
          }}
        >
          <span className="breadcrumb">{managing ? "套件管理" : "服主控制台"}</span>
        </div>
        {(installed || managing) && (
          <button
            className="command-trigger"
            disabled={!!busy}
            onClick={() => {
              setError("");
              setNotice("");
              onSwitch(managing ? "server-console" : "server-suite");
            }}
          >
            {managing ? "返回控制台" : "套件管理"}
          </button>
        )}
        {native && (
          <div className="window-controls">
            <button
              aria-label="最小化窗口"
              onClick={() => void windowAction("minimize")}
            >
              <Minus size={14} />
            </button>
            <button
              aria-label="最大化或还原窗口"
              onClick={() => void windowAction("maximize")}
            >
              <Maximize2 size={13} />
            </button>
            <button
              aria-label="关闭窗口"
              onClick={() => void windowAction("close")}
            >
              <X size={15} />
            </button>
          </div>
        )}
      </header>
      {managing && installed ? (
        <main className="suite-install">
          <img className="suite-emblem" src={commandBlock} alt="" />
          <h1>套件管理</h1>
          <p>
            停用后保留服务器、世界、备份和已安装的程序文件。重新选择签名包即可接回。
          </p>
          <div className="suite-actions">
            <button
              onClick={() =>
                void invoke<string>("suite_shortcut")
                  .then((p) => setError("快捷方式已创建于 " + p))
                  .catch((e) => setError(String(e)))
              }
            >
              创建桌面快捷方式
            </button>
            <button disabled={!!busy} onClick={() => void install()}>
              {busy === "install" ? "正在安装…" : "安装其他版本"}
            </button>
            <button
              disabled={!!busy}
              onClick={() => void deactivate()}
            >
              {busy === "deactivate" ? "正在停用…" : "停用套件"}
            </button>
          </div>
        </main>
      ) : installed ? (
        <iframe
          ref={frame}
          sandbox="allow-scripts"
          title="服主控制台"
          src={endpoint}
        />
      ) : (
        <main className="suite-install">
          <img className="suite-emblem" src={commandBlock} alt="" />
          <h1>{managing ? "套件管理" : "服主控制台"}</h1>
          <p>接入已有的 Minecraft 服务端，管理插件、维护改动与世界备份。</p>
          {native ? (
            <button
              className="command-trigger"
              onClick={() => void install()}
              disabled={!!busy}
            >
              <FolderOpen size={16} />
              {busy ? "正在安装…" : "选择官方套件并安装"}
            </button>
          ) : (
            <p>请在 Windows 桌面启动器中安装套件。</p>
          )}
        </main>
      )}
      {(error || notice) && (
        <p role={error ? "alert" : "status"} className="suite-error">
          {error || notice}
        </p>
      )}
    </div>
  );
}

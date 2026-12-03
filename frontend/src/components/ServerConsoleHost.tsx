import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import WorkspaceNav, { ExtensionsButton } from "./WorkspaceNav";
import { Maximize2, Minus, X } from "lucide-react";
import { windowAction } from "../window";
import "./server-console-host.css";

type Props = {
  onBack(): void;
  onExtensions(): void;
  suspended: boolean;
  native: boolean;
};
type Message = {
  channel: string;
  serial: number;
  request: Record<string, unknown>;
};
const positionKey = "ylmcl.server-workspace.position";
function readPosition() {
  try {
    const value = JSON.parse(localStorage.getItem(positionKey) ?? "null");
    return value && typeof value.server === "string"
      ? { cold: true, server:value.server, page:"servers", needsSelection:value.needsSelection === true, drafts:[] } : null;
  } catch { return null; }
}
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
  const { nativeInstances } = await import("../lib/nativeInstancesGateway");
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
    ...launchWindowOptions(),
  });
}
export default function ServerConsoleHost({ onBack, onExtensions, suspended, native }: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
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
          const v = request.view as { server?: unknown; page?: unknown; needsSelection?: boolean } | null;
          if (typeof v?.server === "string" && typeof v.page === "string") {
            // Persist navigation, never editor contents, console commands or credentials.
            try { localStorage.setItem(positionKey, JSON.stringify({server:v.server,needsSelection:v.needsSelection === true})); } catch { /* Session navigation still works. */ }
          }
          return;
        }
        if (request.op === "readView") {
          source.postMessage({ serial, value: consoleSession ?? readPosition() }, "*");
          return;
        }
        if (request.op === "appearance") {
          source.postMessage({ serial, value: appearance() }, "*");
          return;
        }
        if (request.op === "compareExtensionEnvironments") {
          // Pure comparison of the displayed observation, not a large pipe request or a filesystem operation.
          const value=await invoke("compare_extension_snapshots",{base:request.base,local:request.local,candidate:request.candidate});
          if (source===frame.current?.contentWindow) source.postMessage({serial,value},"*");
          return;
        }
        if (request.op === "localMemoryCapacity") {
          const value = await invoke("host_memory_capacity");
          if (source === frame.current?.contentWindow) source.postMessage({ serial, value }, "*");
          return;
        }
        const acquisition = {
          gameVersions: "list_versions",
          packSearch: "suite_pack_search",
          packReleases: "suite_pack_files",
          prepareJava: "suite_prepare_java",
        } as const;
        if (request.op === "creationPending" || request.op === "waitForCreation" || request.op === "createServer") {
          if (request.op === "createServer" && pendingCreation) {
            throw Error("已有服务端正在创建，本次没有重复提交。完成后可在「我的服务器」查看。");
          }
          if (request.op === "createServer") {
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
          const value = await invoke(command, request.op === "prepareJava"
            ? { version: request.version }
            : { request: request.input });
          if (source === frame.current?.contentWindow)
            source.postMessage({ serial, value }, "*");
          return;
        }
        const value =
          request.op === "pick"
            ? await invoke("suite_pick", { kind: request.kind })
            : request.op === "javaInventory"
              ? (await (await import("../lib/nativeJavaGateway")).nativeJava.list()).runtimes
                  .filter((item) => item.available)
                  .map(({ path, version }) => ({ path, version }))
              : request.op === "clients"
                ? (await (await import("../lib/nativeInstancesGateway")).nativeInstances.list()).instances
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
    // Hover need not move keyboard focus into the sandboxed suite.
    const dismissHint = (event: KeyboardEvent) => {
      if (event.key === "Escape")
        frame.current?.contentWindow?.postMessage({ channel: "ylmcl.dismissHint" }, "*");
    };
    window.addEventListener("keydown", dismissHint);
    const observer = new MutationObserver(() =>
      frame.current?.contentWindow?.postMessage({ channel: "ylmcl.appearance", value: appearance() }, "*"),
    );
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-biome", "data-theme", "data-reduce-motion"] });
    return () => {
      observer.disconnect();
      window.removeEventListener("message", receive);
      window.removeEventListener("keydown", dismissHint);
    };
  }, []);
  return (
    <div className="suite-shell">
      <header className="titlebar">
        <WorkspaceNav mode="server" serverInstalled onClient={onBack} />
        <div
          className="titlebar-drag"
          onMouseDown={(e) => {
            if (e.button === 0 && native) void windowAction("drag");
          }}
        >

        </div>
        <ExtensionsButton onClick={onExtensions} />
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
      {!suspended && (
        <iframe ref={frame} sandbox="allow-scripts" title="服主控制台" src={endpoint} />
      )}
    </div>
  );
}
import { launchWindowOptions } from "../lib/launchWindowPreference";

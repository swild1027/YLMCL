import type { ReactNode } from "react";
import WorkspaceNav, { ExtensionsButton } from "./WorkspaceNav";
import { Maximize2, Minus, X } from "lucide-react";
import { windowAction } from "../window";
import "./server-console-host.css";

/** The title bar belongs to the host, not the optional signed console. */
export default function ServerWorkspaceFrame({
  onBack,
  onExtensions,
  native,
  children,
}: {
  onBack(): void;
  onExtensions(): void;
  native: boolean;
  children: ReactNode;
}) {
  return (
    <div className="suite-shell">
      <header className="titlebar">
        <WorkspaceNav mode="server" serverInstalled onClient={onBack} />
        <div
          className="titlebar-drag"
          onMouseDown={(e) => {
            if (e.button === 0 && native) void windowAction("drag");
          }}
        ></div>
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
      {children}
    </div>
  );
}

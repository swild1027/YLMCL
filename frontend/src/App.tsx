import {
  lazy,
  Suspense,
  useEffect,
  useLayoutEffect,
  useState,
  useSyncExternalStore,
} from "react";
import { useExtensions } from "./lib/useExtensions";
import { readLauncherAppearance } from "./lib/launcherAppearance";
import { isDesktop } from "./window";

const PlayerWorkspace = lazy(() => import("./PlayerWorkspace"));
const ServerConsoleHost = lazy(() => import("./components/ServerConsoleHost"));
const ExtensionDrawer = lazy(() => import("./components/ExtensionDrawer"));
const preferenceKey = "ylmcl.lastWorkspace";
const native = __YLMCL_NATIVE__;
let rememberedEntry = false;
let playerRoute = "#home";

function saveMode(value: "player" | "server") {
  if (native)
    try {
      localStorage.setItem(preferenceKey, value);
    } catch {
      /* Storage is optional. */
    }
}

// Only an ordinary cold launch uses the remembered workspace. Shortcuts, links and
// a window restored after playing Minecraft already carry an explicit destination.
if (native && !location.hash) {
  try {
    rememberedEntry = localStorage.getItem(preferenceKey) === "server";
  } catch {
    /* First use. */
  }
  if (rememberedEntry)
    history.replaceState(history.state, "", "#server-console");
}

function routeMode() {
  if (location.hash === "#server-console") return "server";
  if (location.hash === "#server-suite") return "extensions";
  return "player";
}
function listen(change: () => void) {
  window.addEventListener("hashchange", change);
  return () => window.removeEventListener("hashchange", change);
}

function ServerAppearance() {
  useLayoutEffect(() => {
    const saved = readLauncherAppearance();
    const media = matchMedia("(prefers-color-scheme: dark)");
    const apply = () =>
      Object.assign(document.documentElement.dataset, {
        theme:
          saved.theme === "system"
            ? media.matches
              ? "dark"
              : "light"
            : saved.theme,
        biome: saved.biome,
        reduceMotion: String(saved.reduceMotion),
      });
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, []);
  return null;
}

export default function App() {
  const mode = useSyncExternalStore(listen, routeMode);
  const extensions = useExtensions(native);
  const installed = extensions.installedExtensions.includes("server-suite");
  const [drawer, setDrawer] = useState(false);
  const server = mode === "server" && installed;
  const resolving =
    mode === "server" && (!extensions.ready || (rememberedEntry && !installed));
  useEffect(() => {
    if (mode === "server" && !extensions.ready) return;
    if (mode === "server" && !installed && rememberedEntry) {
      rememberedEntry = false;
      location.replace("#home");
      return;
    }
    rememberedEntry = false;
    if (mode === "player" || server) saveMode(server ? "server" : "player");
  }, [mode, installed, extensions.ready, server]);

  const back = () => {
    saveMode("player");
    location.hash = playerRoute;
  };
  const enter = () => {
    if (mode === "player") playerRoute = location.hash || "#home";
    saveMode("server");
    setDrawer(false);
    location.hash = "server-console";
  };
  const showDrawer =
    drawer ||
    mode === "extensions" ||
    (mode === "server" && !resolving && !installed);
  const waiting = (
    <div className="page-skeleton" role="status" aria-label="正在打开工作区">
      正在打开工作区…
    </div>
  );
  return (
    <>
      {(server || resolving) && <ServerAppearance />}
      <Suspense fallback={waiting}>
        {resolving ? (
          waiting
        ) : server ? (
          <ServerConsoleHost
            native={isDesktop()}
            suspended={
              extensions.busy === "load" || extensions.busy === "remove"
            }
            onBack={back}
            onExtensions={() => setDrawer(true)}
          />
        ) : (
          <PlayerWorkspace
            suiteInstalled={installed}
            openExtensions={() => setDrawer(true)}
            openServerWorkspace={enter}
          />
        )}
      </Suspense>
      {showDrawer && (
        <Suspense fallback={null}>
          <ExtensionDrawer
            extensions={extensions}
            native={native}
            onClose={() => {
              setDrawer(false);
              if (!server && mode !== "player") back();
            }}
            onOpenSuite={enter}
            onDeactivated={() => {
              saveMode("player");
              setDrawer(true);
              if (mode !== "player") back();
            }}
          />
        </Suspense>
      )}
    </>
  );
}

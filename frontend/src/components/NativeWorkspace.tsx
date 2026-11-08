import { useState } from "react";
import { PackagePlus } from "lucide-react";
import Dialog from "./Dialog";
import NativeLocalDeleteDialog from "./NativeLocalDeleteDialog";
import NativeInstanceEditor from "./NativeInstanceEditor";
import NativeUnavailable from "./NativeUnavailable";
import NativeInstances from "../pages/NativeInstances";
import NativeMaintenance from "../pages/NativeMaintenance";
import NativeSettings from "../pages/NativeSettings";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";

export default function NativeWorkspace({
  route,
  onOpenJob,
  onDownloadGame,
  onBrowseMods,
}: {
  route: string;
  onOpenJob: (id: string) => void;
  onDownloadGame: () => void;
  onBrowseMods: (id: string) => void;
}) {
  const store = useNativeInstances();
  const [dialog, setDialog] = useState<"import" | null>(null);
  const [editing, setEditing] = useState<{
    id: string;
    tab: "overview" | "mods";
  }>();
  const [deleting, setDeleting] = useState("");
  const [libraryRevision, setLibraryRevision] = useState(0);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const instance =
    store.instances.find((item) => item.id === editing?.id) ?? null;
  const shared = {
    onCreate: onDownloadGame,
    onBrowseMods,
    onImport: () => setDialog("import"),
    onEdit: (id: string, tab: "overview" | "mods" = "overview") => {
      if (store.instances.some((item) => item.id === id)) {
        setEditing({ id, tab });
      } else {
        void store
          .refresh()
          .then(() => setEditing({ id, tab }))
          .catch(() => {});
      }
    },
    onInstall: onOpenJob,
    onDelete: setDeleting,
    libraryRevision,
  };
  return (
    <>
      {route === "home" || route === "instances" ? (
        <NativeInstances home={route === "home"} {...shared} />
      ) : route === "settings" ? (
        <NativeSettings />
      ) : route === "java" || route === "tools" ? (
        <NativeMaintenance mode={route} onEdit={shared.onEdit} />
      ) : (
        <NativeUnavailable route={route} title="发现资源" />
      )}
      {dialog === "import" && (
        <Dialog
          title="导入本地整合包"
          onClose={() => {
            if (!busy) setDialog(null);
          }}
        >
          <div className="dialog-body form-stack">
            <div className="native-import-instruction">
              <PackagePlus size={28} />
              <h3>拖入即可开始</h3>
              <p>
                把 Modrinth .mrpack
                文件拖到启动器窗口，松开后自动创建实例并进入安装任务。
              </p>
            </div>
            <details>
              <summary>使用已知本地路径</summary>
              <form
                className="form-stack native-disclosure-body"
                onSubmit={(event) => {
                  event.preventDefault();
                  setBusy(true);
                  setError("");
                  void store
                    .importAndInstall(path.trim())
                    .then((result) => {
                      setDialog(null);
                      onOpenJob(result.jobId);
                    })
                    .catch((cause) => setError(getErrorMessage(cause)))
                    .finally(() => setBusy(false));
                }}
              >
                <label className="field">
                  .mrpack 文件路径
                  <input
                    required
                    value={path}
                    disabled={busy}
                    onChange={(event) => setPath(event.target.value)}
                    placeholder="C:/path/to/pack.mrpack"
                  />
                </label>
                <button
                  className="button button-primary"
                  disabled={busy || !path.trim()}
                >
                  {busy ? "正在导入…" : "导入并安装"}
                </button>
              </form>
            </details>
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
          </div>
        </Dialog>
      )}
      {instance && (
        <NativeInstanceEditor
          key={instance.id + ":" + editing?.tab}
          initialTab={editing?.tab}
          instance={instance}
          onClose={() => setEditing(undefined)}
          onOpenJob={onOpenJob}
          onDelete={() => setDeleting(instance.id)}
          onBrowseMods={(id) => {
            setEditing(undefined);
            onBrowseMods(id);
          }}
        />
      )}
      {deleting && (
        <NativeLocalDeleteDialog
          key={deleting}
          instanceId={deleting}
          onClose={() => setDeleting("")}
          onDeleted={() => {
            setEditing((current) =>
              current?.id === deleting ? undefined : current,
            );
            setDeleting("");
            setLibraryRevision((value) => value + 1);
            void store.refresh().catch(() => {});
          }}
        />
      )}
    </>
  );
}

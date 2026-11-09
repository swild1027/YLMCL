import type { LauncherAppearance } from "../lib/launcherAppearance";
import PathField from "./PathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { useEffect, useState } from "react";
import { PackagePlus } from "lucide-react";
import Dialog from "./Dialog";
import NativeLocalDeleteDialog from "./NativeLocalDeleteDialog";
import NativeInstanceEditor, { type VersionTab } from "./NativeInstanceEditor";
import NativeInstances from "../pages/NativeInstances";
import NativeVersionLibrary from "../pages/NativeVersionLibrary";
import NativeMaintenance from "../pages/NativeMaintenance";
import NativeSettings from "../pages/NativeSettings";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";
import { useNativeTransferActivity } from "../lib/nativeTransferActivity";

export default function NativeWorkspace({
  route,
  importOpen,
  onImport,
  onCloseImport,
  appearance,
  onAppearanceChange,
  versionId,
  versionTab,
  onEditVersion,
  onVersionTab,
  onPlaySelected,
  onChooseVersion,
  onVersionDeleted,
  onBackToLibrary,
  onGlobalSettings,
  onOpenJob,
  onDownloadGame,
  onBrowseMods,
}: {
  route: string;
  importOpen: boolean;
  onImport: () => void;
  onCloseImport: () => void;
  appearance: LauncherAppearance;
  onAppearanceChange: (value: LauncherAppearance) => void;
  versionId: string;
  versionTab: VersionTab;
  onEditVersion: (id: string, tab?: VersionTab) => void;
  onVersionTab: (tab: VersionTab) => void;
  onPlaySelected: () => void;
  onChooseVersion: () => void;
  onVersionDeleted: () => void;
  onBackToLibrary: () => void;
  onGlobalSettings: () => void;
  onOpenJob: (id: string) => void;
  onDownloadGame: () => void;
  onBrowseMods: (id: string) => void;
}) {
  const store = useNativeInstances();
  const transfer = useNativeTransferActivity();
  const [libraryVisited, setLibraryVisited] = useState(route === "instances");
  const [deleting, setDeleting] = useState("");
  const [libraryRevision, setLibraryRevision] = useState(0);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const instance = store.instances.find((item) => item.id === versionId);
  useEffect(() => {
    if (route === "instances") setLibraryVisited(true);
  }, [route]);
  async function refreshVersions() {
    setLibraryRevision((value) => value + 1);
    await store.refresh();
  }
  const openVersion = (id: string, tab?: VersionTab) => {
    if (!store.instances.some((item) => item.id === id)) {
      void store.refresh().catch(() => {});
    }
    onEditVersion(id, tab);
  };
  return (
    <>
      {route !== "instances" && route !== "download" && (
        <div className="page-enter" key={route}>
          {route === "home" ? (
            <NativeInstances
              onCreate={onDownloadGame}
              onChooseVersion={onChooseVersion}
              onImport={onImport}
              onEdit={openVersion}
              onInstall={onOpenJob}
              onBrowseMods={onBrowseMods}
            />
          ) : route === "settings" ? (
            <NativeSettings
              appearance={appearance}
              onAppearanceChange={onAppearanceChange}
            />
          ) : route === "java" || route === "tools" ? (
            <NativeMaintenance mode={route} onEdit={openVersion} />
          ) : null}
        </div>
      )}
      {(libraryVisited || route === "instances") && (
        <div
          className="page-enter"
          hidden={route !== "instances" || !!versionId}
        >
          <NativeVersionLibrary
            rows={store.instances.filter(
              (item) => item.source.id !== "local-version",
            )}
            selectedId={store.selectedInstanceId}
            revision={libraryRevision}
            onSelect={async (id) => {
              await store.select(id);
              onPlaySelected();
            }}
            onEdit={openVersion}
            onInstall={async (id) =>
              onOpenJob((await store.install(id)).job_id)
            }
            onDelete={setDeleting}
            onImport={onImport}
            onDownload={onDownloadGame}
          />
        </div>
      )}
      {importOpen && (
        <Dialog
          title="导入本地整合包"
          onClose={onCloseImport}
          dismissible={!busy}
        >
          <div className="dialog-body form-stack">
            <div className="native-import-instruction">
              <PackagePlus size={28} />
              <h3>拖入即可开始</h3>
              <p>
                把 .mrpack、整合包 .zip 或分发清单 .json
                拖到启动器窗口，松开后自动创建实例并进入安装流程。
              </p>
            </div>
            <form
              className="form-stack native-disclosure-body"
              onSubmit={(event) => {
                event.preventDefault();
                setBusy(true);
                setError("");
                void store
                  .importAndInstall(path.trim())
                  .then((result) => {
                    onCloseImport();
                    onOpenJob(result.jobId);
                  })
                  .catch((cause) => setError(getErrorMessage(cause)))
                  .finally(() => setBusy(false));
              }}
            >
              <PathField
                label="整合包文件"
                choose={nativeVersions.chooseModpack}
                value={path}
                disabled={busy}
                onChange={setPath}
                placeholder="选择或粘贴 .mrpack、.zip 或 .json 文件路径"
                required
              />
              <button
                className="button button-primary"
                disabled={busy || !path.trim()}
              >
                {busy ? "正在导入…" : "导入并安装"}
              </button>
            </form>
            {busy && (
              <p className="secondary-intro" role="status">
                {transfer?.message ?? "正在准备游戏安装任务"}
                {transfer?.detail && ` · ${transfer.detail}`}
              </p>
            )}
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
          </div>
        </Dialog>
      )}
      {versionId &&
        (instance ? (
          <NativeInstanceEditor
            key={instance.id}
            onBackToLibrary={onBackToLibrary}
            tab={versionTab}
            onTabChange={onVersionTab}
            instance={instance}
            onOpenJob={onOpenJob}
            onDelete={() => setDeleting(instance.id)}
            onBrowseMods={onBrowseMods}
            onGlobalSettings={onGlobalSettings}
            onChanged={refreshVersions}
          />
        ) : (
          <p className="version-unavailable" role="status">
            {store.loading || store.refreshing
              ? "正在读取版本…"
              : store.error || "此版本已从版本库移除。"}
          </p>
        ))}
      {deleting && (
        <NativeLocalDeleteDialog
          key={deleting}
          instanceId={deleting}
          onClose={() => setDeleting("")}
          onDeleted={() => {
            if (versionId === deleting) onVersionDeleted();
            setDeleting("");
            void refreshVersions().catch(() => {});
          }}
        />
      )}
    </>
  );
}

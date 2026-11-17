import type { LauncherAppearance } from "../lib/launcherAppearance";
import PathField from "./PathField";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { useCallback, useEffect, useState } from "react";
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
import { useNativeVersionScan } from "../lib/useNativeVersionScan";

export default function NativeWorkspace({
  route,
  importOpen,
  onImport,
  onCloseImport,
  appearance,
  onAppearanceChange,
  notify,
  versionId,
  versionTab,
  diagnosticsInstance,
  settingsSection,
  onEditVersion,
  onVersionTab,
  onPlaySelected,
  onChooseVersion,
  onVersionDeleted,
  onBackToLibrary,
  onGlobalSettings,
  onOpenJob,
  onDownloadGame,
  onViewDiagnostics,
  onBrowseMods,
}: {
  route: string;
  importOpen: boolean;
  onImport: () => void;
  onCloseImport: () => void;
  appearance: LauncherAppearance;
  onAppearanceChange: (value: LauncherAppearance) => void;
  notify: (message: string) => void;
  versionId: string;
  versionTab: VersionTab;
  diagnosticsInstance: string;
  settingsSection: string;
  onEditVersion: (id: string, tab?: VersionTab) => void;
  onVersionTab: (tab: VersionTab) => void;
  onPlaySelected: () => void;
  onChooseVersion: () => void;
  onVersionDeleted: () => void;
  onBackToLibrary: () => void;
  onGlobalSettings: () => void;
  onOpenJob: (id: string) => void;
  onDownloadGame: () => void;
  onViewDiagnostics: (id: string) => void;
  onBrowseMods: (id: string) => void;
}) {
  const store = useNativeInstances();
  const [libraryVisited, setLibraryVisited] = useState(route === "instances");
  const [deleting, setDeleting] = useState("");
  const [libraryRevision, setLibraryRevision] = useState(0);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const refreshInstances = store.refresh;
  const refreshVersions = useCallback(async () => {
    setLibraryRevision((value) => value + 1);
    await refreshInstances().catch(() => {});
  }, [refreshInstances]);
  const versionScan = useNativeVersionScan(refreshVersions, notify);
  const instance = store.instances.find((item) => item.id === versionId);
  useEffect(() => {
    if (route === "instances") setLibraryVisited(true);
  }, [route]);
  const openVersion = (id: string, tab?: VersionTab) => {
    if (!store.instances.some((item) => item.id === id)) {
      void store.refresh().catch(() => {});
    }
    onEditVersion(id, tab);
  };
  async function importPack() {
    if (busy || !path.trim()) return;
    setBusy(true);
    setError("");
    try {
      const { jobId } = await store.importAndInstall(path.trim());
      onOpenJob(jobId);
      onCloseImport();
      setPath("");
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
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
              onViewDiagnostics={onViewDiagnostics}
            />
          ) : route === "settings" ? (
            <NativeSettings
              appearance={appearance}
              onAppearanceChange={onAppearanceChange}
              section={settingsSection}
            />
          ) : route === "java" || route === "tools" ? (
            <NativeMaintenance
              key={route + diagnosticsInstance}
              mode={route}
              initialInstance={diagnosticsInstance}
              onEdit={openVersion}
              onChooseVersion={onChooseVersion}
            />
          ) : null}
        </div>
      )}
      {(libraryVisited || route === "instances") && (
        <div
          className="page-enter"
          hidden={route !== "instances" || !!versionId}
        >
          <NativeVersionLibrary
            rows={store.instances}
            instancesLoading={store.loading}
            instancesError={store.error}
            selectedId={store.selectedInstanceId}
            revision={libraryRevision}
            scan={versionScan}
            onRootAdded={refreshInstances}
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
        <Dialog title="导入本地整合包" onClose={onCloseImport}>
          <div className="dialog-body form-stack">
            <div className="native-import-instruction">
              <PackagePlus size={28} />
              <p>从 .mrpack、整合包 .zip 或分发清单 .json 创建独立的游戏实例。</p>
            </div>
            <form
              className="form-stack"
              onSubmit={(event) => {
                event.preventDefault();
                void importPack();
              }}
            >
              <PathField
                label="整合包文件"
                choose={nativeVersions.chooseModpack}
                value={path}
                disabled={busy}
                onChange={(value) => {
                  setPath(value);
                  setError("");
                }}
                placeholder="选择或粘贴 .mrpack、.zip 或 .json 文件路径"
                required
              />
              {error && <p className="inline-error" role="alert">{error}</p>}
              <div className="button-group">
                <button className="button" type="button" onClick={onCloseImport}>
                  {busy ? "后台继续" : "取消"}
                </button>
                <button className="button button-primary" disabled={busy || !path.trim()}>
                  {busy ? "正在提交…" : "导入并安装"}
                </button>
              </div>
            </form>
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
            onViewDiagnostics={() => onViewDiagnostics(instance.id)}
            onChanged={refreshVersions}
          />
        ) : (
            <div className="version-unavailable">
              <h1>版本详情</h1>
              <p role="status">
                {store.loading || store.refreshing
                  ? "正在读取版本…"
                  : store.error || "此版本已从版本库移除。"}
              </p>
              <button className="button" onClick={onBackToLibrary}>返回游戏实例</button>
            </div>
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

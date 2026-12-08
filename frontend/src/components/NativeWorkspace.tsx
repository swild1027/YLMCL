import type { LauncherAppearance } from "../lib/launcherAppearance";
import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import type { VersionTab } from "./NativeInstanceEditor";
import NativeInstances from "../pages/NativeInstances";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { useNativeVersionScan } from "../lib/useNativeVersionScan";

const ImportLocalPack = lazy(() => import("../pages/ResourceTools").then(({ImportLocalPack}) => ({ default: ImportLocalPack })));
const NativeVersionLibrary = lazy(() => import("../pages/NativeVersionLibrary"));
const NativeInstanceEditor = lazy(() => import("./NativeInstanceEditor"));
const NativeMaintenance = lazy(() => import("../pages/NativeMaintenance"));
const NativeSettings = lazy(() => import("../pages/NativeSettings"));
const NativeLocalDeleteDialog = lazy(() => import("./NativeLocalDeleteDialog"));

export default function NativeWorkspace({
  route,
  importOpen, importPath, onImportBusy,
  onImport,
  onCloseImport,
  appearance,
  onAppearanceChange,
  notify,
  versionId,
  versionTab,
  diagnosticsInstance,
  diagnosticsAttempt,
  settingsSection,
  onEditVersion,
  onVersionTab,
  onPlaySelected,
  onChooseVersion,
  onVersionDeleted,
  commandRepair,
  fromDiagnostics,
  backLabel,
  onBackToLibrary,
  onGlobalSettings,
  onOpenJob,
  onDownloadGame,
  onInspectAttempt,
  onViewDiagnostics,
  onBrowseMods,
}: {
  route: string;
  importOpen: boolean;
  importPath: string;
  onImportBusy: (busy: boolean) => void;
  onImport: () => void;
  onCloseImport: () => void;
  appearance: LauncherAppearance;
  onAppearanceChange: (value: LauncherAppearance) => void;
  notify: (message: string) => void;
  versionId: string;
  versionTab: VersionTab;
  diagnosticsInstance: string;
  diagnosticsAttempt: string;
  settingsSection: string;
  onEditVersion: (id: string, tab?: VersionTab, attempt?:string,command?:import("../lib/playerJourney").CommandScope) => void;
  onVersionTab: (tab: VersionTab) => void;
  onPlaySelected: () => void;
  onChooseVersion: () => void;
  onVersionDeleted: () => void;
  commandRepair:boolean;
  fromDiagnostics:boolean;
  backLabel: string;
  onBackToLibrary: () => void;
  onGlobalSettings: () => void;
  onOpenJob: (id: string) => void;
  onDownloadGame: () => void;
  onInspectAttempt:(id:string,attempt:string)=>void;
  onViewDiagnostics: (id: string, attempt?: string) => void;
  onBrowseMods: (id: string) => void;
}) {
  const store = useNativeInstances();
  const [homeQuery, setHomeQuery] = useState("");
  const [libraryVisited, setLibraryVisited] = useState(route === "instances");
  const [deleting, setDeleting] = useState("");
  const [libraryRevision, setLibraryRevision] = useState(0);
  const [savedRepair, setSavedRepair] = useState<{ id: string; attempt: string } | null>(null);
  function returnAfterSave() {
    const { repairInstance, repairAttempt } = history.state ?? {};
    if (repairInstance && repairAttempt) setSavedRepair({ id: repairInstance, attempt: repairAttempt });
    onBackToLibrary();
  }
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
  const openVersion = (id: string, tab?: VersionTab, attempt?:string,command?:import("../lib/playerJourney").CommandScope) => {
    if (!store.instances.some((item) => item.id === id)) {
      void store.refresh().catch(() => {});
    }
    onEditVersion(id, tab, attempt,command);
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
              query={homeQuery}
              onQueryChange={setHomeQuery}
              onViewDiagnostics={onViewDiagnostics}
            />
          ) : route === "settings" ? (
            <NativeSettings
              appearance={appearance}
              onAppearanceChange={onAppearanceChange}
              onRepairReturn={commandRepair && fromDiagnostics ? returnAfterSave:undefined}
              section={settingsSection}
            />
          ) : route === "java" || route === "tools" ? (
            <NativeMaintenance
              key={route}
              onInspectAttempt={onInspectAttempt}
              mode={route}
              initialInstance={diagnosticsInstance}
              initialAttempt={diagnosticsAttempt}
              savedAttempt={savedRepair?.id === diagnosticsInstance ? savedRepair.attempt : ""}
              onSelectInstance={onViewDiagnostics}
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
            onReload={refreshVersions}
            onViewDiagnostics={onViewDiagnostics}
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
      {importOpen && <Suspense fallback={<p role="status">正在打开整合包…</p>}><ImportLocalPack key={importPath} initialPath={importPath} onBusy={onImportBusy}
        onClose={onCloseImport} onOpenJob={onOpenJob} /></Suspense>}
      {versionId &&
        (instance ? (
          <NativeInstanceEditor
            key={instance.id}
            commandRepair={commandRepair}
            fromDiagnostics={fromDiagnostics}
            onRepairSaved={returnAfterSave}
            backLabel={backLabel}
            onBackToLibrary={onBackToLibrary}
            tab={versionTab}
            onTabChange={onVersionTab}
            instance={instance}
            onOpenJob={onOpenJob}
            onDelete={() => setDeleting(instance.id)}
            onBrowseMods={onBrowseMods}
            onGlobalSettings={onGlobalSettings}
            onViewDiagnostics={(attempt) => onViewDiagnostics(instance.id, attempt)}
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
              <button className="button" onClick={onBackToLibrary}>{backLabel}</button>
            </div>
        ))}
      {deleting && (
        <Suspense fallback={<p role="status">正在读取删除范围…</p>}>
        <NativeLocalDeleteDialog
          key={deleting}
          instanceId={deleting}
          name={store.instances.find((item) => item.id === deleting)?.name}
          onClose={() => setDeleting("")}
          onDeleted={() => {
            if (versionId === deleting) onVersionDeleted();
            setDeleting("");
            void refreshVersions().catch(() => {});
          }}
        />
        </Suspense>
      )}
    </>
  );
}

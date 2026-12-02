import { useEffect, useSyncExternalStore } from "react";
import { getErrorMessage } from "./gateway";
import {
  nativeInstances,
  type CreateInstanceRequest,
  type ImportModpackResponse,
  type InstanceSummary,
  type InstancesGateway,
  type IsolationPolicy,
  type LauncherStateDto,
  type ListInstancesResponse,
} from "./nativeInstancesGateway";

export interface NativeInstanceSnapshot {
  instances: InstanceSummary[];
  selectedInstanceId: string;
  launcherPolicy: IsolationPolicy;
  issues: { path: string; message: string }[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  launcherError: string;
}

export function createNativeInstanceStore(adapter: InstancesGateway) {
  let snapshot: NativeInstanceSnapshot = {
    instances: [],
    selectedInstanceId: "",
    launcherPolicy: "off",
    issues: [],
    loading: true,
    refreshing: false,
    error: "",
    launcherError: "",
  };
  const subscribers = new Set<() => void>();
  let revision = 0;
  let initialized = false;
  let bootstrap: Promise<void> | undefined;
  const publish = (patch: Partial<NativeInstanceSnapshot>) => {
    snapshot = { ...snapshot, ...patch };
    subscribers.forEach((listener) => listener());
  };
  function apply(response: ListInstancesResponse, launcher: LauncherStateDto) {
    publish({
      instances: response.instances,
      selectedInstanceId: response.selected_instance_id ?? "",
      launcherPolicy: launcher.isolation_policy,
      issues: response.issues ?? [],
      loading: false,
      refreshing: false,
      error: "",
      launcherError: "",
    });
  }
  async function refresh() {
    const current = ++revision;
    publish({ refreshing: true, error: "" });
    const [result, launcher] = await Promise.allSettled([
      adapter.list(),
      adapter.launcherState(),
    ]);
    if (current !== revision) return;
    if (result.status === "rejected") {
      publish({
        loading: false,
        refreshing: false,
        error: `实例列表读取失败。${getErrorMessage(result.reason)}`,
      });
      throw result.reason;
    }
    if (launcher.status === "fulfilled") {
      initialized = true;
      apply(result.value, launcher.value);
    } else {
      initialized = true;
      publish({
        instances: result.value.instances,
        selectedInstanceId: result.value.selected_instance_id ?? "",
        issues: result.value.issues ?? [],
        loading: false,
        refreshing: false,
        launcherError: getErrorMessage(launcher.reason),
      });
    }
  }
  async function mutate<T>(operation: () => Promise<T>, applyReceipt?: (result: T) => boolean) {
    let result: T;
    try {
      result = await operation();
    } catch (cause) {
      if (
        typeof cause === "object" &&
        cause !== null &&
        "code" in cause &&
        cause.code === "cancelled"
      )
        await refresh().catch(() => {});
      else publish({ refreshing: false, error: getErrorMessage(cause) });
      throw cause;
    }
    // The list publishes its own read error. The completed write still succeeds.
    if (!applyReceipt?.(result)) await refresh().catch(() => {});
    return result;
  }
  function applySelection(state: LauncherStateDto) {
    const id = state.selected_instance_id;
    if (!id || !initialized || snapshot.refreshing || snapshot.error ||
        !snapshot.instances.some(item => item.id === id))
      return false; // Reconcile an overlapping read or a newly discovered local version.
    publish({
      selectedInstanceId: id,
      instances: snapshot.instances.map(item => {
        const selected = item.id === id;
        return item.selected === selected ? item : { ...item, selected };
      }),
      launcherPolicy: state.isolation_policy,
      launcherError: "",
    });
    return true;
  }
  let selectionQueue = Promise.resolve();
  function select(instanceId: string) {
    const next = selectionQueue.then(() =>
      mutate(() => adapter.select({ instance_id: instanceId }), applySelection));
    // Rapid clicks must be persisted in the same order as the user's choices.
    selectionQueue = next.then(() => {}, () => {});
    return next;
  }
  async function importAndInstall(path: string, name?: string, keepRepairMaterials?: boolean) {
    publish({ error: "" });
    const result = await mutate(() => adapter.importModpack({ path, name, ...(keepRepairMaterials === undefined ? {} : { keep_repair_materials: keepRepairMaterials }) }));
    return { jobId: result.task_id };
  }
  const actions = {
    refresh,
    select,
    create: (request: CreateInstanceRequest) =>
      mutate(() => adapter.create(request)),
    rename: (instanceId: string, name: string) =>
      mutate(() => adapter.rename({ instance_id: instanceId, name })),
    update: (instanceId: string, playerName: string) =>
      mutate(() => adapter.update({ instance_id: instanceId, player_name: playerName })),
    setLoader: (
      instanceId: string,
      loader: { id: string; version: string } | null,
    ) => mutate(() => adapter.setLoader({ instance_id: instanceId, loader })),
    setInstanceIsolation: (
      instanceId: string,
      policy: IsolationPolicy | null,
    ) =>
      mutate(() =>
        adapter.setInstanceIsolation({ instance_id: instanceId, policy }),
      ),
    setLauncherIsolation: (policy: IsolationPolicy) =>
      mutate(() => adapter.setLauncherIsolationPolicy({ policy })),
    install: (
      instanceId: string,
      options?: { installer_java?: string; installer_sha1?: string },
    ) => adapter.install(instanceId, options),
    importAndInstall,
  };
  return {
    ...actions,
    getSnapshot: () => snapshot,
    subscribe(listener: () => void) {
      subscribers.add(listener);
      return () => subscribers.delete(listener);
    },
    ensureLoaded() {
      if (initialized) return Promise.resolve();
      if (!bootstrap)
        bootstrap = refresh().finally(() => {
          bootstrap = undefined;
        });
      return bootstrap;
    },
  };
}

export const nativeInstanceStore = createNativeInstanceStore(nativeInstances);

export function useNativeInstances() {
  const state = useSyncExternalStore(
    nativeInstanceStore.subscribe,
    nativeInstanceStore.getSnapshot,
    nativeInstanceStore.getSnapshot,
  );
  useEffect(() => {
    void nativeInstanceStore.ensureLoaded().catch(() => {});
  }, []);
  return {
    ...state,
    ...nativeInstanceStore,
    selectedInstance:
      state.instances.find((item) => item.id === state.selectedInstanceId) ??
      null,
  };
}

export type { ImportModpackResponse };

import { useEffect, useSyncExternalStore } from "react";
import { getErrorMessage } from "./gateway";
import { closePackHandoff } from "./nativeTransferActivity";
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
        error: getErrorMessage(result.reason),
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
  async function mutate<T>(operation: () => Promise<T>) {
    try {
      const result = await operation();
      await refresh();
      return result;
    } catch (cause) {
      if (
        typeof cause === "object" &&
        cause !== null &&
        "code" in cause &&
        cause.code === "cancelled"
      )
        await refresh();
      else publish({ refreshing: false, error: getErrorMessage(cause) });
      throw cause;
    }
  }
  async function importAndInstall(path: string, name?: string) {
    publish({ error: "" });
    let instanceId: string | undefined;
    try {
      const imported = await mutate(async () => {
        const result = await adapter.importModpack({ path, name });
        instanceId = result.instance.id;
        return result;
      });
      await mutate(() => adapter.select({ instance_id: imported.instance.id }));
      const job = await adapter.install(imported.instance.id);
      return { jobId: job.job_id, imported };
    } catch (cause) {
      closePackHandoff(instanceId, cause);
      throw cause;
    }
  }
  const actions = {
    refresh,
    select: (instanceId: string) =>
      mutate(() => adapter.select({ instance_id: instanceId })),
    create: (request: CreateInstanceRequest) =>
      mutate(() => adapter.create(request)),
    rename: (instanceId: string, name: string) =>
      mutate(() => adapter.rename({ instance_id: instanceId, name })),
    update: (
      instanceId: string,
      playerName: string,
      java: string,
      memoryMb: number,
    ) =>
      mutate(() =>
        adapter.update({
          instance_id: instanceId,
          player_name: playerName,
          ...(java ? { java } : {}),
          memory_mb: memoryMb,
        }),
      ),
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

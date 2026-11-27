import { useEffect } from "react";
import { createStore, useStore } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { INITIAL_ACCOUNT } from "./data";
import { DEFAULT_SETTINGS, getErrorMessage } from "./gateway";
import { gateway } from "./runtimeGateway";
import type {
  Account,
  GatewayMode,
  Instance,
  LauncherGateway,
  NewInstance,
  Settings,
  Task,
  PlayerSkin,
} from "./types";

export interface LauncherSnapshot {
  instances: Instance[];
  tasks: Task[];
  settings: Settings;
  account: Account;
  accounts: Account[];
  mode: GatewayMode;
  loading: boolean;
  refreshing: boolean;
  error: string | null;
}

function equalRecord<T extends object>(a: T, b: T) {
  const keys = Object.keys(a) as Array<keyof T>;
  return (
    keys.length === Object.keys(b).length &&
    keys.every((key) => Object.is(a[key], b[key]))
  );
}

// Gateway reads return safe copies. Reuse unchanged rows/lists in UI snapshots so unrelated
// account or settings changes do not invalidate a list's memoized filtering and layout.
function reconcileRows<T extends { id: string }>(
  previous: T[],
  next: T[],
): T[] {
  const byId = new Map(previous.map((row) => [row.id, row]));
  let unchanged = previous.length === next.length;
  const reconciled = next.map((row, index) => {
    const old = byId.get(row.id);
    const retained = old && equalRecord(old, row) ? old : row;
    if (retained !== previous[index]) unchanged = false;
    return retained;
  });
  return unchanged ? previous : reconciled;
}

/** External store: one subscription boundary, no provider tree and no background timers.
 * The mock gateway owns preview persistence; pages consume snapshots and explicit async actions.
 */
export function createLauncherStore(adapter: LauncherGateway) {
  const initial: LauncherSnapshot = {
    instances: [],
    tasks: [],
    settings: structuredClone(DEFAULT_SETTINGS),
    account: { ...INITIAL_ACCOUNT },
    accounts: [{ ...INITIAL_ACCOUNT }],
    mode: adapter.mode,
    loading: true,
    refreshing: false,
    error: null,
  };
  const store = createStore<LauncherSnapshot>(() => initial);
  let initialized = false;
  let bootstrap: Promise<void> | undefined;
  let revision = 0;

  function publish(patch: Partial<LauncherSnapshot>) {
    store.setState(patch);
  }

  async function refresh() {
    const current = ++revision;
    publish({ refreshing: true });
    try {
      const [instances, tasks, settings, account, accounts] = await Promise.all(
        [
          adapter.listInstances(),
          adapter.listTasks(),
          adapter.getSettings(),
          adapter.getAccount(),
          adapter.listAccounts(),
        ],
      );
      if (current === revision) {
        const snapshot = store.getState();
        initialized = true;
        publish({
          instances: reconcileRows(snapshot.instances, instances),
          tasks: reconcileRows(snapshot.tasks, tasks),
          settings,
          account: equalRecord(snapshot.account, account)
            ? snapshot.account
            : account,
          accounts:
            snapshot.accounts.length === accounts.length &&
            accounts.every((profile, index) =>
              equalRecord(snapshot.accounts[index], profile),
            )
              ? snapshot.accounts
              : accounts,
          loading: false,
          refreshing: false,
          error: null,
        });
      }
    } catch (error) {
      if (current === revision)
        publish({
          loading: false,
          refreshing: false,
          error: getErrorMessage(error),
        });
      throw error;
    }
  }

  async function syncMutation<T>(operation: () => Promise<T>): Promise<T> {
    const result = await operation();
    await refresh();
    return result;
  }

  const actions = {
    updateAccountSkin: (profile: Account, skin: PlayerSkin | null) =>
      syncMutation(() => adapter.updateAccountSkin(profile, skin)),
    refresh,
    createInstance: (input: NewInstance) =>
      syncMutation(() => adapter.createInstance(input)),
    updateInstance: (id: string, patch: Partial<Omit<Instance, "id">>) =>
      syncMutation(() => adapter.updateInstance(id, patch)),
    deleteInstance: (id: string) =>
      syncMutation(() => adapter.deleteInstance(id)),
    pauseTask: (id: string) => syncMutation(() => adapter.pauseTask(id)),
    resumeTask: (id: string) => syncMutation(() => adapter.resumeTask(id)),
    cancelTask: (id: string) => syncMutation(() => adapter.cancelTask(id)),
    saveSettings: (settings: Settings) =>
      syncMutation(() => adapter.saveSettings(settings)),
    saveAccount: (account: Account) =>
      syncMutation(() => adapter.saveAccount(account)),
    removeAccount: (profile: Account) =>
      syncMutation(() => adapter.removeAccount(profile)),
    launchInstance: (id: string) => adapter.launchInstance(id),
    clearError: () => publish({ error: null }),
  };

  return {
    ...actions,
    store,
    getSnapshot: store.getState,
    subscribe: store.subscribe,
    ensureLoaded() {
      if (initialized) return Promise.resolve();
      if (!bootstrap)
        bootstrap = refresh().finally(() => {
          bootstrap = undefined;
        });
      return bootstrap;
    },
    actions,
  };
}

export const launcherStore = createLauncherStore(gateway);

type LauncherView = LauncherSnapshot & typeof launcherStore.actions;
export function useLauncher<K extends keyof LauncherView>(
  ...keys: K[]
): Pick<LauncherView, K> {
  const view = useStore(
    launcherStore.store,
    useShallow((state) => {
      const result = {} as Pick<LauncherView, K>;
      for (const key of keys) {
        Object.assign(result, {
          [key]:
            key in launcherStore.actions
              ? launcherStore.actions[key as keyof typeof launcherStore.actions]
              : state[key as keyof LauncherSnapshot],
        });
      }
      return result;
    }),
  );
  useEffect(() => {
    void launcherStore.ensureLoaded().catch(() => {});
  }, []);
  return view;
}

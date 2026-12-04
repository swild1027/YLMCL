import { useEffect, useSyncExternalStore } from "react";
import { getErrorMessage } from "./gateway";
import {
  nativeAccounts,
  type AccountSummary,
  type AccountsResponse,
  type NativeAccountsGateway,
} from "./nativeAccountsGateway";

export interface NativeAccountSnapshot {
  accounts: AccountSummary[];
  selectedAccountId: string;
  loading: boolean;
  refreshing: boolean;
  error: string | null;
}

export function createNativeAccountStore(adapter: NativeAccountsGateway) {
  let snapshot: NativeAccountSnapshot = {
    accounts: [],
    selectedAccountId: "",
    loading: true,
    refreshing: false,
    error: null,
  };
  const subscribers = new Set<() => void>();
  let initialized = false;
  let bootstrap: Promise<void> | undefined;
  let revision = 0;

  function publish(patch: Partial<NativeAccountSnapshot>) {
    snapshot = { ...snapshot, ...patch };
    subscribers.forEach((subscriber) => subscriber());
  }
  function apply(response: AccountsResponse) {
    publish({
      accounts: response.accounts,
      selectedAccountId: response.selected_account_id ?? "",
      loading: false,
      refreshing: false,
      error: null,
    });
  }
  async function refresh() {
    const current = ++revision;
    publish({ refreshing: true, error: null });
    try {
      const response = await adapter.list();
      if (current === revision) {
        initialized = true;
        apply(response);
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
  async function mutate(
    operation: () => Promise<AccountsResponse>,
    reconcileOnError = false,
  ) {
    const current = ++revision;
    publish({ refreshing: true, error: null });
    try {
      const response = await operation();
      if (current === revision) apply(response);
    } catch (error) {
      const message = getErrorMessage(error);
      if (current === revision && reconcileOnError) {
        try {
          const response = await adapter.list();
          if (current === revision) {
            apply(response);
            publish({ error: message });
          }
        } catch {
          if (current === revision) publish({ refreshing: false, error: message });
        }
      } else if (current === revision) {
        publish({ refreshing: false, error: message });
      }
      throw error;
    }
  }

  const actions = {
    refresh,
    createOffline: (name:string)=>mutate(()=>adapter.createOffline(name)),
    selectAccount: (accountId: string) =>
      mutate(() => adapter.select(accountId)),
    clearSelection: () => mutate(() => adapter.clearSelection()),
    removeAccount: (accountId: string) =>
      mutate(() => adapter.remove(accountId), true),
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

export const nativeAccountStore = createNativeAccountStore(nativeAccounts);

export function useNativeAccounts() {
  const state = useSyncExternalStore(
    nativeAccountStore.subscribe,
    nativeAccountStore.getSnapshot,
    nativeAccountStore.getSnapshot,
  );
  useEffect(() => {
    void nativeAccountStore.ensureLoaded().catch(() => {
      /* The snapshot exposes the service error. */
    });
  }, []);
  return {
    ...state,
    selectedAccount:
      state.accounts.find(
        (account) => account.account_id === state.selectedAccountId,
      ) ?? null,
    createOffline:nativeAccountStore.createOffline,
    selectAccount: nativeAccountStore.selectAccount,
    clearSelection: nativeAccountStore.clearSelection,
    removeAccount: nativeAccountStore.removeAccount,
    refresh: nativeAccountStore.refresh,
  };
}

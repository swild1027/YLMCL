import { cancelActiveAuthAttempt } from "./authAttemptObserver";
import type { NativeAccountsGateway } from "./nativeAccountsGateway";

export function createAuthStartController(adapter: NativeAccountsGateway) {
  let revision = 0;
  return {
    invalidate() {
      revision += 1;
    },
    async start() {
      const current = ++revision;
      try {
        const snapshot = await adapter.start();
        if (current !== revision) {
          await cancelActiveAuthAttempt(adapter, snapshot);
          return null;
        }
        return snapshot;
      } catch (error) {
        if (current !== revision) return null;
        throw error;
      }
    },
  };
}

import { cancelActiveAuthAttempt } from "./authAttemptObserver";
import type { NativeAccountsGateway } from "./nativeAccountsGateway";

export type AuthVerificationHandoff = { copied: boolean; opened: boolean };

// Copying and opening are independent conveniences. A failure in either
// leaves the authorization attempt and its manual controls available.
async function tryAction(action: () => Promise<void>) {
  try {
    await action();
    return true;
  } catch {
    return false;
  }
}

export function createAuthStartController(
  adapter: Pick<
    NativeAccountsGateway,
    "start" | "cancel" | "copyVerificationCode" | "openVerification"
  >,
) {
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
        return {
          snapshot,
          async prepareVerification(): Promise<AuthVerificationHandoff | null> {
            if (current !== revision || snapshot.state !== "waiting_for_user")
              return null;
            const copied = await tryAction(() =>
              adapter.copyVerificationCode(snapshot.attempt_id),
            );
            // A close or cancel can happen while the native clipboard is busy.
            if (current !== revision) return null;
            const opened = await tryAction(() =>
              adapter.openVerification(snapshot.attempt_id),
            );
            return current === revision ? { copied, opened } : null;
          },
        };
      } catch (error) {
        if (current !== revision) return null;
        throw error;
      }
    },
  };
}

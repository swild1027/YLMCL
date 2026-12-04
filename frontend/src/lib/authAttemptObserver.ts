import type {
  AuthAttemptSnapshot,
  AuthState,
  NativeAccountsGateway,
} from "./nativeAccountsGateway";

type Wait = (milliseconds: number, signal: AbortSignal) => Promise<void>;

const wait: Wait = (milliseconds, signal) =>
  new Promise((resolve) => {
    if (signal.aborted) {
      resolve();
      return;
    }
    const finish = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", finish);
      resolve();
    };
    const timer = setTimeout(finish, milliseconds);
    signal.addEventListener("abort", finish, { once: true });
  });

export function isTerminalAuthState(state: AuthState) {
  return ["succeeded", "rejected", "failed", "expired", "cancelled"].includes(
    state,
  );
}

export async function observeAuthAttempt(
  adapter: NativeAccountsGateway,
  initial: AuthAttemptSnapshot,
  signal: AbortSignal,
  onSnapshot: (snapshot: AuthAttemptSnapshot) => void,
  schedule: Wait = wait,
): Promise<AuthAttemptSnapshot> {
  let current = initial;
  onSnapshot(current);
  while (!isTerminalAuthState(current.state) && !signal.aborted) {
    await schedule(Math.max(1, current.interval_seconds) * 1000, signal);
    if (signal.aborted) break;
    let next: AuthAttemptSnapshot;
    try {
      next = await adapter.status(current.attempt_id);
    } catch (error) {
      if (signal.aborted) break;
      throw error;
    }
    if (signal.aborted) break;
    current = next;
    onSnapshot(current);
  }
  return current;
}

export async function cancelActiveAuthAttempt(
  adapter: Pick<NativeAccountsGateway, "cancel">,
  snapshot: AuthAttemptSnapshot,
  controller?: AbortController | null,
) {
  controller?.abort();
  if (!isTerminalAuthState(snapshot.state)) {
    return adapter.cancel(snapshot.attempt_id);
  }
  return snapshot;
}

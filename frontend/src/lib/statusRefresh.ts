/** Event-driven snapshot refresh: one pending timer and one request at most.
 * Counters come from status, never from counting sampled channel messages. */
export function createStatusRefresh(
  read: () => Promise<void>,
  onError: (cause: unknown) => void,
  signal: AbortSignal,
  delayMs = 250,
) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let inFlight = false;
  let dirty = false;
  let disposed = signal.aborted;

  function dispose() {
    disposed = true;
    dirty = false;
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    signal.removeEventListener("abort", dispose);
  }

  function request() {
    if (disposed) return;
    dirty = true;
    if (timer !== undefined || inFlight) return;
    timer = setTimeout(() => {
      timer = undefined;
      dirty = false;
      inFlight = true;
      void (async () => {
        try {
          await read();
        } catch (cause) {
          if (!disposed) onError(cause);
        } finally {
          inFlight = false;
          if (dirty && !disposed) request();
        }
      })();
    }, delayMs);
  }

  if (!disposed) signal.addEventListener("abort", dispose, { once: true });
  return { request, dispose };
}

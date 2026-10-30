import test from "node:test";
import assert from "node:assert/strict";
import { interceptClose } from "../src/window";

test("exit leaves native close unhandled instead of installing the SDK destroy interceptor", async () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      __TAURI_INTERNALS__: {
        get metadata() {
          throw new Error("exit must not acquire a window or register a listener");
        },
      },
    },
  });
  try {
    const cleanup = await interceptClose("exit");
    assert.doesNotThrow(cleanup);
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

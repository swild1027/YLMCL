import test from "node:test";
import assert from "node:assert/strict";
import { createStatusRefresh } from "../src/lib/statusRefresh";

const flush = () => new Promise<void>((resolve) => setImmediate(resolve));

test("a burst coalesces to one status read and idle time never polls", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0;
  const refresh = createStatusRefresh(
    async () => {
      reads++;
    },
    assert.fail,
    new AbortController().signal,
  );
  for (let i = 0; i < 10000; i++) refresh.request();
  t.mock.timers.tick(249);
  assert.equal(reads, 0);
  t.mock.timers.tick(1);
  await flush();
  assert.equal(reads, 1);
  t.mock.timers.tick(60000);
  await flush();
  assert.equal(reads, 1);
  refresh.dispose();
});

test("events during an in-flight read queue only one later read", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0;
  let resolve!: () => void;
  const pending = new Promise<void>((done) => {
    resolve = done;
  });
  const refresh = createStatusRefresh(
    async () => {
      reads++;
      await pending;
    },
    assert.fail,
    new AbortController().signal,
  );
  refresh.request();
  t.mock.timers.tick(250);
  for (let i = 0; i < 10000; i++) refresh.request();
  t.mock.timers.tick(60000);
  assert.equal(reads, 1);
  resolve();
  await flush();
  t.mock.timers.tick(250);
  await flush();
  assert.equal(reads, 2);
  refresh.dispose();
});

test("abort clears a queued refresh and ignores future events", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0;
  const abort = new AbortController();
  const refresh = createStatusRefresh(
    async () => {
      reads++;
    },
    assert.fail,
    abort.signal,
  );
  refresh.request();
  abort.abort();
  refresh.request();
  t.mock.timers.tick(60000);
  await flush();
  assert.equal(reads, 0);
});

test("disposing a stream suppresses a late failure and any queued continuation", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0,
    errors = 0;
  let reject!: (cause: Error) => void;
  const pending = new Promise<void>((_done, fail) => {
    reject = fail;
  });
  const refresh = createStatusRefresh(
    async () => {
      reads++;
      await pending;
    },
    () => {
      errors++;
    },
    new AbortController().signal,
  );
  refresh.request();
  t.mock.timers.tick(250);
  refresh.request();
  refresh.dispose();
  reject(new Error("late failure"));
  await flush();
  t.mock.timers.tick(60000);
  await flush();
  assert.equal(reads, 1);
  assert.equal(errors, 0);
});

test("a failed read reports its error and a later event can retry", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0;
  const failure = new Error("service disconnected");
  const errors: unknown[] = [];
  const refresh = createStatusRefresh(
    async () => {
      if (++reads === 1) throw failure;
    },
    (cause) => errors.push(cause),
    new AbortController().signal,
  );
  refresh.request();
  t.mock.timers.tick(250);
  await flush();
  assert.deepEqual(errors, [failure]);
  refresh.request();
  t.mock.timers.tick(250);
  await flush();
  assert.equal(reads, 2);
  refresh.dispose();
});

import test from "node:test";
import assert from "node:assert/strict";
import {
  createTaskObserver,
  type DownloadTaskList,
  type DownloadTaskSnapshot,
} from "../src/lib/nativeDownloadTasks";
import { downloadTailNotes, stageLabel, taskStages } from "../src/lib/downloadStages";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}
const tick = () => new Promise<void>((resolve) => setImmediate(resolve));
function snapshot(attempt = 1): DownloadTaskSnapshot {
  return {
    task_id: "stable-task",
    execution_id: "execution-" + attempt,
    attempt,
    kind: "pack",
    title: "Fixture",
    instance_id: null,
    created_unix_ms: 1,
    updated_unix_ms: 2,
    state: "running",
    phase: "downloading_archive",
    stages: [
      {
        id: "reading_manifest",
        state: "waiting",
        completed: null,
        total: null,
        unit: null,
      },
      {
        id: "downloading_archive",
        state: "active",
        completed: 10,
        total: null,
        unit: "bytes",
      },
    ],
    execution: { failed_files: [], failed_files_dropped: 0 },
    network_bytes: 10,
    verified_bytes: null,
    total_bytes: null,
    total_bytes_complete: false,
    can_pause: true,
    can_resume: false,
    can_cancel: true,
    can_retry: false,
    control_reason: null,
    error: null,
    persistence_error: null,
    result: null,
    previous_attempts: [],
  };
}
const list = (task = snapshot()): DownloadTaskList => ({
  tasks: [task],
  issues: [],
});

test("initial observation stays unknown until Rust returns its durable list", async () => {
  const pending = deferred<DownloadTaskList>();
  const store = createTaskObserver(() => pending.promise, 10_000);
  assert.equal(store.getState().loading, true);
  const stop = store.start();
  pending.resolve(list());
  await tick();
  assert.equal(store.getState().loading, false);
  assert.equal(store.getState().tasks[0].task_id, "stable-task");
  stop();
});

test("a disposed observer and an old read cannot overwrite a restarted execution", async () => {
  const old = deferred<DownloadTaskList>(),
    fresh = deferred<DownloadTaskList>();
  let calls = 0;
  const store = createTaskObserver(
    () => (++calls === 1 ? old : fresh).promise,
    10_000,
  );
  const stop = store.start();
  stop();
  const stopNew = store.start();
  fresh.resolve(list(snapshot(2)));
  await tick();
  old.resolve(list(snapshot(1)));
  await tick();
  assert.equal(store.getState().tasks[0].execution_id, "execution-2");
  stopNew();
});

test("refresh invalidates a pending old snapshot without inventing control results", async () => {
  const old = deferred<DownloadTaskList>(),
    fresh = deferred<DownloadTaskList>();
  let calls = 0;
  const store = createTaskObserver(
    () => (++calls === 1 ? old : fresh).promise,
    10_000,
  );
  const stop = store.start();
  store.refresh();
  store.refresh();
  store.refresh();
  assert.equal(calls, 1);
  fresh.resolve(list(snapshot(2)));
  await tick();
  old.resolve(
    list({
      ...snapshot(1),
      state: "failed",
      error: { code: "install_failed", message: "old" },
    }),
  );
  await tick();
  assert.equal(store.getState().tasks[0].state, "running");
  assert.equal(store.getState().error, "");
  assert.equal(store.getState().tasks.length, 1);
  assert.equal(calls, 2);
  stop();
});

test("an idle observer makes no periodic history calls", async () => {
  let calls = 0;
  const store = createTaskObserver(async () => { calls++; return { tasks: [] }; }, 1);
  const stop = store.start();
  try {
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(calls, 1);
    store.refresh();
    await tick();
    assert.equal(calls, 2);
  } finally { stop(); }
});

test("equal IPC payloads stay silent; field-specific revisions survive phase changes, retries and reordering", async () => {
  const task = snapshot();
  const second = { ...task, task_id: "second", execution_id: "second-1" };
  let response = { ...list(task), tasks: [task, second], java_revision: 1, revision: 1 };
  const store = createTaskObserver(async () => structuredClone(response), 10_000);
  let published = 0;
  let javaChanges = 0;
  let instanceChanges = 0;
  store.subscribe((state, prev) => {
    published++;
    if (state.java_revision !== prev.java_revision) javaChanges++;
    if (state.instanceRevision !== prev.instanceRevision) instanceChanges++;
  });
  const read = async () => { store.refresh(); await tick(); };
  const stop = store.start();
  try {
    await tick();
    for (let i = 0; i < 100; i++) await read();
    assert.deepEqual([published, javaChanges, instanceChanges], [1, 1, 1]);

    task.phase = "processing_files";
    task.title = "renamed pack";
    await read();
    assert.equal(store.getState().tasks[0].phase, "processing_files");
    assert.equal(store.getState().tasks[0].title, "renamed pack");
    response.tasks.reverse();
    await read();
    assert.equal(store.getState().tasks[0].task_id, "second", "queue order remains observable");
    assert.deepEqual([published, javaChanges, instanceChanges], [3, 1, 1]);

    task.instance_id = "prepared-instance";
    await read();
    task.execution_id = "retry";
    await read();
    task.state = "paused";
    await read();
    assert.deepEqual([published, javaChanges, instanceChanges], [6, 1, 4]);

    response = { ...response, revision: 7, java_revision: 2 };
    await read();
    assert.deepEqual([published, javaChanges, instanceChanges], [7, 2, 4]);
  } finally { stop(); }
});

test("the view preserves simultaneous stages and unknown byte totals exactly", () => {
  const task = snapshot();
  const stages = taskStages(task);
  assert.equal(
    stages[0].state,
    "queued",
    "a later active phase cannot complete an earlier dependency",
  );
  assert.equal(stages[1].state, "active");
  assert.equal(stages[1].total, undefined);
  assert.equal(taskStages({ ...task, state: "paused" })[1].state, "paused");
  assert.equal(
    taskStages({
      ...task,
      state: "running",
      can_pause: false,
      control_reason: "committing",
    })[1].state,
    "active",
  );
});

test("history read issues remain visible while valid tasks stay observable", async () => {
  const task = snapshot();
  const store = createTaskObserver(
    async () => ({
      tasks: [task],
      issues: [
        { code: "install_failed", message: "unreadable history record" },
      ],
    }),
    10_000,
  );
  const stop = store.start();
  try {
    await tick();
    assert.equal(store.getState().tasks[0], task);
    assert.equal(
      store.getState().error,
      "记录无法读取。请重试，若问题持续，可在「运行与诊断」查看详情。",
    );
  } finally {
    stop();
  }
});

test("local paths and measured HTTP tail use distinct labels, old tasks need no tail", () => {
  assert.notEqual(stageLabel("asset_mapping"), stageLabel("asset_object"));
  assert.deepEqual(downloadTailNotes(null), []);
  assert.deepEqual(downloadTailNotes({}), []);
  const sample = { name: "music/song", host: "example.test", picked_after_ms: 0, before_request_ms: 15,
    first_byte_ms: 2030, body_ms: 7, publish_ms: 9 };
  const lines = downloadTailNotes({tail_transfers: [sample, {...sample, picked_after_ms: null, before_request_ms: null}]});
  assert.match(lines[0], /music\/song.*0 ms.*15 ms.*2.0 s.*7 ms.*9 ms/);
  assert.match(lines[1], /预取/);
  assert.doesNotMatch(lines[0], /曾因慢速换源/);
  assert.match(downloadTailNotes({tail_transfers: [{...sample, switched_slow_tail: true}]})[0], /曾因慢速换源/);
});

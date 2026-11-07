import assert from "node:assert/strict";
import test from "node:test";
import { createResourceGateway } from "../src/lib/nativeResourceGateway";

test("resource gateway forwards exact search and file request envelopes", async () => {
  const calls: {
    command: string;
    args: import("../src/lib/nativeResourceGateway").ResourceInvokeArgs;
  }[] = [];
  const gateway = createResourceGateway(async (command, args) => {
    calls.push({ command, args });
    return command === "search_resources"
      ? { category: "mod", page: { offset: 0, limit: 20 }, items: [] }
      : {
          source_id: "curseforge-v1",
          project_id: "p",
          game_version: "1.20.1",
          loader: "fabric",
          page: { offset: 0, limit: 20 },
          files: [],
          empty_reason: "no compatible file",
        };
  });
  const query = {
    source: "curseforge-v1" as const,
    category: "mod" as const,
    search: "sodium",
    game_version: "1.20.1",
    loader: "fabric",
    page: { offset: 0, limit: 20 },
  };
  await gateway.search(query);
  await gateway.files({
    source: query.source,
    project_id: "p",
    game_version: "1.20.1",
    loader: "fabric",
  });
  assert.deepEqual(
    calls.map((call) => call.command),
    ["search_resources", "list_resource_files"],
  );
  assert.deepEqual(
    calls.map((call) => call.args),
    [
      { request: query },
      {
        request: {
          source: query.source,
          project_id: "p",
          game_version: "1.20.1",
          loader: "fabric",
        },
      },
    ],
  );
});

test("resource gateway refuses files resolved for a different source with the same ID", async () => {
  const gateway = createResourceGateway(async () => ({
    source_id: "curseforge-v1",
    project_id: "p",
    game_version: "1.20.1",
    page: { offset: 0, limit: 20 },
    files: [],
  }));
  await assert.rejects(
    gateway.files({ project_id: "p", game_version: "1.20.1" }),
    /不匹配/,
  );
});

test("resource gateway refuses files resolved for a stale project or game version", async () => {
  const gateway = createResourceGateway(async () => ({
    source_id: "modrinth-v2",
    project_id: "other",
    game_version: "1.21",
    page: { offset: 0, limit: 20 },
    files: [],
  }));
  await assert.rejects(
    gateway.files({ project_id: "p", game_version: "1.20.1" }),
    /不匹配/,
  );
});

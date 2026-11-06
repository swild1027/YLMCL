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
          source_id: "modrinth",
          project_id: "p",
          game_version: "1.20.1",
          loader: "fabric",
          page: { offset: 0, limit: 20 },
          files: [],
          empty_reason: "no compatible file",
        };
  });
  const query = {
    category: "mod" as const,
    search: "sodium",
    game_version: "1.20.1",
    loader: "fabric",
    page: { offset: 0, limit: 20 },
  };
  await gateway.search(query);
  await gateway.files({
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
        request: { project_id: "p", game_version: "1.20.1", loader: "fabric" },
      },
    ],
  );
});

test("resource gateway refuses files resolved for a stale project or game version", async () => {
  const gateway = createResourceGateway(async () => ({
    source_id: "modrinth",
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

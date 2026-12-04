import { test } from "node:test";
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { createCatalogGateway } from "../src/lib/nativeCatalogGateway";
import {
  parseAcquisitionSamples,
  parseComponentCatalog,
  parseGameCatalog,
  canTryComponent,
  selectComponent,
} from "../src/lib/acquisition";
const sample = JSON.parse(
  readFileSync(
    new URL("../../fixtures/m5/acquisition-samples.json", import.meta.url),
    "utf8",
  ),
);
test("catalog gateway sends the actual wire commands and request envelopes", async () => {
  const calls: unknown[] = [];
  const gateway = createCatalogGateway(async (command, args) => {
    calls.push({ command, args });
    return command === "list_game_catalog"
      ? sample.game_catalog
      : sample.component_catalog;
  });
  assert.deepEqual(
    await gateway.games(sample.game_catalog_request),
    sample.game_catalog,
  );
  assert.deepEqual(
    await gateway.components(sample.component_catalog_request),
    sample.component_catalog,
  );
  assert.deepEqual(calls, [
    {
      command: "list_game_catalog",
      args: { request: sample.game_catalog_request },
    },
    {
      command: "query_component_catalog",
      args: { request: sample.component_catalog_request },
    },
  ]);
});
test("loader lanes are independent, share same-lane reads and reuse only successful results", async () => {
  const clean = {...sample.component_catalog};
  delete clean.failures;
  const requestFor = (loader: string) => ({
    game_version: sample.component_catalog.game_version,
    component_ids: [loader],
  });
  const finish = new Map<string, (snapshot: unknown) => void>();
  const gateway = createCatalogGateway((_command, {request}) => {
    const loader = (request as ReturnType<typeof requestFor>).component_ids[0];
    return new Promise(resolve => finish.set(loader, resolve));
  });
  const fabric = gateway.components(requestFor("fabric"));
  const neo = gateway.components(requestFor("neoforge"));
  assert.equal(gateway.components(requestFor("fabric")), fabric);
  assert.deepEqual([...finish.keys()], ["fabric", "neoforge"]);
  const resolve = finish.get("fabric")!;
  resolve(clean);
  await fabric;
  assert.deepEqual(await gateway.components(requestFor("fabric")), clean);
  assert.equal(finish.get("fabric"), resolve);
  const refreshed = gateway.components(requestFor("fabric"), true);
  assert.notEqual(finish.get("fabric"), resolve);
  finish.get("fabric")!(clean);
  await refreshed;
  const partial = {...sample.component_catalog, failures:[{
    reason:"catalog_unavailable",code:"network_failed",message:"slow",retryable:true,
  }]};
  const oldNeo = finish.get("neoforge")!;
  oldNeo(partial);
  await neo;
  const retryNeo = gateway.components(requestFor("neoforge"));
  assert.notEqual(finish.get("neoforge"),oldNeo);
  finish.get("neoforge")!(clean);
  await retryNeo;
});

test("catalog errors stay errors; malformed responses and stale versions are rejected", async () => {
  const failure = { code: "network_failed", message: "offline" };
  await assert.rejects(
    createCatalogGateway(async () => {
      throw failure;
    }).games({}),
    (e) => e === failure,
  );
  await assert.rejects(
    createCatalogGateway(async () => ({
      source_id: "x",
      versions: [{ id: "v", channel: "invented" }],
    })).games({}),
  );
  await assert.rejects(
    createCatalogGateway(async () => sample.component_catalog).components({
      game_version: "different",
    }),
  );
  assert.throws(() =>
    parseAcquisitionSamples({
      ...sample,
      errors: [{ ...sample.errors[0], reason: "future_unknown" }],
    }),
  );
  assert.ok(
    parseAcquisitionSamples(sample).errors.some(
      (e) => e.reason === "catalog_unavailable",
    ),
  );
  assert.ok(
    parseAcquisitionSamples(sample).errors.some(
      (e) => e.reason === "catalog_response_invalid",
    ),
  );
});

test("M0 installability consumes frozen optional flags conservatively", () => {
  const catalog = parseComponentCatalog(sample.component_catalog);
  const supported = catalog.components.find(
    (c) => c.availability === "supported",
  )!;
  const unknown = catalog.components.find(
    (c) => c.availability === "compatibility_unknown" && c.installable === true,
  )!;
  assert.ok(supported);
  assert.ok(unknown);
  assert.equal(canTryComponent(unknown), true);
  assert.equal(canTryComponent({ ...unknown, installable: undefined }), false);
  assert.equal(canTryComponent({ ...supported, installable: undefined }), true);
  assert.equal(canTryComponent({ ...supported, installable: false }), false);
  const selection = {
    gameVersion: unknown.game_version,
    componentId: "",
    componentVersion: "",
  };
  assert.equal(
    selectComponent(selection, unknown, unknown.versions![0]).componentId,
    unknown.id,
  );
  for (const negative of [
    "not_adapted",
    "source_restricted",
    "combination_conflict",
    "not_released_for_game_version",
  ] as const) {
    const contradictory = {
      ...unknown,
      availability: negative,
      installable: true,
    };
    assert.equal(canTryComponent(contradictory), false);
    assert.throws(() =>
      parseComponentCatalog({ ...catalog, components: [contradictory] }),
    );
  }
  assert.throws(() =>
    parseComponentCatalog({
      ...catalog,
      components: [{ ...supported, versions: [] }],
    }),
  );
});
test("game catalog distinguishes explained empty projection from unexplained empty", () => {
  assert.deepEqual(
    parseGameCatalog({
      source_id: "test",
      versions: [],
      empty_reason: "no matching channel",
    }).versions,
    [],
  );
  assert.throws(() => parseGameCatalog({ source_id: "test", versions: [] }));
  assert.throws(() =>
    parseGameCatalog({
      source_id: "",
      versions: [{ id: "1", channel: "release" }],
    }),
  );
  assert.throws(() =>
    parseGameCatalog({
      source_id: "test",
      versions: [
        { id: "1", channel: "release" },
        { id: "1", channel: "snapshot" },
      ],
    }),
  );
  assert.throws(() =>
    parseGameCatalog({ source_id: "test", versions: [], empty_reason: 8 }),
  );
});

test("frozen catalog error reasons retain their backend retryable semantics", () => {
  const errors = parseAcquisitionSamples(sample).errors;
  const unavailable = errors.find((e) => e.reason === "catalog_unavailable")!;
  const invalid = errors.find((e) => e.reason === "catalog_response_invalid")!;
  assert.equal(unavailable.code, "network_failed");
  assert.equal(unavailable.retryable, true);
  assert.equal(invalid.code, "network_failed");
  assert.equal(invalid.retryable, false);
});

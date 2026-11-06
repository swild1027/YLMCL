import { test } from "node:test";
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import {
  categoryToWire,
  parseAcquisitionSamples,
  previewCanSubmit,
  selectGameVersion,
  selectComponent,
  availabilityLabel,
} from "../src/lib/acquisition";
const raw = JSON.parse(
  readFileSync(
    new URL("../../fixtures/m5/acquisition-samples.json", import.meta.url),
    "utf8",
  ),
);
test("frozen 2A samples consume without wire field loss and map all route categories", () => {
  const parsed = parseAcquisitionSamples(raw);
  assert.deepEqual(parsed, raw);
  assert.deepEqual(
    parseAcquisitionSamples({ ...raw, query: { ...raw.query, page: {} } }).query
      .page,
    {},
  );
  assert.deepEqual(
    Object.values(categoryToWire).sort(),
    parsed.catalog.categories.map((c) => c.category).sort(),
  );
  assert.deepEqual(
    [
      categoryToWire.shader,
      categoryToWire.resourcepack,
      categoryToWire.datapack,
    ],
    ["shader_pack", "resource_pack", "data_pack"],
  );
  for (const c of parsed.catalog.components)
    assert.ok(availabilityLabel[c.availability]);
  assert.equal(parsed.empty_result.items.length, 0);
  assert.ok(parsed.empty_result.empty_reason);
  assert.ok(
    parsed.errors.some((error) => error.reason === "source_restricted"),
  );
});
test("reject malformed or drifting sample shapes and mixed version catalogs", () => {
  for (const bad of [
    { ...raw, contract_version: 3 },
    {
      ...raw,
      catalog: {
        ...raw.catalog,
        components: [
          { ...raw.catalog.components[0], availability: "unexpected" },
        ],
      },
    },
    {
      ...raw,
      catalog: {
        ...raw.catalog,
        components: [{ ...raw.catalog.components[0], game_version: "other" }],
      },
    },
    { ...raw, preview: { ...raw.preview, status: "unexpected" } },
  ])
    assert.throws(() => parseAcquisitionSamples(bad));
});
test("ready with unresolved conflicts and stale or empty previews never enable submission", () => {
  const p = parseAcquisitionSamples(raw).preview;
  assert.equal(p.status, "ready");
  assert.ok(p.conflicts?.length);
  assert.equal(previewCanSubmit(p), false);
  const clean = { ...p, conflicts: [] };
  assert.equal(previewCanSubmit(clean), true);
  assert.equal(previewCanSubmit({ ...clean, status: "stale" }), false);
  assert.equal(previewCanSubmit({ ...clean, status: "needs_choice" }), false);
  assert.equal(previewCanSubmit({ ...clean, files: [] }), false);
});
test("changing game version clears selected component and prevents stale or unavailable selection", () => {
  const { catalog } = parseAcquisitionSamples(raw);
  const good = catalog.components.find((c) => c.availability === "supported")!;
  const bad = catalog.components.find((c) => c.availability !== "supported")!;
  const initial = {
    gameVersion: catalog.game_version,
    componentId: "",
    componentVersion: "",
  };
  const chosen = selectComponent(initial, good, good.versions![0]);
  assert.equal(chosen.componentId, good.id);
  assert.deepEqual(selectGameVersion(chosen, "other"), {
    gameVersion: "other",
    componentId: "",
    componentVersion: "",
  });
  assert.equal(
    selectComponent(selectGameVersion(chosen, "other"), good, good.versions![0])
      .componentId,
    "",
  );
  assert.equal(
    selectComponent(chosen, bad, bad.versions?.[0] ?? "").componentId,
    "",
  );
  assert.deepEqual(selectGameVersion(chosen, catalog.game_version), chosen);
});

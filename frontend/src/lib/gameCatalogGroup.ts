import type { GameCatalogSnapshot } from "./acquisition";

type GameVersion = GameCatalogSnapshot["versions"][number];
export type GameCatalogGroup = GameVersion["channel"] | "special";

// Mojang lists these event builds as snapshots. This is a browsing category,
// not an installation channel: only group IDs actually returned by the catalog.
const specialVersions = new Set([
  "15w14a",
  "1.RV-Pre1",
  "3D Shareware v1.34",
  "20w14infinite",
  "22w13oneblockatatime",
  "23w13a_or_b",
  "24w14potato",
  "25w14craftmine",
  "26w14a",
]);

export function gameCatalogGroup(version: GameVersion): GameCatalogGroup {
  return specialVersions.has(version.id) ? "special" : version.channel;
}

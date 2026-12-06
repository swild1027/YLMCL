import facts from "./catalogFacts.json";
import type { GameCatalogSnapshot } from "./acquisition";

type GameVersion = GameCatalogSnapshot["versions"][number];
export type GameCatalogGroup = GameVersion["channel"] | "special";

// Mojang lists these event builds as snapshots. This is a browsing category,
// not an installation channel: only group IDs actually returned by the catalog.
const specialVersions = new Set(facts.specialVersions);

export function gameCatalogGroup(version: GameVersion): GameCatalogGroup {
  return specialVersions.has(version.id) ? "special" : version.channel;
}

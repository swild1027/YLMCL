import assert from "node:assert/strict";
import test from "node:test";
import {
  knownProjectIcon,
  matchedPackIcon,
  projectIconUrl,
  rememberProjectArt,
} from "../src/lib/projectArtwork";
import type { ResourceProject } from "../src/lib/acquisition";

test("only a known source identity or a unique pack title and game version can supply artwork", () => {
  const pack: ResourceProject = {
    source_id: "modrinth-v2",
    project_id: "11",
    title: "River Edition",
    localized_title: "河谷",
    game_versions: ["1.20.1"],
    icon_url: "https://cdn.modrinth.com/data/11/icon.png",
  };
  rememberProjectArt("modpack", [pack]);
  assert.equal(matchedPackIcon("river edition", "1.20.1"), pack.icon_url);
  assert.equal(matchedPackIcon("河谷", "1.20.1"), pack.icon_url);
  assert.equal(matchedPackIcon("River", "1.20.1"), undefined);
  assert.equal(matchedPackIcon("河谷", "1.7.10"), undefined);
  const other: ResourceProject = {
    ...pack,
    source_id: "curseforge-v1",
    icon_url: "https://media.forgecdn.net/icons/11.png",
  };
  rememberProjectArt("modpack", [other]);
  assert.equal(matchedPackIcon("河谷", "1.20.1"), undefined);
  assert.equal(matchedPackIcon("河谷", "1.20.1", "modrinth-v2"), pack.icon_url);
  assert.equal(
    matchedPackIcon("河谷", "1.20.1", "curseforge-v1"),
    other.icon_url,
  );
  rememberProjectArt("modpack", [
    { ...other, project_id: "same-name-other-project" },
  ]);
  assert.equal(matchedPackIcon("河谷", "1.20.1", "curseforge-v1"), undefined);

  assert.equal(knownProjectIcon("modrinth-v2", "11"), pack.icon_url);
  assert.equal(knownProjectIcon("curseforge-v1", "11"), other.icon_url);
  rememberProjectArt("mod", [
    { ...pack, project_id: "22", title: "Not a pack" },
  ]);
  assert.equal(matchedPackIcon("Not a pack", "1.20.1"), undefined);
  assert.equal(
    projectIconUrl("https://cdn.modrinth.com.example.invalid/icon.png"),
    undefined,
  );
  rememberProjectArt("modpack", [{ ...pack, icon_url: undefined }]);
  assert.equal(knownProjectIcon("modrinth-v2", "11"), undefined);
});

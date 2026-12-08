import { useWorkspace } from "../lib/personalWorkspace";
import CatalogArtwork from "./CatalogArtwork";
import { useEffect, useState } from "react";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import { nativeVersions, type LocalVersionEntry, type VersionCoverSource } from "../lib/nativeVersionsGateway";
import { coverImage } from "../lib/coverImages";
import { loaderLabel } from "../lib/resourcePresentation";
import "./version-artwork.css";

export function VersionCover({
  instance,
  revision,
  loaderId,
  broken = false,
}: {
  instance?: InstanceSummary;
  revision?: number;
  loaderId?: string;
  broken?: boolean;
}) {
  const loader =
    loaderId ?? instance?.components.find((part) => part.id !== "game")?.id;
  const fallback = <img className="version-cover" src={coverImage(loader, broken)} alt="" />;
  const [resolved, setResolved] = useState<{ id: string; revision?: number; cover: VersionCoverSource }>();
  const id = instance?.id;
  useEffect(() => {
    let active = true;
    if (id) void nativeVersions.cover(id).then(cover => {
      if (active) setResolved({ id, revision, cover });
    }).catch(() => {});
    return () => { active = false; };
  }, [id, revision]);
  return id && resolved?.id === id && resolved.revision === revision
    ? <VersionArtwork packName={instance?.name} game={instance?.components.find(p => p.id === "game" || p.id === "minecraft")?.version} cover={resolved.cover} instanceId={id} loaderId={loader} revision={revision} />
    : fallback;
}

function PlayerVersionCover({
  revision,
  instanceId,
  path,
  loaderId,
}: {
  instanceId: string;
  revision?: number;
  path: string;
  loaderId?: string;
}) {
  const [failed, setFailed] = useState(false);
  if (failed) return <VersionCover loaderId={loaderId} />;
  return (
    <img
      className="version-cover"
      src={nativeVersions.coverUrl(instanceId, path, revision)}
      crossOrigin="anonymous"
      loading="lazy"
      alt=""
      onError={() => setFailed(true)}
    />
  );
}

export function VersionArtwork({
  revision,
  cover,
  packName,
  game,
  instanceId,
  loaderId,
}: {
  revision?: number;
  cover: VersionCoverSource;
  packName?: string;
  game?: string;
  instanceId?: string;
  loaderId?: string;
}) {
  const preferredSource = useWorkspace().catalog;
  if (
    (cover.kind === "player_image" || cover.kind === "custom_image") &&
    instanceId
  ) {
    return (
      <PlayerVersionCover
        key={JSON.stringify([instanceId, cover.image_path, revision])}
        instanceId={instanceId}
        path={cover.image_path}
        revision={revision}
        loaderId={loaderId}
      />
    );
  }
  const fallback = <VersionCover loaderId={cover.kind === "loader_default" ? loaderId : undefined} broken={cover.kind === "broken"} />;
  if (cover.kind === "broken" || (!packName && !cover.platform)) return fallback;
  return (
    <CatalogArtwork className="version-cover"
      project={cover.platform && {source: cover.platform.source, id: cover.platform.project_id}}
      legacyPack={packName ? { name: packName, game, preferredSource } : undefined}>
      {fallback}
    </CatalogArtwork>
  );
}

export function DiskVersionCover({
  entry,
  managedId,
  revision,
}: {
  entry: LocalVersionEntry;
  managedId?: string;
  revision?: number;
}) {
  return (
    <VersionArtwork
      packName={entry.version_id}
      game={entry.minecraft_version}
      cover={entry.cover}
      revision={revision}
      instanceId={entry.instance_id ?? managedId}
      loaderId={entry.loader === "standard" ? undefined : entry.loader}
    />
  );
}

export function versionSubtitle(instance: InstanceSummary) {
  return instance.components
    .map(({ id, version }) =>
      id === "game" ? `Minecraft ${version}` : `${loaderLabel(id)} ${version}`,
    )
    .join(" · ");
}

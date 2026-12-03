import { useState, useSyncExternalStore, type ReactNode } from "react";
import {
  knownProjectIcon,
  matchedPackIcon,
  projectIconUrl,
  subscribeProjectArt,
} from "../lib/projectArtwork";

type Props = {
  project?: { source?: string; id?: string; icon?: string };
  legacyPack?: { name: string; game?: string; preferredSource?: string };
  className?: string;
  children: ReactNode;
};
export default function CatalogArtwork({
  project,
  legacyPack,
  className,
  children,
}: Props) {
  const url = useSyncExternalStore(subscribeProjectArt, () =>
    project
      ? (projectIconUrl(project.icon) ??
        knownProjectIcon(project.source, project.id))
      : matchedPackIcon(
          legacyPack?.name,
          legacyPack?.game,
          legacyPack?.preferredSource,
        ),
  );
  const [failed, setFailed] = useState("");
  if (!url || failed === url) return children;
  return (
    <img
      className={className}
      src={url}
      alt=""
      aria-hidden="true"
      referrerPolicy="no-referrer"
      loading="lazy"
      decoding="async"
      title={
        project
          ? "下载项目的图标"
          : "按名称和游戏版本匹配的目录图标；不代表已验证安装来源。"
      }
      onError={() => setFailed(url)}
    />
  );
}

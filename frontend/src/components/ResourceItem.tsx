import { blockImages } from "../lib/coverImages";
import items from "../assets/resource-items.svg?no-inline";
import type { DownloadCategory } from "../lib/downloadCenter";

export default function ResourceItem({
  category,
  size = 28,
  block,
}: {
  category: Exclude<DownloadCategory, "tasks">;
  size?: number;
  block?: "mycelium" | "sand" | "dirt";
}) {
  if (category === "game")
    return <img src={blockImages[block ?? "grass"]} width={size} height={size} alt="" />;
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <use href={items + "#" + category} />
    </svg>
  );
}

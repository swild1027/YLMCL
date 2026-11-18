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
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <use href={items + "#" + (block ?? category)} />
    </svg>
  );
}

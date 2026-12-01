import { ChevronDown, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
export default function WorkbenchGroup({
  title,
  value,
  icon: Icon,
  children,
  open = false,
}: {
  title: string;
  value?: string;
  icon: LucideIcon;
  children: ReactNode;
  open?: boolean;
}) {
  return (
    <details className="workbench-group" open={open || undefined}>
      <summary>
        <Icon size={19} />
        <strong>{title}</strong>
        <span>{value}</span>
        <ChevronDown size={15} />
      </summary>
      <div className="workbench-fields">{children}</div>
    </details>
  );
}

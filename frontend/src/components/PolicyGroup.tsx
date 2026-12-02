import { ChevronDown, type LucideIcon } from "lucide-react";

export function PolicyGroup({
  title,
  summary,
  icon: Icon,
  children,
  open = false,
  scope,
}: {
  title: string;
  summary: string;
  icon: LucideIcon;
  children: React.ReactNode;
  open?: boolean;
  scope?: string;
}) {
  return (
    <details className="default-policy-group" open={open || undefined}>
      <summary>
        <Icon size={20} />
        <b>{title}</b>
        <span className="policy-value">
          <span>{summary}</span>
          {scope && <small>{scope}</small>}
        </span>
        <ChevronDown size={15} />
      </summary>
      <div className="default-policy-editor">{children}</div>
    </details>
  );
}

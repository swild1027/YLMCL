import { useState, type ReactNode } from "react";

export default function Reveal({
  children,
  open,
  id,
  className,
}: {
  children: ReactNode;
  open: boolean;
  id?: string;
  className?: string;
}) {
  const [visited, setVisited] = useState(open);
  if (open && !visited) setVisited(true);
  return (
    <div
      id={id}
      className={className ? "ui-reveal " + className : "ui-reveal"}
      data-open={open}
      inert={!open}
    >
      <div className="ui-reveal-content">{visited && children}</div>
    </div>
  );
}

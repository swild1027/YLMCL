import { useState, type ReactNode } from "react";

/** Native disclosure and keyboard behavior, without formatting large hidden snapshots. */
export default function EvidenceDetails({
  title,
  text,
  hint,
  copyLabel,
  className,
}: {
  title: ReactNode;
  text: () => string;
  hint?: ReactNode;
  copyLabel?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className={["evidence-disclosure", className].filter(Boolean).join(" ")}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{title}</summary>
      {open && (
        <>
          {hint && <p>{hint}</p>}
          {copyLabel ? (
            <textarea
              readOnly
              aria-label={copyLabel}
              value={text()}
              onFocus={(event) => event.target.select()}
            />
          ) : (
            <pre className="native-log" tabIndex={0}>
              {text()}
            </pre>
          )}
        </>
      )}
    </details>
  );
}

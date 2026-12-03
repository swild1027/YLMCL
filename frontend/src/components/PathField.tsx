import { useId, useState } from "react";
import { FolderOpen } from "lucide-react";
import { getErrorMessage } from "../lib/gateway";

export default function PathField({
  label,
  value,
  onChange,
  choose,
  placeholder,
  hint,
  disabled,
  required,
  inline,
  focusOnMount,
  list,
}: {
  label: string;
  value: string;
  onChange: (path: string) => void;
  choose: () => Promise<string | null>;
  placeholder?: string;
  hint?: string;
  disabled?: boolean;
  required?: boolean;
  inline?: boolean;
  focusOnMount?: boolean;
  list?: string;
}) {
  const id = useId();
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState("");

  async function browse() {
    setChoosing(true);
    setError("");
    try {
      const path = await choose();
      if (path) onChange(path);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setChoosing(false);
    }
  }

  return (
    <div className={inline ? "version-field" : "field"}>
      <label htmlFor={id}>{label}</label>
      <div className="path-field">
        <div className="path-field-input">
          <input
            id={id}
            autoFocus={focusOnMount}
            list={list}
            value={value}
            placeholder={placeholder}
            aria-describedby={hint || error ? id + "-hint" : undefined}
            disabled={disabled || choosing}
            required={required}
            spellCheck={false}
            onChange={(event) => {
              setError("");
              onChange(event.target.value);
            }}
          />
          <button
            type="button"
            className="button"
            aria-label={"浏览：" + label}
            disabled={disabled || choosing}
            onClick={() => void browse()}
          >
            <FolderOpen size={16} aria-hidden="true" />
            {choosing ? "正在选择…" : "浏览"}
          </button>
        </div>
        {error || hint ? (
          <small id={id + "-hint"} role={error ? "alert" : undefined}>
            {error || hint}
          </small>
        ) : null}
      </div>
    </div>
  );
}

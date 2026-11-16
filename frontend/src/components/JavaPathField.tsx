import { useEffect, useState } from "react";
import PathField from "./PathField";
import { nativeJava, type JavaRuntime } from "../lib/nativeJavaGateway";
import { getErrorMessage } from "../lib/gateway";

export default function JavaPathField({
  purpose = "game",
  ...props
}: React.ComponentProps<typeof PathField> & {
  purpose?: "game" | "installer";
}) {
  const [runtimes, setRuntimes] = useState<JavaRuntime[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void nativeJava.list().then(
      (result) => {
        if (active) setRuntimes(result.runtimes.filter((r) => r.available));
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, []);
  return (
    <div className="java-path-choice">
      <label className={props.inline ? "version-field" : "field"}>
        <span>{props.label} · 已知环境</span>
        <select
          value={
            runtimes.some((r) => r.path === props.value)
              ? props.value
              : props.value
                ? "custom"
                : ""
          }
          disabled={props.disabled}
          onChange={(event) => {
            if (event.target.value !== "custom")
              props.onChange(event.target.value);
          }}
        >
          <option value="">
            {purpose === "game"
              ? "自动选择，缺少时补齐游戏 Java"
              : "未指定安装器 Java"}
          </option>
          {props.value && !runtimes.some((r) => r.path === props.value) && (
            <option value="custom">自定义路径</option>
          )}
          {runtimes.map((r) => (
            <option value={r.path} key={r.path}>
              {r.version} · {r.architecture} · {r.vendor || r.source}
            </option>
          ))}
        </select>
      </label>
      <PathField {...props} />
      {error && (
        <p className="inline-error" role="alert">
          环境清单读取失败：{error}。仍可输入路径。
        </p>
      )}
    </div>
  );
}

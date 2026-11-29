import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog from "./Dialog";
import { getErrorMessage } from "../lib/gateway";

interface Explanation {
  publication: string;
  number: number;
  isolated: boolean;
  documents: [string, string][];
  total: number;
  examples: string[];
  path: string | null;
  sha1: string | null;
  owned: boolean | null;
}
export default function MaterialOrigin({
  id,
  onClose,
}: {
  id: string;
  onClose: () => void;
}) {
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState({ path: "", revision: 0 });
  const [result, setResult] = useState<Explanation | null>();
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    setResult(undefined);
    setError("");
    void invoke<Explanation | null>("explain_material", {
      instanceId: id,
      relative: query.path || undefined,
    }).then(
      (v) => {
        if (active) setResult(v);
      },
      (e) => {
        if (active) setError(getErrorMessage(e));
      },
    );
    return () => {
      active = false;
    };
  }, [id, query]);
  function search(path: string) {
    setDraft(path);
    setQuery((q) => ({ path, revision: q.revision + 1 }));
  }
  return (
    <Dialog title="查看文件来历" onClose={onClose}>
      <div className="dialog-body form-stack">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            search(draft.trim());
          }}
          className="form-stack"
        >
          <label className="field">
            游戏目录内的文件路径
            <input
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder="例如 libraries/…"
            />
          </label>
          <button className="button">查询安装记录</button>
        </form>
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
        {result === undefined && !error && (
          <p role="status">正在读取安装记录…</p>
        )}
        {result === null && (
          <p>这份游戏还没有受管发布记录。已有外部目录可以照常使用。</p>
        )}
        {result && (
          <>
            <p>
              第 {result.number} 次发布记录了 {result.total} 项材料，采用
              {result.isolated ? "独立" : "共享"}游戏目录。
            </p>
            {result.path && (
              <p role="status">
                {result.owned === null
                  ? "这条路径没有收录。"
                  : result.owned
                    ? "启动器有这份材料的发布依据。"
                    : "安装时发现已有相同文件，记录了校验值和路径。"}{" "}
                {result.sha1 && <code>SHA-1 {result.sha1}</code>}
              </p>
            )}
            <div className="form-stack">
              {result.examples.map((path) => (
                <button
                  key={path}
                  className="text-button material-path"
                  onClick={() => search(path)}
                >
                  {path}
                </button>
              ))}
            </div>
            <details>
              <summary>发布编号与输入摘要</summary>
              <code>{result.publication}</code>
              <ul>
                {result.documents.map(([name, digest]) => (
                  <li key={name}>
                    {name} <code>{digest}</code>
                  </li>
                ))}
              </ul>
            </details>
          </>
        )}
      </div>
    </Dialog>
  );
}

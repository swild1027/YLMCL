import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";
import type { ReceiptTarget } from "../lib/playerJourney";

export default function FileReceipt({ receipt }: { receipt: ReceiptTarget }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="single-file-receipt">
      <button
        className="text-button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {open ? "收起文件核对" : "核对本次安装"}
      </button>
      {open && (
        <section aria-label="本次文件核对">
          <strong>{receipt.file_name}</strong>
          <code>安装时的位置 · {receipt.relative_path}</code>
          <ReceiptFileCheck receipt={receipt} />
        </section>
      )}
    </div>
  );
}

function ReceiptFileCheck({ receipt }: { receipt: ReceiptTarget }) {
  const [status, setStatus] = useState("正在比对磁盘文件与安装收据…");
  const [retry, refresh] = useState(0);
  useEffect(() => {
    let active = true;
    setStatus("正在比对磁盘文件与安装收据…");
    const messages = {
      verified: "文件大小和摘要与收据一致。",
      modified: "磁盘文件已改变，与本次安装的内容不一致。",
      missing: "磁盘上未找到收据中的文件。",
      placement_mismatch: "文件位置与收据中的启停状态不一致。",
    };
    invoke<keyof typeof messages>("check_resource_file", {
      request: {
        instance_id: receipt.instance_id,
        receipt_id: receipt.receipt_id,
      },
    }).then(
      (result) => {
        if (active) setStatus(messages[result] ?? "没有收到可识别的核对结果。");
      },
      (cause) => {
        if (active) setStatus(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [receipt.instance_id, receipt.receipt_id, retry]);
  return (
    <div className="receipt-file-check">
      <span role="status">{status}</span>
      <button
        type="button"
        className="text-button"
        onClick={() => refresh((n) => n + 1)}
      >
        重新核对
      </button>
    </div>
  );
}

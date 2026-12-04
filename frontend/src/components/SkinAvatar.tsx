import { useState, type CSSProperties } from "react";
import { resolveSkin } from "../lib/skins";
import type { Account } from "../lib/types";

export default function SkinAvatar({ account }: { account: Account }) {
  const skin = resolveSkin(account);
  const [failed, setFailed] = useState("");
  const source = skin.source;
  if (failed === source) return <span className="skin-avatar" role="img" aria-label={account.name+" 的皮肤图片未能显示"}>{account.name.slice(0,1)}</span>;
  return (
    <span
      className="skin-avatar"
      role="img"
      aria-label={account.name + " 的皮肤正脸"}
      style={{ "--avatar-texture": `url("${source}")` } as CSSProperties}
    >
      <img
        className="skin-probe"
        src={source}
        alt=""
        onError={() => setFailed(skin.source)}
      />
      <i className="skin-avatar__base" />
      <i className="skin-avatar__hat" />
    </span>
  );
}

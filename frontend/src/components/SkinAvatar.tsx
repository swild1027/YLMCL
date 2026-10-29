import { useState, type CSSProperties } from "react";
import { DEFAULT_SKIN, resolveSkin } from "../lib/skins";
import type { Account } from "../lib/types";

export default function SkinAvatar({ account }: { account: Account }) {
  const skin = resolveSkin(account);
  const [failed, setFailed] = useState("");
  const source = failed === skin.source ? DEFAULT_SKIN : skin.source;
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

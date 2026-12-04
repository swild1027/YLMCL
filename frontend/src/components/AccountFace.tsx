import { useEffect, useState } from "react";
import {
  actualAppearance,
  appearanceTargetKey,
  type AppearanceTarget,
} from "../lib/nativeAppearanceGateway";
import { appearanceAccount } from "../lib/nativeAppearanceStore";
import type { Account } from "../lib/types";
import SkinAvatar from "./SkinAvatar";

export default function AccountFace({
  name,
  accountId,
  instanceId,
}: {
  name: string;
  accountId?: string;
  instanceId?: string;
}) {
  const target: AppearanceTarget = accountId
    ? { kind: "account", id: accountId }
    : instanceId
      ? { kind: "instance", id: instanceId }
      : { kind: "offline" };
  const key = JSON.stringify([appearanceTargetKey(target), name]);
  const [face, setFace] = useState<{ key: string; account?: Account }>();
  useEffect(() => {
    let live = true,
      revision = 0;
    function read() {
      const n = ++revision;
      void actualAppearance(target, (cached) => {
        if (live && n === revision)
          setFace((last) =>
            last?.key === key && last.account
              ? last
              : { key, account: appearanceAccount(cached, true) },
          );
      }).then(
        (s) => {
          if (live && n === revision)
            setFace({ key, account: appearanceAccount(s) });
        },
        () => {
          if (live && n === revision)
            setFace((last) => (last?.key === key ? last : { key }));
        },
      );
    }
    read();
    window.addEventListener("focus", read);
    window.addEventListener("ylmcl:offline-skin", read);
    return () => {
      live = false;
      window.removeEventListener("focus", read);
      window.removeEventListener("ylmcl:offline-skin", read);
    };
  }, [key]);
  if (face?.key === key && face.account)
    return <SkinAvatar account={face.account} />;
  const label =
    name + (face?.key === key ? " 的账号皮肤未能读取" : " 的皮肤正在读取");
  return (
    <span className="skin-avatar" role="img" aria-label={label} title={label}>
      {name.slice(0, 1)}
    </span>
  );
}

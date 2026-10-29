import { memo } from "react";
import type { Cover } from "../lib/types";

const palettes = {
  forest: [
    "#26372f",
    "#526c56",
    "#385340",
    "#233c30",
    "#719264",
    "#9bb48a",
    "#253e3a",
  ],
  mountain: [
    "#333d44",
    "#74868a",
    "#5a6a6c",
    "#424f52",
    "#9caeaa",
    "#d2d9ce",
    "#617c80",
  ],
  cherry: [
    "#493d46",
    "#956f83",
    "#765767",
    "#523e53",
    "#bc91a2",
    "#e6c7ce",
    "#786375",
  ],
  ocean: [
    "#253c43",
    "#4c7b82",
    "#3a6269",
    "#2b4e57",
    "#79a8a0",
    "#b2c8ab",
    "#426e82",
  ],
};

function Terrain({
  cover = "forest",
  className = "",
}: {
  cover?: Cover;
  className?: string;
}) {
  const p = palettes[cover];
  return (
    <svg
      className={`terrain ${className}`}
      viewBox="0 0 1000 400"
      preserveAspectRatio="xMidYMid slice"
      role="img"
      aria-label={
        {
          forest: "方块针叶林与河谷",
          mountain: "方块雪山",
          cherry: "方块樱花山谷",
          ocean: "方块海岸",
        }[cover]
      }
    >
      <rect width="1000" height="400" fill={p[0]} />
      <g fill={p[1]} opacity=".22">
        <path d="M0 222h80v-30h90v-35h100v20h60v-70h90v-30h120v30h70v50h110v-30h100v60h80v25h100v188H0Z" />
      </g>
      <rect x="737" y="53" width="51" height="51" fill={p[5]} opacity=".65" />
      <g fill={p[5]} opacity=".12">
        <path d="M470 70h85v12h44v10H470Zm340 60h80v12h-80ZM90 105h100v12H90Z" />
      </g>
      <path
        d="M330 288v-39h65v-47h64v-53h81v-45h69v38h50v54h69v42h58v50h214v112H0V288Z"
        fill={p[2]}
      />
      <path
        d="M540 149v-45h69v38h50v54h-41v-24h-36v-23Z"
        fill={p[5]}
        opacity={cover === "mountain" ? ".9" : ".17"}
      />
      <path d="M555 204h67v39h63v47h95v110H555Z" fill={p[3]} />
      <path
        d="M0 300h100v-32h93v-30h100v29h72v48h74v22h150v63H0Z"
        fill={p[3]}
      />
      <path
        d="M1000 270H890v-27h-98v34h-75v33h-50v29h-78v61h411Z"
        fill={p[4]}
      />
      <path
        d="M1000 290H890v-27h-98v34h-75v33h-50v29h-78v41h411Z"
        fill={p[3]}
      />
      <path
        d="M490 315h110v20h-47v25h110v20h80v20H400v-21h63v-34h27Z"
        fill={p[6]}
      />
      <g fill={p[4]}>
        {[140, 240, 350, 690, 810, 930].map((x, i) => (
          <g
            key={x}
            transform={`translate(${x} ${[210, 195, 230, 230, 187, 205][i]})`}
          >
            <rect x="-5" y="38" width="10" height="55" fill={p[2]} />
            <path
              d={
                cover === "cherry"
                  ? "M-34 8h68v47H-34z M-46 20h92v26h-92Z"
                  : "M-10 0h20v19h13v20h13v21h-72V39h13V19h13Z"
              }
            />
            <path d="M0 14h10v20h13v22H0Z" fill={p[1]} opacity=".6" />
          </g>
        ))}
      </g>
      <g fill={p[4]} opacity=".45">
        <rect x="60" y="330" width="40" height="8" />
        <rect x="170" y="365" width="75" height="8" />
        <rect x="295" y="311" width="40" height="7" />
        <rect x="832" y="345" width="60" height="8" />
      </g>
      <g fill={p[5]} opacity=".5">
        <rect x="767" y="323" width="4" height="5" />
        <rect x="784" y="331" width="4" height="5" />
        <rect x="200" y="303" width="4" height="5" />
      </g>
    </svg>
  );
}
export default memo(Terrain);

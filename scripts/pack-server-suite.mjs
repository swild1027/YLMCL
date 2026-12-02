import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, sign } from "node:crypto";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const frontend = createRequire(path.join(root, "frontend/package.json"));
const { createElement } = frontend("react");
const { renderToStaticMarkup } = frontend("react-dom/server");
const icons = frontend("lucide-react");
const { buildSync } = frontend("esbuild");
const [binary, privateKey, destination, permissionBridge] = process.argv.slice(2);
if (!binary || !privateKey || !destination || !permissionBridge) {
  throw Error(
    "Usage: node scripts/pack-server-suite.mjs <release exe> <Ed25519 PEM> <new package.zip> <built YlmclPermissions.jar>",
  );
}
const key = fs.readFileSync(privateKey);
const expected = Buffer.from(process.env.YLMCL_SUITE_PUBLIC_KEY || "", "hex");
const pub = createPublicKey(key).export({ format: "jwk" });
if (
  pub.crv !== "Ed25519" ||
  !Buffer.from(pub.x, "base64url").equals(expected)
) {
  throw Error("Signing key does not match the host trust key");
}
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ylmcl-suite-pack-"));
try {
  const inputs = new Map([
    ["ylmcl-server-suite.exe", binary],
    ["YlmclPermissions.jar", permissionBridge],
    ["command_block.png", path.join(root, "frontend/src/assets/covers/command_block.png")],
    ...["index.html", "console.css", "console.js"].map((name) => [
      name,
      path.join(root, "server-suite-ui", name),
    ]),
  ]);
  const files = {};
  for (const [name, source] of inputs) {
    let bytes = fs.readFileSync(source);
    if (name === "index.html") {
      bytes = Buffer.from(
        bytes
          .toString("utf8")
          .replace(
            "__NAV_ICONS__",
            [
              "Users",
              "LayoutDashboard",
              "SlidersHorizontal",
              "FileCog",
              "Play",
              "Square",
              "Puzzle",
              "Archive",
              "Plus",
              "FolderOpen",
              "ArrowUpRight",
              "Server",
            ]
              .map(
                (key) =>
                  `<template id="icon-${key}">${renderToStaticMarkup(createElement(icons[key], { size: 18, strokeWidth: 1.65, "aria-hidden": true }))}</template>`,
              )
              .join(""),
          ),
      );
    } else if (name === "console.js") {
      const yaml = buildSync({
        stdin: {
          contents:
            'export {parseDocument, isMap, isSeq, isScalar} from "yaml";',
          resolveDir: path.join(root, "frontend"),
        },
        platform: "browser",
        bundle: true,
        write: false,
        format: "iife",
        globalName: "SuiteYaml",
        minify: true,
        banner: {
          js:
            "/*\n" +
            fs.readFileSync(
              path.join(
                path.dirname(frontend.resolve("yaml/package.json")),
                "LICENSE",
              ),
              "utf8",
            ) +
            "\n*/",
        },
      }).outputFiles[0].contents;
      bytes = Buffer.concat([
        bytes,
        Buffer.from("\n"),
        buildSync({
          entryPoints: [path.join(root, "frontend/src/lib/actionHints.ts")],
          format: "iife", globalName: "SuiteActionHints", bundle: true, write: false,
          footer: { js: "const dismissSuiteHint = SuiteActionHints.installActionHints();" },
        }).outputFiles[0].contents,
        buildSync({
          stdin: {contents: 'export {Virtualizer, observeElementRect, observeElementOffset, elementScroll} from "@tanstack/virtual-core";', resolveDir: path.join(root,"frontend")},
          platform: "browser", bundle: true, write: false, format: "iife", globalName: "SuiteVirtual", minify: true,
          banner: {js: "/*\n" + fs.readFileSync(path.join(root, "frontend/node_modules/@tanstack/virtual-core/LICENSE"), "utf8") + "\n*/"},
        }).outputFiles[0].contents,
        yaml,
        ...[
          "workspace.js",
          "panels.js",
          "dashboard.js",
          "virtual-list.js",
          "jvm-editor.js",
          "terminal.js",
          "config-editor.js",
          "backup-timeline.js",
          "worldpoints.js",
          "duty.js",
        ].flatMap((entry) => [
          Buffer.from("\n"),
          fs.readFileSync(path.join(root, "server-suite-ui", entry)),
        ]),
      ]);
    } else if (name === "console.css") {
      bytes = Buffer.concat([
        fs.readFileSync(path.join(root, "frontend/src/launcher-theme.css")),
        bytes,
        fs.readFileSync(path.join(root,"server-suite-ui/duty.css")),
        fs.readFileSync(path.join(root,"server-suite-ui/workspace.css")),
        fs.readFileSync(path.join(root,"frontend/src/components/action-hints.css")),
      ]);
    }
    fs.writeFileSync(path.join(dir, name), bytes);
    files[name] = {
      size: bytes.length,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    };
  }
  const version = fs
    .readFileSync(
      path.join(root, "crates/ylmcl-server-suite/Cargo.toml"),
      "utf8",
    )
    .match(/^version = "([^"]+)"/m)[1];
  const manifest = Buffer.from(
    JSON.stringify({
      id: "ylmcl.server-suite",
      version,
      platform: "windows-x64",
      protocol: 1,
      files,
    }),
  );
  fs.writeFileSync(path.join(dir, "release.json"), manifest);
  fs.writeFileSync(path.join(dir, "release.sig"), sign(null, manifest, key));
  const result = spawnSync(
    "pwsh",
    [
      "-NoProfile",
      "-Command",
      "$ErrorActionPreference='Stop'; [IO.Compression.ZipFile]::CreateFromDirectory($env:YLMCL_PACK_DIR,$env:YLMCL_PACK_OUT)",
    ],
    {
      stdio: "inherit",
      env: {
        ...process.env,
        YLMCL_PACK_DIR: dir,
        YLMCL_PACK_OUT: path.resolve(destination),
      },
    },
  );
  if (result.status !== 0) throw Error("Could not create package");
} finally {
  for (const file of [
    "command_block.png",
    "ylmcl-server-suite.exe",
    "index.html",
    "console.css",
    "console.js",
    "release.json",
    "release.sig",
    "YlmclPermissions.jar",
  ])
    fs.rmSync(path.join(dir, file), { force: true });
  fs.rmdirSync(dir);
}

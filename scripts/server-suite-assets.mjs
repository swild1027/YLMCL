// Build the offline UI independently of an executable or signing credentials.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
const root = fileURLToPath(new URL("../", import.meta.url));
const ui = path.join(root, "server-suite-ui");
const frontend = createRequire(path.join(root, "frontend/package.json"));
const { createElement } = frontend("react");
const { renderToStaticMarkup } = frontend("react-dom/server");
const icons = frontend("lucide-react");
const { build } = frontend("esbuild");
const { transformAsync } = frontend("@babel/core");
const reactCompiler = frontend.resolve("babel-plugin-react-compiler");
function suiteHtml() {
  return Buffer.from(
    fs
      .readFileSync(path.join(ui, "index.html"), "utf8")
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
              "Download",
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
}
const scripts = [
  "console.js",
  "workspace.js",
  "panels.js",
  "dashboard.js",
  "virtual-list.js",
  "terminal.js",
  "config-editor.js",
  "maintenance-page.js",
  "backup-timeline.js",
  "worldpoints.js",
  "duty.js",
];
export async function buildSuiteAssets() {
  const libs = [
    "react",
    "react-dom",
    "scheduler",
    "lucide-react",
    "yaml",
    "@tanstack/virtual-core",
  ];
  const notices = libs
    .map((lib) => {
      const from =
        lib === "scheduler"
          ? createRequire(frontend.resolve("react-dom/package.json"))
          : frontend;
      return fs.readFileSync(
        path.join(path.dirname(from.resolve(lib + "/package.json")), "LICENSE"),
        "utf8",
      );
    })
    .join("\n");
  const result = await build({
    entryPoints: [path.join(root, "frontend/src/suite/entry.tsx")],
    format: "iife",
    globalName: "SuiteViews",
    bundle: true,
    platform: "browser",
    jsx: "automatic",
    define: { "process.env.NODE_ENV": '"production"' },
    minify: true,
    write: false,
    plugins: [{
      name: "suite-react-compiler",
      setup(build) {
        build.onLoad({ filter: /\.[jt]sx?$/ }, async ({ path: filename }) => {
          if (!filename.startsWith(path.join(root, "frontend", "src") + path.sep)) return;
          const loader = path.extname(filename).slice(1);
          const output = await transformAsync(await fs.promises.readFile(filename, "utf8"), {
            filename,
            babelrc: false,
            configFile: false,
            parserOpts: { plugins: [
              ...(loader.startsWith("ts") ? ["typescript"] : []),
              ...(loader.endsWith("x") ? ["jsx"] : []),
            ] },
            plugins: [reactCompiler],
          });
          return { contents: output.code, loader };
        });
      },
    }],
  });
  const componentBundle = result.outputFiles[0].text;
  // Unmigrated pages still use the console's shared scope. New pages use ES imports.
  const js = [
    "/*\n" + notices + "\n*/",
    componentBundle,
    "const dismissSuiteHint = SuiteViews.installActionHints(); SuiteViews.installChoiceMenus(); SuiteViews.installControlPress();",
    ...scripts.map((name) => fs.readFileSync(path.join(ui, name), "utf8")),
  ].join("\n");
  const css = [
    "frontend/src/launcher-theme.css",
    "server-suite-ui/console.css",
    "server-suite-ui/duty.css",
    "server-suite-ui/workspace.css",
    "server-suite-ui/react-pages.css",
    "server-suite-ui/catalog.css",
    "frontend/src/components/action-hints.css",
    "frontend/src/design/reading.css",
    "server-suite-ui/reading.css",
    "frontend/src/design/control-feedback.css",
    "frontend/src/design/control-press.css",
    "frontend/src/design/disclosure.css",
  ]
    .map((name) => fs.readFileSync(path.join(root, name), "utf8"))
    .join("\n");
  return {
    "index.html": suiteHtml(),
    "console.js": Buffer.from(js),
    "console.css": Buffer.from(css),
  };
}

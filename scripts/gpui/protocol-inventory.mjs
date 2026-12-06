// Source index, not a coverage score. Literal references, type declarations and
// dynamic dispatch are different evidence. No applications, credentials or RPCs are opened.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
const root = fileURLToPath(new URL("../../", import.meta.url));
const ts = createRequire(
  new URL("../../frontend/package.json", import.meta.url),
)("typescript");
const read = (file) => fs.readFile(path.join(root, file), "utf8");
const lib = await read("frontend/src-tauri/src/lib.rs");
const registry = lib.match(/tauri::generate_handler!\[([\s\S]*?)\]\)/)?.[1];
if (!registry) throw Error("Tauri command registry not found");
const bindings = new Map(),
  operations = new Map();
for (const item of registry
  .split(",")
  .map((v) => v.trim())
  .filter(Boolean)) {
  const parts = item.split("::");
  if (parts.length !== 2 || parts.some((p) => !/^\w+$/.test(p)))
    throw Error("Unrecognized registry entry: " + item);
  const [module, name] = parts;
  const owner = "frontend/src-tauri/src/" + module + ".rs",
    rs = await read(owner);
  const declarations = [
    ...rs.matchAll(new RegExp("\\bfn\\s+" + name + "\\s*\\(", "g")),
  ].map((m) => {
    const start = m.index,
      body = rs.indexOf("{", start);
    return {
      line: rs.slice(0, start).split("\n").length,
      signature: rs.slice(start, body).replace(/\s+/g, " ").trim(),
    };
  });
  if (!declarations.length || bindings.has(name))
    throw Error("Unresolved or duplicate registration: " + item);
  bindings.set(name, { owner, declarations, references: [] });
}
const folders = ["frontend/src", "server-suite-ui"];
const files = ts.sys.readDirectory(
  root,
  [".ts", ".tsx", ".js"],
  undefined,
  folders.map((p) => p + "/**/*"),
);
for (const absolute of files.sort()) {
  const file = path.relative(root, absolute).replaceAll("\\", "/"),
    src = ts.createSourceFile(
      file,
      await read(file),
      ts.ScriptTarget.Latest,
      true,
    );
  function visit(n) {
    if (ts.isStringLiteralLike(n)) {
      const parent = n.parent,
        call =
          ts.isCallExpression(parent) && parent.arguments[0] === n
            ? parent.expression.getText(src)
            : null;
      const prop =
        ts.isPropertyAssignment(parent) && parent.initializer === n
          ? parent.name.getText(src)
          : null;
      const loc = {
        file,
        line: src.getLineAndCharacterOfPosition(n.getStart(src)).line + 1,
      };
      if (bindings.has(n.text))
        bindings
          .get(n.text)
          .references.push({
            ...loc,
            kind: call ? "call" : prop ? "dispatch-value" : "literal",
            ...(call ? { callee: call } : prop ? { property: prop } : {}),
          });
      if (
        (call && /(^|\.)(rpc|mutate|catalogRead)$/.test(call)) ||
        (prop === "op" &&
          (file.includes("suite/") ||
            file.includes("ServerConsoleHost") ||
            file.startsWith("server-suite-ui/")))
      ) {
        const list = operations.get(n.text) || [];
        list.push({ ...loc, expression: call || "op" });
        operations.set(n.text, list);
      }
    }
    ts.forEachChild(n, visit);
  }
  visit(src);
}
const out = {
  meaning:
    "源码索引，不是操作或验收证明。无字面引用可能为间接调用；有引用也不代表 UI 可达。签名套件还需要追宿主转发和运行时分派。",
  nativeCommands: Object.fromEntries(bindings),
  suiteLiteralOperations: Object.fromEntries(
    [...operations].sort(([a], [b]) => a.localeCompare(b)),
  ),
};
if (process.argv[2])
  await fs.writeFile(process.argv[2], JSON.stringify(out, null, 2) + "\n", {
    flag: "wx",
  });
else process.stdout.write(JSON.stringify(out, null, 2) + "\n");

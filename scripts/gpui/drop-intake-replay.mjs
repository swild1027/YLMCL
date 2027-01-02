// Exercise GPUI's file drag events in a fresh hidden launcher. The fixtures
// contain no runnable game. A local test-signed suite may optionally be supplied.
import assert from "node:assert/strict";
import { crc32, deflateSync } from "node:zlib";
import { u16, u32, zip } from "./sample-zip.mjs";
import { mkdir, writeFile, readFile, readdir, realpath, rm, copyFile, lstat } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

// The write profile confirms only generated samples. It is intentionally
// separate to keep the read-only routing checks below the session limits.
const [binary, output, mode = "player", suite] = process.argv.slice(2);
assert(binary && output && ["player", "operator", "mcdr", "write", "extra"].includes(mode));
const profile = ["operator","mcdr"].includes(mode) ? "operator" : "player";
const root = resolve(output);
await mkdir(root);
process.env.TEMP = process.env.TMP = root;
process.env.APPDATA = join(root, "data");
await mkdir(process.env.APPDATA);
for (const k of [
  "YLMCL_REPLAY_LIBRARY",
  "YLMCL_REPLAY_OPERATOR",
  "YLMCL_REPLAY_PRISM",
  "YLMCL_CURSEFORGE_API_KEY",
])
  delete process.env[k];
if (profile === "player") process.env.YLMCL_REPLAY_LIBRARY = "installed";
const trace = join(root, "trace");
const files = join(trace, "drop-samples");
const app = await startReplay({ binary, profile, output: trace });
const captured = [];
let shellCopies = 0;
let sampleIdentity;
const id = (id) => ({ by: "id", id });
const call = async (op, fields = {}) => {
  const r = await app.send({ op, ...fields });
  assert(r.ok, JSON.stringify(r).slice(-390));
  return r.result;
};
const all = async () => (await call("inspect", { limit: 200 })).elements;
const status = async () => await call("inspect", { query: "intake", limit: 1 });
const pause = (ms) => call("pause", { ms });
const wait = (key, absent = false) => call("wait_for", { target: id(key), timeout_ms: 5000, absent });
const click = async (key) => {
  await wait(key);
  let previous = "";
  for (let i = 0; i < 12; i++) {
    const element = (await call("inspect", { query: key, limit: 12 })).elements.find(
      (x) => x.id === key,
    );
    if (element && !element.disabled) {
      const box = JSON.stringify(element.bounds);
      if (previous === box && i > 1) return call("click", { target: id(key) });
      previous = box;
    }
    await pause(95);
  }
  throw new Error("Target did not settle: " + key);
};
const escape = async () => {
  await call("press", { key: "escape" });
  await pause(360);
};
const capture = async (key) => {
  await pause(370);
  const state = await status();
  assert(!state.active && !state.pressed);
  const f = await call("screenshot");
  await copyFile(f.path, join(root, key + ".png"));
  captured.push({ key, page: state.page, ...state.intake, width: f.width, height: f.height });
};
const enter = (...names) => call("file_drop", { action: "enter", names });
const release = () => call("file_drop", { action: "submit" });
const drop = async (...names) => {
  // Let a just-dismissed GPUI dialog finish leaving the hit-test tree.
  await pause(320);
  if (names.length === 1) {
    const r = await call("file_drop", { action: "shell", names });
    assert.equal(r.shell_copy, true);
    shellCopies++;
  } else {
    await enter(...names);
    await release();
  }
  await pause(220);
};
const write = (name, data) => writeFile(join(files, name), data);
const buf = (o) => Buffer.from(JSON.stringify(o));
function png(w, h) {
  const be = (n) => {
    const b = Buffer.alloc(4);
    b.writeUInt32BE(n);
    return b;
  };
  const chunk = (key, data) => {
    const c = Buffer.concat([Buffer.from(key), data]);
    return Buffer.concat([be(data.length), c, be(crc32(c))]);
  };
  const px = Buffer.alloc(h * (w * 4 + 1));
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++)
      px.writeUInt32BE(x < w / 2 ? 0x4daf87ff : 0x345abaff, y * (w * 4 + 1) + 1 + x * 4);
  return Buffer.concat([
    Buffer.from("89504e470d0a1a0a", "hex"),
    chunk("IHDR", Buffer.concat([be(w), be(h), Buffer.from([8, 6, 0, 0, 0])])),
    chunk("IDAT", deflateSync(px)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
const nameplate = buf({ id: "One", type: "release", mainClass: "net.minecraft.client.main.Main" });
const prism = buf({ formatVersion: 1, components: [{ uid: "net.minecraft", version: "1.20.4" }] });
const plain = {
  manifestType: "minecraftModpack",
  manifestVersion: 1,
  minecraft: { version: "1.20.1", modLoaders: [] },
  files: [],
  name: "秋日",
  version: "1.0",
  overrides: "overrides",
};
const packs = [
  [
    "风过山谷.mrpack",
    "Modrinth",
    zip({
      "modrinth.index.json": buf({
        formatVersion: 1,
        game: "minecraft",
        versionId: "1",
        name: "风过山谷",
        files: [],
        dependencies: { minecraft: "1.21.1" },
      }),
    }),
  ],
  ["橡树林.zip", "CurseForge", zip({ "manifest.json": buf(plain) })],
  [
    "栖木.ZIP",
    "Prism / MultiMC",
    zip({
      "Cloud/mmc-pack.json": prism,
      "Cloud/instance.cfg": "name=Cloud",
      "Cloud/.minecraft/options.txt": "lang:zh_cn",
    }),
  ],
  ["林场.zip", "HMCL", zip({ "modpack.json": "{}", "minecraft/pack.json": "{}" })],
  ["萤石.zip", "MCBBS", zip({ "mcbbs.packmeta": buf({ ...plain, addons: [] }) })],
  ["完整游戏.zip", "完整客户端", zip({ "Client/.minecraft/versions/One/One.json": nameplate })],
  ["索引.zip", "packwiz", zip({ "cloud/pack.toml": "name='Cloud'" })],
  ["寒原.json", "FTB", buf({ targets: [] })],
  ["飞行.JSON", "Solder", buf({ minecraft: "1.12", mods: [] })],
  ["星空.json", "ATLauncher", buf({ noConfigs: true })],
];
async function createSamples() {
  await mkdir(files);
  sampleIdentity = await lstat(files, { bigint: true });
  await write(".ylmcl-test-root", "");
  for (const [file, , bytes] of packs) await write(file, bytes);
  await write("冲突.zip", zip({ "release.sig": "invalid", "modrinth.index.json": "{}" }));
  await write(
    "签名错误.zip",
    zip({
      "release.json": "{}",
      "release.sig": "invalid",
      "ylmcl-server-suite.exe": "",
    }),
  );
  await write("坏包.zip", "invalid");
  await write(
    "模组.jar",
    zip({
      "fabric.mod.json": buf({
        schemaVersion: 1,
        id: "samplemod",
        name: "Sample Mod",
        version: "1.0.0",
      }),
    }),
  );
  await write(
    "方块.zip",
    zip({
      "pack.mcmeta": buf({ pack: { pack_format: 15, description: "Sample" } }),
      "assets/drop/lang/zh_cn.json": "{}",
    }),
  );
  await write("天光.zip", zip({ "shaders/gbuffers_basic.fsh": "void main(){}" }));
  const level = Buffer.from([
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 227, 98, 96, 224, 98, 96, 113, 73, 44, 73, 228, 96, 224, 244, 73,
    45, 75, 205, 241, 75, 204, 77, 5, 138, 164, 230, 230, 51, 51, 112, 131, 36, 194, 82, 139, 138, 51,
    243, 243, 24, 24, 120, 59, 25, 24, 0, 27, 218, 114, 145, 48, 0, 0, 0,
  ]);
  await write("独立世界.zip", zip({ "Demo/level.dat": level }));
  await write("人物.png", png(64, 64));
  await write("屏幕.png", png(320, 144));
  const bundle = buf({
    pictures: [],
    tracks: [],
    scene: { active: null, unavailablePreset: false, rotate: false, framing: {} },
    music: { volume: 60, autoplay: false, shuffle: false, pauseInGame: true },
  });
  await write(
    "旧资料.ylmcl-media",
    Buffer.concat([Buffer.from("YLMCLMEDIA1\n"), u32(bundle.length), bundle]),
  );
  await write(
    "布局.json",
    buf({
      format: "ylmcl-home/1",
      layout: { library: true, resources: true, order: "resources", note: "今晚修铁路" },
    }),
  );
  await write(
    "对单.json",
    buf({
      format: 2,
      declared_vanilla: true,
      unknown_components: 0,
      loaders: {},
      mods: [],
      unknown_files: 0,
    }),
  );
  await write(
    "偏好.json",
    buf({
      format: "ylmcl-preferences/1",
      appearance: { theme: "light", biome: "cherry", reduceMotion: false },
      windowPolicy: "keep_open",
      workspace: {},
      game: {
        transfers: {
          sources: { file_downloads: "official_first", version_list: "official_first" },
          download: { concurrency: "guarded", speed_limit: "unlimited" },
        },
        isolation: "off",
        window: { mode: "default" },
      },
    }),
  );
  await write(
    "临时曲目.wav",
    Buffer.concat([
      Buffer.from("RIFF"),
      u32(164),
      Buffer.from("WAVEfmt "),
      u32(16),
      u16(1),
      u16(1),
      u32(8000),
      u32(16000),
      u16(2),
      u16(16),
      Buffer.from("data"),
      u32(128),
      Buffer.alloc(128),
    ]),
  );
  await write(
    "迁出.zip",
    zip({
      "YLMCL-MIGRATION.json": buf({ format: "ylmcl-native-game-data", version: 1 }),
      "options.txt": "lang:zh_cn",
    }),
  );
  await mkdir(join(files, "林地实例/.minecraft/config"), { recursive: true });
  await write("林地实例/instance.cfg", "name=Cloud\n");
  await write("林地实例/mmc-pack.json", prism);
  await write("林地实例/.minecraft/config/example.toml", "test=true\n");
  await mkdir(join(files, "MCDR/server"), {recursive:true});
  await mkdir(join(files, "MCDR/mcdr"));
  await mkdir(join(files, "MCDR/plugins"));
  await write("MCDR/permission.yml","level: 0\n");
  await write("MCDR/config.yml","working_directory: server\nstart_command: start.bat\nhandler: vanilla_handler\nplugin_directories: [plugins]\n");
  await write("MCDR/server/server.properties","server-port=25566\n");
  await write("MCDR/server/fabric-server-launcher.properties","serverJar=server.jar\n");
  await mkdir(join(files, "服务器/config"), { recursive: true });
  await write("服务器/config/paper-global.yml", "_version: 27\n");
  await write(
    "DropFixture.jar",
    zip({
      "plugin.yml":
        "name: DropFixture\nversion: 1.0.0\nmain: local.test.NoEntry\napi-version: '1.20'\n",
    }),
  );

  await write("服务器/server.properties", "server-port=25565\n");
  if (suite) await copyFile(suite, join(files, "测试套件.zip"));
}
async function verifyPacks() {
  await enter(packs[0][0]);
  await wait("local-drop-hint");
  await capture("01-hover");
  await call("file_drop", { action: "cancel" });
  await wait("local-drop-hint", true);
  assert.equal((await status()).intake.drag, false);
  const invalid = await app.send({ op: "file_drop", action: "enter", names: ["../other.zip"] });
  assert.equal(invalid.ok, false);
  for (const [file, format] of packs) {
    await drop(file);
    await wait("pack-recognized");
    const tag = (await all()).find((x) => x.id === "pack-recognized");
    assert.equal(tag.label, format);
    console.log("recognized", format);
    if (file === packs[0][0]) {
      await capture("02-pack");
      await drop(packs[1][0]);
      assert.equal((await all()).find((x) => x.id === "pack-recognized").label, format);
    }
    assert.equal((await status()).intake.tasks, 0);
    await click("pack-cancel");
    await wait("pack-install", true);
    await pause(340);
    if(file === packs[0][0]) {
      await click("drop-dismiss-global");
      await wait("drop-resume-global", true);
    }
  }
  for (const files of [["冲突.zip"], ["坏包.zip"], ["模组.jar", "屏幕.png"]]) {
    await drop(...files);
    const v = await status();
    assert(!v.intake.dialog && !v.intake.sheet && !v.intake.tasks);
  }
}
async function player() {
  await verifyPacks();
  await drop("迁出.zip");
  await wait("drop-extract");
  await capture("16-migration");
  await escape();
  await drop("临时曲目.wav");
  await wait("drop-music");
  await capture("17-music");
  await escape();
  await drop("偏好.json");
  await wait("backup-cancel");
  await capture("18-preferences");
  await click("backup-cancel");
  await pause(340);
  await drop("人物.png");
  await wait("drop-picture");
  await capture("03-skin");
  await click("local-drop-dismiss");
  await pause(350);
  await drop("屏幕.png", "人物.png");
  await wait("drop-collection");
  await click("local-drop-dismiss");
  await pause(360);
  await drop("屏幕.png");
  await click("drop-picture");
  await wait("scene-cancel");
  await capture("04-picture");
  await click("scene-cancel");
  await pause(350);
  await drop("布局.json");
  await wait("drop-layout");
  await escape();
  await drop("旧资料.ylmcl-media");
  await wait("media-migration-cancel");
  await capture("05-media");
  await click("media-migration-cancel");
  await drop("独立世界.zip");
  await wait("drop-game-0");
  await capture("06-games");
  await click("drop-game-0");
  await wait("cancel-world");
  await capture("07-world");
  await click("cancel-world");
  await drop("模组.jar");
  await wait("drop-resource-warning");
  assert(!(await all()).some(c=>c.id==="drop-game-0"));
  await capture("08-mod");
  await click("drop-cancel-resource");
  await drop("方块.zip");
  await wait("drop-resource-warning");
  await click("drop-advanced");
  await wait("simple-pack-review");
  await capture("09-resource");
  await click("addon-customize");
  await wait("addon-pick-file");
  await capture("09-resource-options");
  await escape();
  await click("back-instance");
  await drop("天光.zip");
  await wait("drop-game-0");
  assert.equal((await all()).filter(c=>c.id?.startsWith("drop-game-")).length,3);
  await capture("09-shader");
  await click("local-drop-dismiss");
  await pause(360);
  await drop("对单.json");
  await wait("drop-game-0");
  await pause(350);
  await click("drop-game-0");
  await wait("friend-checklist-result");
  await capture("10-checklist");
  await escape();
  await drop("林地实例");
  await wait("cancel-prism-copy");
  await capture("11-prism");
  await click("cancel-prism-copy");
  await pause(300);
  assert.equal((await status()).intake.tasks, 0);
}
async function writeActions() {
  await drop("独立世界.zip");
  await click("drop-game-0");
  await wait("commit-world");
  if ((await all()).some((x) => x.id === "accept-world-version")) await click("accept-world-version");
  await click("commit-world");
  await wait("locate-world-result");
  await capture("world-committed");
  await drop("模组.jar");
  await wait("drop-resource-warning");
  await click("drop-install-anyway");
  await pause(410);
  const profile=(await readdir(root)).find(n=>n.startsWith("ylmcl-ui-replay-"));
  const chosen=(await call("inspect",{query:"player-stage"})).managed;
  assert(/^i-[a-f0-9-]+$/.test(chosen));
  assert.deepEqual(await readFile(join(root,profile,"instances",chosen,"game/mods/模组.jar")),await readFile(join(files,"模组.jar")));
  await capture("mod-committed");
  await drop("方块.zip");
  await wait("drop-resource-warning");
  await click("drop-advanced");
  await wait("simple-pack-review");
  await capture("resource-confirm");
  await click("addon-apply");
  await wait("addon-result");
  await capture("resource-applied");
  await escape();
  const copy = await readFile(join(files, "林地实例/.minecraft/config/example.toml"));
  await drop("林地实例");
  await wait("confirm-prism-copy");
  await click("confirm-prism-copy");
  await wait("find-imported-game");
  await capture("prism-committed");
  assert.deepEqual(await readFile(join(files, "林地实例/.minecraft/config/example.toml")), copy);
  await click("find-imported-game");
  await wait("library-search");
  await pause(380);
  await drop(packs[0][0]);
  await wait("pack-install");
  await click("pack-install");
  await wait("pack-install", true);
  await wait("launch-completed-game");
  await capture("pack-committed");
  const controls = await all();
  assert(controls.some((c) => c.id === "manage-completed"));
  assert.equal((await status()).intake.tasks, 0);
}

async function extra() {
  await click("home-import");
  await wait("pack-install");
  await drop("寒原.json");
  await wait("pack-recognized");
  await capture("19-empty-dialog");
  assert.equal((await all()).find((c) => c.id === "pack-recognized").label, "FTB");
  await drop("星空.json");
  assert.equal((await all()).find((c) => c.id === "pack-recognized").label, "FTB");
  await click("pack-cancel");
  await pause(420);
  await drop("人物.png");
  await click("drop-preview-skin");
  await pause(1050);
  assert.equal((await status()).intake.dialog, true);
  await capture("20-wardrobe");
  await escape();
  await drop("临时曲目.wav");
  await click("drop-music");
  await pause(550);
  await capture("21-library");
  await drop("布局.json");
  await click("drop-layout");
  await pause(580);
  await capture("22-layout");
  await drop("服务器");
  await wait("activate-suite");
  await escape();
  if (suite) {
    await drop("测试套件.zip");
    await wait("suite-drop-commit");
    await pause(350);
    await copyFile(join(files, "签名错误.zip"), join(files, "测试套件.zip"));
    await click("suite-drop-commit");
    await wait("activate-suite");
    await pause(420);
    assert.equal((await status()).intake.suite, false);
    await capture("23-swapped");
  }
}
async function suites() {
  await drop("签名错误.zip");
  await wait("activate-suite");
  await pause(480);
  assert(!(await status()).intake.suite);
  assert(!(await all()).some((c) => c.id === "suite-drop-commit"));
  await capture("12-reject");
  await escape();
  if (!suite) return;
  await drop("测试套件.zip");
  await wait("suite-drop-commit");
  assert(!(await status()).intake.suite);
  await capture("13-signed");
  await pause(420);
  await click("suite-drop-cancel");
  await wait("suite-drop-commit", true);
  assert(!(await status()).intake.suite);
  await escape();
  await drop("测试套件.zip");
  await wait("suite-drop-commit");
  await pause(310);
  await click("suite-drop-commit");
  await wait("suite-drop-commit", true);
  await wait("server-library");
  await pause(520);
  const current = await status();
  assert.equal(current.page, "operator");
  assert(current.intake.suite);
  await capture("14-operator");
  if (profile === "operator") {
    await drop("MCDR");
    await wait("inspect-mcdr-child");
    assert(!(await all()).some(c => c.id === "register-server"));
    await capture("mcdr-wrapper");
    await click("inspect-mcdr-child");
    await wait("register-server");
    await wait("inspect-mcdr-child", true);
    await capture("mcdr-working-dir");
    assert.equal(await lstat(join(files,"MCDR/server/.ylmcl-server.lease")).then(()=>true,()=>false),false);
    if (mode==="mcdr"){
      const plugin=join(files,"MCDR/plugins/ylmcl_bridge.py");
      await click("register-server");
      await wait("power");
      await capture("mcdr-overview");
      await click("power");
      await wait("mcdrPair");
      await capture("mcdr-approve");
      await assert.rejects(lstat(plugin),{code:"ENOENT"});
      await click("mcdrPair");
      await wait("mcdr-python");
      assert((await lstat(plugin)).isFile());
      await capture("mcdr-panel");
      await call("resize",{width:900,height:620});
      await pause(240);
      await capture("mcdr-small");
      for(const key of ["mcdr-python","mcdr-refresh","mcdr-unpair","mcdr-close"]){
        const control=(await all()).find(x=>x.id===key);
        assert(control && control.bounds.y>=0 && control.bounds.y+control.bounds.height<=620,key);
      }
      await click("mcdr-close");
      await wait("mcdr-close",true);
      await capture("mcdr-idle");
      await click("power");
      await click("mcdr-unpair");
      await wait("mcdrUnpair");
      await capture("mcdr-revoke");
      await click("mcdrUnpair");
      await wait("mcdr-close",true);
      await assert.rejects(lstat(plugin),{code:"ENOENT"});
      return;
    }
  }
  await drop("服务器");
  await wait("register-server");
  await pause(460);
  await capture("15-server");
  if (profile !== "operator") return;
  await click("register-server");
  await wait("register-server", true);
  await pause(980);
  await capture("registered");
  await drop("DropFixture.jar");
  await wait("drop-local-server-0");
  await capture("choose-plugin");
  await click("drop-local-server-0");
  await wait("drop-extension-add");
  await capture("plugin-ready");
  await click("drop-extension-add");
  await wait("drop-extension-add", true);
  await pause(740);
  await capture("plugin-staged");
  assert.equal(
    await lstat(join(files, "服务器/plugins/DropFixture.jar")).then(
      () => true,
      () => false,
    ),
    false,
  );
}
try {
  await createSamples();
  await call("resize", { width: 1040, height: 690 });
  await pause(560);
  if (mode === "write") await writeActions();
  else if (mode === "extra") await extra();
  else if (mode === "player") await player();
  else {
    await drop(packs[0][0]);
    await wait("pack-recognized");
    await click("pack-cancel");
    await pause(250);
    await suites();
  }
  await writeFile(
    join(root, "checks.json"),
    JSON.stringify({ profile, mode, shellCopies, captured }, null, 2),
  );
  console.log("PASS", mode, shellCopies, "shell file gestures,", captured.length, "screenshots");
} catch (e) {
  try {
    console.error(
      "last",
      JSON.stringify(
        (await all())
          .map((x) => x.id)
          .filter(Boolean)
          .slice(-38),
      ),
    );
    await capture("failure");
  } catch {}
  throw e;
} finally {
  try {
    await app.close();
  } finally {
    const f = await lstat(files, { bigint: true });
    if (!sampleIdentity || f.ino !== sampleIdentity.ino || f.dev !== sampleIdentity.dev)
      throw Error("Replaced sample directory");
    if (
      !f.isDirectory() ||
      f.isSymbolicLink() ||
      dirname(await realpath(files)) !== (await realpath(trace)) ||
      basename(files) !== "drop-samples"
    )
      throw Error("Unexpected fixture location");
    await rm(files, { recursive: true, force: true, maxRetries: 4 });
  }
}

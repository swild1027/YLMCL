import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";

// Called only with a fresh --data-dir and the generated WindowProbe jar.
export async function verifyStartupDefaultsWindow({
  invoke,
  evaluate,
  screenshot,
  until,
  instance,
  java,
  zip,
  dir,
}) {
  const job = await invoke("start_download", {
    recipe: {
      kind: "import_pack",
      request: {
        pack: { path: zip, name: "单独配置的测试游戏", java },
        installer_java: null,
      },
    },
  });
  assert.equal(
    (await invoke("wait_download", { id: job.task_id })).state,
    "succeeded",
  );
  const second = (await invoke("list_instances")).instances.find(
    (row) => row.name === "单独配置的测试游戏",
  );
  assert.ok(second && second.id !== instance.id);
  const defaults = await invoke("get_launch_defaults");
  await invoke("add_java", { path: java });
  const configured = {
    ...defaults,
    java: { kind: "range", min: 17, max: 17 },
    memory: { fixed: { megabytes: 1536 } },
    window: { mode: "sized", width: 1152, height: 680 },
    jvm_arguments: ["-Dylmcl.probe=startup-defaults"],
    pre_launch_command: "echo global>>startup-order.txt",
  };
  await invoke("save_launch_defaults", {
    defaults: configured,
    expected: defaults,
  });
  await evaluate("location.hash='settings?section=defaults';void 0");
  await until(
    () =>
      evaluate(
        "document.querySelector('.launch-save small')?.textContent.includes('1536 MiB')",
      ),
    "global preferences read from native store",
  );
  await screenshot("launch-defaults-native.png");
  const setLocal = async (id, settings) =>
    invoke("set_version_settings", { request: { instance_id: id, settings } });
  const original = (
    await invoke("get_version_settings", {
      request: { instance_id: second.id },
    })
  ).settings;
  const firstSettings = (
    await invoke("get_version_settings", {
      request: { instance_id: instance.id },
    })
  ).settings;
  await setLocal(instance.id, { ...firstSettings, java: { kind: "auto" } });
  const results = [];
  // Query the actual main WebView window, not a heuristic process main-window handle.
  const launcherMinimized = () => invoke("plugin:window|is_minimized", {label:"main"});
  async function run(id, mb, width, height, order, bundledPath, windowMode) {
    const preview = await invoke("version_memory_preview", { instanceId: id });
    assert.equal(preview.allocated_mb, mb);
    const launched = await invoke("launch_instance", {
      instanceId: id,
      closeAfterWindow: false,
      minimizeAfterWindow: windowMode === "maximized",
    });
    if (windowMode === "maximized")
      await until(launcherMinimized, "launcher minimized after game window");
    const session = await until(async () => {
      const rows = (await invoke("list_instance_sessions", { instanceId: id }))
        .sessions;
      return rows.find(
        (s) => s.session_id === launched.session_id && s.exit_code === 0,
      );
    }, "completed settings probe");
    if (windowMode === "maximized")
      await until(
        async () => !(await launcherMinimized()),
        "launcher restored after game exits",
      );
    const log = await fs.readFile(session.log_path, "utf8");
    assert.ok(
      log.includes("STARTUP_PROBE_HEAP -Xmx" + mb + "m") ||
        log.includes("STARTUP_PROBE_HEAP -Xmx" + mb + "M"),
      "actual JVM heap matches preview",
    );
    assert.ok(
      log.includes("STARTUP_PROBE_ARG --width " + width) &&
        log.includes("STARTUP_PROBE_ARG --height " + height),
      "actual game args match size",
    );
    if (windowMode === "fullscreen")
      assert.ok(log.includes("STARTUP_PROBE_FULLSCREEN true"));
    if (windowMode === "maximized")
      assert.ok(log.includes("STARTUP_PROBE_MAXIMIZED true"));
    const actions = log
      .match(/STARTUP_PROBE_ORDER ([^\r\n]+)/)?.[1]
      .split(",")
      .map((s) => s.trim());
    assert.deepEqual(actions, order);
    const usedJava = log.match(/STARTUP_PROBE_JAVA ([^\r\n]+)/)?.[1];
    assert.ok(usedJava);
    if (bundledPath)
      assert.equal(
        (await fs.realpath(usedJava)).toLowerCase(),
        (await fs.realpath(bundledPath)).toLowerCase(),
      );
    results.push({
      id,
      session: session.session_id,
      heap: mb,
      width,
      height,
      actions,
      usedJava,
      windowMode,
    });
  }
  const bundle = path.join(second.game_dir, "versions", "probe", "runtime");
  const relative = path.relative(await fs.realpath(dir), bundle);
  assert.ok(
    relative && !relative.startsWith("..") && !path.isAbsolute(relative),
  );
  await fs.cp(path.dirname(path.dirname(java)), bundle, {
    recursive: true,
    force: false,
    errorOnExist: true,
  });
  await setLocal(second.id, {
    ...original,
    java: { kind: "bundled" },
    memory: { fixed: { megabytes: 1024 } },
    window: { mode: "sized", width: 960, height: 540 },
    pre_launch_command: "echo local>>startup-order.txt",
  });
  await run(instance.id, 1536, 1152, 680, ["global"]);
  await run(second.id, 1024, 960, 540, ["global", "local"], bundle);
  await setLocal(second.id, { ...original, memory: null, window: null });
  await invoke("save_launch_defaults", {
    defaults: { ...configured, memory: { fixed: { megabytes: 1280 } } },
    expected: configured,
  });
  await run(second.id, 1280, 1152, 680, ["global", "local", "global"]);
  const current = await invoke("get_launch_defaults");
  await invoke("save_launch_defaults", {
    defaults: { ...current, window: { mode: "launcher_size" } },
    expected: current,
  });
  const size = await evaluate(
    "({width:Math.round(innerWidth*devicePixelRatio),height:Math.round(innerHeight*devicePixelRatio)})",
  );
  await run(instance.id, 1280, size.width, size.height, ["global", "global"]);
  for (const mode of ["fullscreen", "maximized"]) {
    await invoke("save_launch_defaults", {
      defaults: { ...current, window: { mode } },
      expected: await invoke("get_launch_defaults"),
    });
    const order = Array(mode === "fullscreen" ? 3 : 4).fill("global");
    await run(instance.id, 1280, 854, 480, order, null, mode);
  }
  await invoke("save_launch_defaults", {
    defaults,
    expected: await invoke("get_launch_defaults"),
  });
  await setLocal(instance.id, firstSettings);
  await fs.writeFile(
    path.join(dir, "launch-defaults-results.json"),
    JSON.stringify(results, null, 2),
  );
}

// JVM flags from Paper's Aikar profile. Heap sizing is kept in the same source.
const aikarFlags = [
  "-XX:+UseG1GC",
  "-XX:+ParallelRefProcEnabled",
  "-XX:MaxGCPauseMillis=200",
  "-XX:+UnlockExperimentalVMOptions",
  "-XX:+DisableExplicitGC",
  "-XX:+AlwaysPreTouch",
  "-XX:G1NewSizePercent=30",
  "-XX:G1MaxNewSizePercent=40",
  "-XX:G1HeapRegionSize=8M",
  "-XX:G1ReservePercent=20",
  "-XX:G1HeapWastePercent=5",
  "-XX:G1MixedGCCountTarget=4",
  "-XX:InitiatingHeapOccupancyPercent=15",
  "-XX:G1MixedGCLiveThresholdPercent=90",
  "-XX:G1RSetUpdatingPauseTimePercent=5",
  "-XX:SurvivorRatio=32",
  "-XX:+PerfDisableSharedMem",
  "-XX:MaxTenuringThreshold=1",
  "-Dusing.aikars.flags=https://mcflags.emc.gs",
  "-Daikars.new.flags=true",
];
const aikarSet = new Set(aikarFlags);
const optionKey = (flag) => flag.split("=")[0].replace(/^(-XX:)[+-]/, "$1");
const aikarKeys = new Set(aikarFlags.map(optionKey));

function jvmTokens(source) {
  const tokens = [];
  const space = (c) => c === " " || c === "\r" || c === "\n" || c === "\t";
  let i = 0;
  while (i < source.length) {
    if (space(source[i])) {
      ++i;
      continue;
    }
    const start = i;
    let value = "";
    let quote;
    while (i < source.length) {
      const c = source[i++];
      if (quote) {
        if (c === quote) quote = undefined;
        else if (c === "\\" && source[i] === quote) value += source[i++];
        else value += c;
      } else if (c === "'" || c === '"') quote = c;
      else if (space(c)) {
        --i;
        break;
      } else value += c;
    }
    if (quote) return null;
    tokens.push({ start, end: i, value });
  }
  return tokens;
}

function heapMib(token) {
  const match = /^-Xm[sx](\d+)([kKmMgGtT]?)$/.exec(token || "");
  if (!match) return null;
  return (
    Number(match[1]) *
    { "": 1 / 1048576, k: 1 / 1024, m: 1, g: 1024, t: 1048576 }[
      match[2].toLowerCase()
    ]
  );
}

function rewriteOptions(source, tokens, remove, append) {
  for (const { start, end, value } of tokens.slice().reverse())
    if (remove(value)) source = source.slice(0, start) + source.slice(end);
  return [source.trim(), ...append].filter(Boolean).join(" ");
}

function jvmEditor(panel, initial) {
  const key = server + "|jvmArgs";
  const heading = row(panel, el("strong", "JVM 参数"));
  heading.classList.add("jvm-toolbar");
  const mode = buttonElement("</> 原生命令");
  mode.setAttribute("aria-pressed", "false");
  heading.append(mode);
  const feedback = el("p", "", "jvm-feedback");
  feedback.setAttribute("role", "status");
  const range = el("input");
  range.type = "range";
  explainAction(range, "给服务端 Java 堆设上限。系统、插件和其他程序也需要内存，不要把整台机器的内存都填进来。");
  range.min = "256";
  range.max = "16384";
  range.step = "1";
  const heap = el("output");
  const memory = el("label", "最大堆内存", "jvm-memory");
  memory.append(heap, range);
  const preset = el("input");
  preset.type = "checkbox";
  explainAction(preset, "应用一组 Java 垃圾回收参数，并把初始堆设得和最大堆一样大。内存紧张时别为了“优化”随手开启。");
  const toggle = el("label", null, "toggle");
  toggle.append(preset, document.createTextNode("Aikar 优化"));
  const visual = el("section", null, "jvm-visual");
  visual.append(
    memory,
    toggle,
    el("p", "Aikar 预设会将初始堆与最大堆设为相同大小。"),
  );
  const editor = el("div", null, "jvm-source");
  editor.hidden = true;
  const highlight = el("pre", null, "jvm-highlight");
  highlight.setAttribute("aria-hidden", "true");
  const input = el("textarea");
  input.setAttribute("aria-label", "JVM 原生命令");
  input.spellcheck = false;
  input.wrap = "off";
  input.rows = 5;
  input.maxLength = 8192;
  input.value = drafts.get(key) ?? initial;
  editor.append(highlight, input);
  panel.append(visual, editor, feedback);
  let tokens;
  let min;
  function sync() {
    tokens = jvmTokens(input.value);
    const values = tokens?.map(({ value }) => value) ?? [];
    const maximum = values.findLast((value) => value.startsWith("-Xmx"));
    const mib = heapMib(maximum);
    min = heapMib(values.findLast((value) => value.startsWith("-Xms")));
    const sliderFits = Number.isInteger(mib) && mib >= 256 && mib <= 131072;
    range.max = String(sliderFits ? Math.max(16384, mib) : 16384);
    range.disabled = !tokens || (!!maximum && !sliderFits);
    range.value = sliderFits ? mib : 1024;
    heap.value = sliderFits ? `${mib} MiB` : maximum || "JVM 默认";
    range.setAttribute("aria-valuetext", heap.value);
    preset.disabled = !tokens || (!!maximum && !sliderFits);
    preset.checked = aikarFlags.every((flag) => values.includes(flag));
    const fragment = document.createDocumentFragment();
    let offset = 0;
    for (const { start, end, value } of tokens ?? []) {
      fragment.append(
        document.createTextNode(input.value.slice(offset, start)),
      );
      fragment.append(
        el(
          "span",
          input.value.slice(start, end),
          value.startsWith("-Xm") ? "jvm-heap" : "jvm-flag",
        ),
      );
      offset = end;
    }
    fragment.append(document.createTextNode(input.value.slice(offset) + "\n"));
    highlight.replaceChildren(fragment);
    feedback.textContent = tokens ? "" : "引号未闭合，请在原生命令中补全。";
  }
  function update(source) {
    if (source !== undefined) input.value = source;
    drafts.set(key, input.value);
    rememberView();
    sync();
  }
  mode.onclick = () => {
    editor.hidden = !editor.hidden;
    visual.hidden = !editor.hidden;
    mode.setAttribute("aria-pressed", String(!editor.hidden));
    if (!editor.hidden) input.focus();
    sync();
  };
  input.oninput = () => update();
  input.onscroll = () => {
    highlight.scrollTop = input.scrollTop;
    highlight.scrollLeft = input.scrollLeft;
  };
  range.oninput = () => {
    const maximum = Number(range.value);
    const matchHeap = preset.checked || min > maximum;
    update(
      rewriteOptions(
        input.value,
        tokens,
        (value) =>
          value.startsWith("-Xmx") || (matchHeap && value.startsWith("-Xms")),
        [...(matchHeap ? [`-Xms${maximum}M`] : []), `-Xmx${maximum}M`],
      ),
    );
  };
  preset.onchange = () => {
    if (!preset.checked) {
      update(
        rewriteOptions(input.value, tokens, (value) => aikarSet.has(value), []),
      );
      return;
    }
    const conflicting = tokens.find(
      ({ value }) =>
        !aikarSet.has(value) &&
        (aikarKeys.has(optionKey(value)) || /^-XX:\+Use\w+GC$/.test(value)),
    );
    if (conflicting) {
      preset.checked = false;
      feedback.textContent =
        "现有参数 " +
        conflicting.value +
        " 与预设冲突。请在原生命令中调整后重试。";
      return;
    }
    const maximum = range.value;
    update(
      rewriteOptions(
        input.value,
        tokens,
        (value) => /^-Xm[sx]/.test(value) || aikarSet.has(value),
        [`-Xms${maximum}M`, `-Xmx${maximum}M`, ...aikarFlags],
      ),
    );
  };
  sync();
  return input;
}

const propertyChoices = {
  difficulty: ["peaceful", "easy", "normal", "hard"],
  gamemode: ["survival", "creative", "adventure", "spectator"],
};

function propertyUnescape(source) {
  return source.replace(/\\(?:u([0-9a-fA-F]{4})|(.))/g, (_, unicode, c) =>
    unicode
      ? String.fromCharCode(Number.parseInt(unicode, 16))
      : ({ n: "\n", r: "\r", t: "\t", f: "\f" }[c] ?? c),
  );
}

function propertiesFields(source) {
  const fields = new Map();
  const lines = source.split("\n");
  let offset = 0;
  let skipped = false;
  for (let index = 0; index < lines.length; index++) {
    const start = offset;
    let line = lines[index];
    offset += line.length + 1;
    if (/^[ \t\f]*(?:[#!]|$)/.test(line)) continue;
    let continued = false;
    let physical = line;
    while ((physical.match(/\\+$/)?.[0].length ?? 0) % 2 !== 0) {
      continued = true;
      index++;
      physical = lines[index] ?? "";
      if (index < lines.length) offset += physical.length + 1;
      line = line.slice(0, -1) + physical.replace(/^[ \t\f]+/, "");
    }
    const begin = line.match(/^[ \t\f]*/)[0].length;
    let keyEnd = begin;
    while (keyEnd < line.length && !/[ \t\f:=]/.test(line[keyEnd])) {
      keyEnd += line[keyEnd] === "\\" && keyEnd + 1 < line.length ? 2 : 1;
    }
    const label = propertyUnescape(line.slice(begin, keyEnd));
    if (continued || !label) {
      // Java uses the last occurrence. Hide any earlier editable occurrence
      // when the effective value spans source lines.
      fields.delete(label);
      skipped = true;
      continue;
    }
    const delimiter = line.slice(keyEnd).match(/^[ \t\f]*(?:[:=][ \t\f]*)?/)[0];
    const valueStart = keyEnd + delimiter.length;
    const value = propertyUnescape(line.slice(valueStart));
    const type = value === "true" || value === "false"
      ? "boolean"
      : /^-?\d+(\.\d+)?$/.test(value) ? "number" : "string";
    fields.set(label, {
      label, value, type,
      choices: Object.hasOwn(propertyChoices, label) ? propertyChoices[label] : undefined,
      start: start + valueStart,
      end: start + line.length,
      prefix: delimiter ? "" : "=",
    });
  }
  return { fields: [...fields.values()], skipped };
}

function configFields(source, format) {
  if (format === "properties") return propertiesFields(source);
  if (!["yml", "yaml", "json"].includes(format))
    return { fields: [], skipped: true };
  if (format === "json") JSON.parse(source);
  const { parseDocument, isMap, isSeq, isScalar } = SuiteViews;
  const document = parseDocument(source, {
    intAsBigInt: true,
    version: format === "json" ? "1.2" : "1.1",
  });
  if (document.errors.length) throw document.errors[0];
  let skipped = false;
  const fields = [];
  function visit(node, path) {
    if (path.length > 48 || fields.length >= 500) {
      skipped = true;
      return;
    }
    if (isMap(node)) {
      for (const { key, value } of node.items) {
        if (isScalar(key) && key.value !== null && key.value !== undefined)
          visit(value, [...path, key.source ?? String(key.value)]);
        else skipped = true;
      }
    } else if (isSeq(node)) {
      node.items.forEach((item, index) => visit(item, [...path, `[${index}]`]));
    } else if (
      isScalar(node) &&
      node.range &&
      /^PLAIN|QUOTE_/.test(node.type ?? "") &&
      node.value !== null &&
      !node.tag &&
      !source.slice(...node.range.slice(0, 2)).includes("\n")
    ) {
      const [start, end] = node.range;
      const type =
        typeof node.value === "bigint" ? "number" : typeof node.value;
      if (type === "object" || !path.length || start === end) {
        skipped = true;
        return;
      }
      fields.push({
        label: path.join(" › "),
        type,
        value: String(node.value),
        start,
        end,
      });
    } else skipped = true;
  }
  visit(document.contents, []);
  return { fields, skipped };
}

function encodedConfigValue(format, field, value) {
  if (
    field.type === "number" &&
    !/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(value)
  )
    throw Error("请输入有效数值");
  if (format === "properties")
    return field.type === "string"
      ? value.replace(
          /\\|^ +|[\n\r\t\f]/g,
          (c) =>
            ({
              "\n": "\\n",
              "\r": "\\r",
              "\t": "\\t",
              "\f": "\\f",
              "\\": "\\\\",
            })[c] ?? c.replace(/ /g, "\\ "),
        )
      : value;
  return field.type === "string" ? JSON.stringify(value) : value;
}

function mountConfigEditor(box, { text, baseline }, target) {
  const format = target.split(".").at(-1).toLowerCase();
  const split = el("div", null, "config-split");
  const form = el("section", null, "config-panel");
  form.setAttribute("aria-label", "可视化表单");
  const formBody = el("div", null, "config-fields");
  const editor = el("section", null, "config-panel");
  const source = el("textarea");
  source.setAttribute("aria-label", target);
  source.spellcheck = false;
  source.wrap = "off";
  const draftKey = server + "|config|" + target + "|" + baseline;
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  let original = drafts.get(draftKey) ?? text;
  source.value = original;
  let displayed = source.value;
  function recordEdit() {
    const next = source.value;
    if (next === displayed) return;
    let start = 0;
    while (start < next.length && start < displayed.length && next[start] === displayed[start]) start++;
    let tail = 0;
    while (tail < next.length - start && tail < displayed.length - start &&
      next[next.length - 1 - tail] === displayed[displayed.length - 1 - tail]) tail++;
    // Textareas fold CRLF/CR to LF. Map only the changed interval back to source offsets.
    let raw = 0;
    const advance = (from, to) => {
      for (let i = from; i < to; ++i) {
        if (original[raw] === "\r" && original[raw + 1] === "\n") raw++;
        raw++;
      }
      return raw;
    };
    const left = advance(0, start);
    const right = advance(start, displayed.length - tail);
    original = original.slice(0, left) + next.slice(start, next.length - tail).replace(/\n/g, eol) + original.slice(right);
    displayed = next;
    drafts.set(draftKey, original);
  }
  const hint = el("p", "", "config-feedback");
  hint.setAttribute("role", "status");
  form.append(el("h3", "可视化表单"), formBody);
  editor.append(el("h3", "源码 · " + target), source);
  const secretKey = /password|passwd|secret|token|private[-_. ]?key|credential|api[-_. ]?key/i;
  if (secretKey.test(original)) {
    source.hidden=true;
    const reveal=taskButton("显示含私密字段的原文",()=>{
      source.hidden=!source.hidden;
      reveal.textContent=source.hidden?"显示含私密字段的原文":"收起原文";
    });
    editor.insertBefore(reveal,source);
  }
  split.append(form, editor);
  const changes = el("div", null, "config-document");
  changes.append(split, hint);
  const evidence=el("p","这里编辑的是维护草稿。服务端文件在执行维护时写入。");changes.append(evidence);
  if(target==="server.properties") rpc("runEvidence").then(r=>{
    if (evidence.isConnected && r?.propertiesSha256) evidence.textContent+=" 上次启动前读到的文件指纹"+(r.propertiesSha256===baseline?"与当前相同。":"与当前不同。");
  }).catch(e=>{if(evidence.isConnected)note(e.message);});
  box.append(changes);
  let fields = [];
  let pending;
  const save = button(
    "保存到维护草稿",
    async () => {
      await rpc("stageConfig", {
        target,
        baseline,
        text: original,
      });
      if (!box.isConnected) return;
      note("配置已存入这台服的维护草稿，尚未写入服务端。");
      $("#notice").append(taskButton("查看待执行改动", () => show("maintenance")));
    },
    true,
  );
  row(changes, save);

  function reparse() {
    try {
      const parsed = configFields(source.value, format);
      fields = parsed.fields;
      hint.textContent = parsed.skipped
        ? "复杂或不受支持的项保留在源码中。"
        : "";
      save.disabled = false;
      return true;
    } catch (error) {
      fields = [];
      hint.textContent = "请检查源码语法。 " + error.message.split("\n")[0];
      save.disabled = true;
      return false;
    }
  }
  function persist() {
    recordEdit();
    rememberView();
  }
  function draw() {
    if (!reparse() || !fields.length) {
      formBody.replaceChildren(el("p", "当前没有可显示的字段。"));
      return;
    }
    const rows = document.createDocumentFragment();
    fields.forEach((field, index) => {
      const label = el("label", field.label, "config-field");
      let input;
      if (field.choices?.includes(field.value)) {
        input = el("select");
        for (const value of field.choices) input.add(new Option(value, value));
      } else {
        input = el("input");
        input.type =
          field.type === "boolean"
            ? "checkbox"
            : field.type === "number"
              ? "number"
              : "text";
        if (secretKey.test(field.label)) {input.type="password";input.autocomplete="off";}
        if (field.type === "number") input.step = "any";
        if (field.type === "boolean") input.setAttribute("role", "switch");
      }
      input.value = field.value;
      input.checked = field.value === "true";
      input.onchange = () => {
        if (pending) return;
        const current = fields[index];
        if (!current) return;
        const value =
          input.type === "checkbox" ? String(input.checked) : input.value;
        try {
          source.setRangeText(
            (current.prefix ?? "") + encodedConfigValue(format, current, value),
            current.start,
            current.end,
            "preserve",
          );
          persist();
          if (!reparse()) draw();
        } catch (error) {
          hint.textContent = error.message;
        }
      };
      label.append(input);
      rows.append(label);
    });
    formBody.replaceChildren(rows);
  }
  source.oninput = () => {
    recordEdit();
    cancelAnimationFrame(pending);
    save.disabled = true;
    pending = requestAnimationFrame(() => {
      pending = undefined;
      if (!changes.isConnected) return;
      rememberView();
      draw();
    });
  };
  draw();
}

async function renderConfigEditor(view) {
  const box = group(view, "配置文档");
  const path = field(box, "配置相对路径", "configFile", null, "server.properties");
  const message = el("p");
  message.setAttribute("role","status");
  let sequence = 0;
  async function load() {
    const target = path.value.trim();
    const turn = ++sequence;
    box.querySelector(".config-document")?.remove();
    message.textContent = "正在读取 " + target + "…";
    try {
      const result = await rpc("config", { target });
      if (!box.isConnected || path.value.trim() !== target || sequence !== turn) return;
      message.textContent = "";
      mountConfigEditor(box, result, target);
    } catch (e) {
      if (box.isConnected && sequence === turn) message.textContent = "未能读取：" + e.message;
    }
  }
  const open = taskButton("读取配置", load);
  path.addEventListener("keydown", event => { if (event.key === "Enter") open.click(); });
  path.addEventListener("input", () => {
    sequence++;
    box.querySelector(".config-document")?.remove();
    message.textContent = "按 Enter 读取这个文件。";
  });
  row(box, open);
  box.append(message);
  await load();
}

function safeConfigPreview(text, empty = "其他字段保留在本机原文中，可在配置文件页查看。") {
  // Only show unambiguous single-line settings. Plugin documents may contain nested secrets.
  return text.split(/\r?\n/).map(line=>{
    const match=/^\s*(max-players|view-distance|simulation-distance|spawn-protection|online-mode|white-list|difficulty|gamemode)\s*=\s*([a-z0-9_-]{1,24})\s*$/i.exec(line);
    return match ? match[1]+"="+match[2] : null;
  }).filter(Boolean).join("\n") || empty;
}

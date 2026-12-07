import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const reference = process.argv[3] ?? '8ebb5033898a57a1b3991d2789e420207c2532e6';
if (!/^[a-f0-9]{40}$/u.test(reference)) throw new Error('Optional reference must be a full Git commit SHA');
const git = (...args) => execFileSync('git', args, { cwd: root, windowsHide: true, maxBuffer: 24 << 20 });
const textPath = p => /\.(?:md|mdc|markdown|cursorrules)$/i.test(p)
  || /(?:^|\/)\.(?:agents|cursor|claude|codex)\/(?:skills|rules|instructions)\//i.test(p);
const gitPaths = git('ls-tree', '-r', '--name-only', '-z', reference).toString('utf8')
  .split('\0').filter(p => p && textPath(p));
const categories = ['D', 'E', 'J']; // duplicate, executable, judgment/evidence
const stem = name => name.replace(/.*[/\\]/, '');
const explicitEvidence = /(?:证据|实测|复验|探针|日志|测量|功耗|视觉|来源|局限|未验|不足|基线|比较|回退点|试验|proposal|license|source:|real-world)/i;
const validSuffix = /(?:\.rs|\.tsx?|\.m?js|\.yml|\.json|\.toml|\.ps1|\.lock)\b/i;
const review = (category, basis, action) => ({ category, basis, action });
const historic = new Set(['ARCHITECTURE-REPORT.md', 'ENGINEERING-REFINEMENT.md', 'FAILURES.md', 'CURRENT.md']);
const contracts = new Map([
  ['ARCHITECTURE.md', 'Cargo.toml; crates/*/src/lib.rs; scripts/check-architecture.mjs'],
  ['INTERFACES.md', 'crates/ylmcl-contract/src; crates/ylmcl-suite-ipc/src; frontend/src-tauri/src'],
  ['COMPATIBILITY.md', 'crates/ylmcl-core/src/install_plan.rs; crates/ylmcl-app/tests/support/pack_launch_matrix.rs'],
  ['GPUI-DOWNLOAD-PARITY.md', 'desktop-gpui/src/downloads; crates/ylmcl-contract/src/tasks.rs'],
  ['GPUI-INSTANCE-DETAIL.md', 'crates/ylmcl-app/src/version_service.rs; desktop-gpui/src'],
  ['GPUI-LOCAL-MODS.md', 'crates/ylmcl-app/src/mods.rs; desktop-gpui/src'],
  ['GPUI-OPERATOR-INTAKE.md', 'crates/ylmcl-server-suite/src/inspect.rs; crates/ylmcl-suite-ipc/src/creation.rs'],
  ['GPUI-REMOTE-PANEL.md', 'crates/ylmcl-server-suite/src/panel.rs; desktop-gpui/src/server/remote'],
  ['GPUI-VERSION-LIBRARY.md', 'crates/ylmcl-app/src/version_pools.rs; desktop-gpui/src'],
  ['JAVA-MANAGEMENT.md', 'crates/ylmcl-app/src/java_catalog.rs; crates/ylmcl-app/src/java_install.rs'],
  ['LAUNCH-PREFERENCES.md', 'crates/ylmcl-contract/src/commands.rs; crates/ylmcl-app/src/version_settings.rs'],
  ['PLAYER-BACKEND.md', 'crates/ylmcl-contract/src/player.rs; crates/ylmcl-app/src/lib.rs'],
  ['SERVER-SUITE.md', 'crates/ylmcl-server-suite/src/service.rs; crates/ylmcl-suite-ipc/src/lib.rs'],
  ['WORLD-POINTS.md', 'crates/ylmcl-server-suite/src/worldpoints.rs; crates/ylmcl-server-suite/src/rollback.rs'],
]);
const retiredActive = new Set(['ARCHITECTURE.md', 'INTERFACES.md', 'COMPATIBILITY.md', 'DEVELOPMENT.md']);

// Ordered review predicates: a narrow owner/check match takes precedence over
// the file's general nature. Proposals and observations are not behavior claims.
function classification(file, section, statement, line) {
  const name = stem(file);
  if (/^scripts\/context-audit\/|^docs\/research\/AGENT-CONTEXT-AUDIT\.md$/u.test(file)) {
    return review('J', '审计记录、阶段条件和结论的适用边界', '仅用于复查，不注入默认上下文');
  }
  const historical = historic.has(name);
  const docChanged = historical || retiredActive.has(name);
  const action = docChanged ? '旧原文不作现行指令，从 Git 查阅' : '按需查阅，不注入上下文';
  const rule = (pattern, namePattern, basis) =>
    pattern.test(section + ' ' + statement) && namePattern.test(name) ? basis : undefined;
  const enforced =
    rule(/F126|断开.*stderr|诊断输出不是事务回执/u, /^FAILURES/, 'closed_diagnostic_pipe_preserves_verified_transfer; CI: clippy print_stdout/print_stderr') ||
    rule(/启动兼容回归|真实 JVM.*Windows CI|十种分发适配/u, /^(AGENTS|DEVELOPMENT|COMPATIBILITY)/, 'scripts/check-launch-jvm.mjs; .github/workflows/check.yml') ||
    rule(/依赖方向|默认图|默认客户端不依赖/u, /^(ARCHITECTURE|INTERFACES|SERVER-SUITE|COMPATIBILITY)/, 'scripts/check-architecture.mjs（仅 Cargo 本地直接边）') ||
    rule(/锁文件|--locked|固定.*nextest|零重试|Rust 依赖审计/u, /^(AGENTS|DEVELOPMENT|CONTRIBUTING)\.md$/i, 'scripts/check.mjs; .config/nextest.toml; .github/workflows/check.yml') ||
    rule(/运行日常检查|验收入口|仓库脚本|提交步骤|git-doctor|只放源码|node_modules|构建缓存|可再生缓存/u,
      /^(AGENTS|DEVELOPMENT|CONTRIBUTING|README|WORKSPACE)/i, 'scripts/git-doctor.mjs; scripts/workspace-hygiene.mjs（仅工具能判定的部分）') ||
    rule(/只用.*签名|验签|信任公钥|拒绝安装/u, /^(INTERFACES|SERVER-SUITE|DEVELOPMENT)/, 'scripts/pack-server-suite.mjs; suites 签名校验') ||
    rule(/任务恢复边界|进程硬退出|提交.*故障注入/u, /^(ARCHITECTURE|DEVELOPMENT)/, 'whole_install_recovers_without_touching_the_world; task_commit_boundary') ||
    rule(/启动回执不能证明进程仍在运行|实时进程观测|旧回应覆盖当前/u, /^(AGENTS|FAILURES|GPUI-PARITY)/,
      'crates/ylmcl-app/src/runtime.rs 测试; frontend/tests/native-versions.browser.mjs');
  if (name === 'AGENTS.md') {
    if (line >= 15 && line <= 20) {
      return review('D', 'rg / fd / jq / PowerShell / Serena 等工具帮助；check.mjs 查看真实验证命令', '删除重复工具指引');
    }
    if (enforced && !/真机|人验|有真实回归|未提交归属|来源与边界|独立主体/u.test(statement)) {
      return review('E', enforced, '让检查入口负责可断言部分');
    }
    return review('J', '用户授权、任务选择、证据等级、迁移语义或人工验收；不能由 CI 自动认定',
      '只保留 C 中的简化原则，其余原文进历史');
  }
  if (enforced) return review('E', enforced, '仅由所指机制断言；实物或历史结论按需定位');
  if (/^\.github\/pull_request_template\.md$/i.test(file)) {
    return review('J', '供提交者填写实际验证、范围与未验事实', '保留人类 PR 模板，非代理启动上下文');
  }
  if (name === 'DEVELOPMENT.md' && (/^选择检查|^Rust 测试|^Rust 依赖|^可选开发工具/u.test(section)
    || /node scripts\/|cargo [a-z-]+|pnpm |Installation/i.test(statement)) && !explicitEvidence.test(statement)) {
    return review('D', 'scripts/check.mjs; 对应脚本 CLI; frontend/package.json; 实际 CI 工作流', '去掉命令的第二份手抄清单');
  }
  if (contracts.has(name) && !explicitEvidence.test(statement) &&
      (validSuffix.test(statement) || /(?:\x60[A-Z_a-z][\w:.-]+\x60|Owner|DTO|workspace|协议 1|对应字段)/u.test(statement))
      && !/提案|下一步|必须判断|不能据此|未实现|旧版|建议/u.test(statement)) {
    return review('D', contracts.get(name), docChanged ? '改为源码索引，不抄当前字段和实现' : '按源核对的实现描述，不作指令');
  }
  if (name === 'SERVER-SUITE-PLAN.md' && /开工指令/u.test(section)) {
    return review('J', '一次性派工、阶段判断和验收责任', '删除过期实施提示；原件仍在 Git');
  }
  if (name === 'SERVER-ROADMAP.md' && /交接从事实继续/u.test(statement)) {
    return review('J', '交接属于当期协作事实，不该成为重复规则', '现行说明改从 CURRENT 和 brief 查阅');
  }
  if (historical || file.startsWith('docs/research/') || file.includes('archive/') || explicitEvidence.test(statement)) {
    return review('J', '历史观测、研究动机、局限或未验证的决策并不是当前源码断言', action);
  }
  if (/^(?:fixtures\/|server-adapters\/)|SOURCES\.md$/.test(file)) {
    return review('J', '夹具、上游素材或外部适配器的来源与适用范围不能由语法或类型推定', '保留人类可追溯资料');
  }
  return review('J', '产品范围、交互意图、运行环境、设计取舍或非自动断言的说明', action);
}

function* statements(text) {
  const lines = text.split(/\r?\n/);
  let section = '';
  let fence;
  for (const [i, raw] of lines.entries()) {
    const line = i + 1;
    const sentence = raw.trim();
    if (fence) {
      fence.parts.push(raw);
      if (sentence.startsWith(fence.delimiter)) {
        yield { start: fence.start, end: line, section, statement: fence.parts.join('\n') };
        fence = undefined;
      }
      continue;
    }
    const delimiter = sentence.match(/^~{3,}|^\x60{3,}/u)?.[0];
    if (delimiter) {
      fence = { start: line, parts: [raw], delimiter };
      continue;
    }
    if (/^#{1,6}\s/u.test(sentence)) { section = sentence.replace(/^#+\s+/u, ''); continue; }
    if (!sentence || /^\|?[\s|:-]+\|?$/u.test(sentence) || /^<!--/u.test(sentence)) continue;
    const pieces = sentence.startsWith('|') ? sentence.split(/(?<!\\)\|/u) :
      sentence.split(/(?<=[。！？；])(?=[^）”’»」】])/u);
    for (const piece of pieces) if (piece.trim()) yield { start: line, end: line, section, statement: piece.trim() };
  }
  if (fence) yield { start: fence.start, end: lines.length, section, statement: fence.parts.join('\n') };
}

const [target] = process.argv.slice(2);
if (!target || !path.isAbsolute(target)) throw new Error('Supply an absolute output directory outside the repository');
const out = path.resolve(target);
const relation = path.relative(root, out);
if (relation === '' || !relation.startsWith('..' + path.sep) && relation !== '..' && !path.isAbsolute(relation)) {
  throw new Error('Write full inventory outside checkout');
}
fs.mkdirSync(out, { recursive: true });
const manifest = [];
const claims = [];
for (const file of gitPaths) {
  const blob = git('show', reference + ':' + file);
  const counts = Object.fromEntries(categories.map(c => [c, 0]));
  for (const unit of statements(blob.toString('utf8'))) {
    const result = classification(file, unit.section, unit.statement, unit.start);
    claims.push({ file, ...unit, ...result });
    counts[result.category]++;
  }
  const current = path.join(root, file);
  manifest.push({ file, bytes: blob.length, workingTreeBytes: fs.existsSync(current) ? fs.statSync(current).size : 0, ...counts });
}
const tsv = rows => rows.map(row => row.map(v => String(v).replaceAll('\t', ' ')).join('\t')).join('\n') + '\n';
fs.writeFileSync(path.join(out, 'files.tsv'), tsv([
  ['path','baseline_git_bytes','audit_worktree_bytes','duplicate','executable','judgment'],
  ...manifest.map(f => [f.file, f.bytes, f.workingTreeBytes, ...categories.map(k => f[k])]),
]));
fs.writeFileSync(path.join(out, 'claims.jsonl'), claims.map(c => JSON.stringify(c)).join('\n') + '\n');
const totals = Object.fromEntries(categories.map(category => [category, claims.filter(c => c.category === category).length]));
console.log(JSON.stringify({ reference, files: manifest.length, bytes: manifest.reduce((s, f) => s + f.bytes, 0),
  currentBytes: manifest.reduce((s, f) => s + f.workingTreeBytes, 0), statements: claims.length, totals }));

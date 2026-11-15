// Local advisory coordination; this does not stop editors that bypass the protocol.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { openMailbox } from './comm.mjs';

const ROLES = ['ds-executor', 'ds-reviewer', 'gpt-executor', 'leader'];
const STATES = ['planned', 'in_progress', 'implemented', 'needs_review', 'blocked', 'done'];
const PATCH_KEYS = ['baseline_commit', 'task', 'read_next', 'working_copy', 'evidence', 'handoff'];
const digest = value => crypto.createHash('sha256').update(value).digest('hex');
const stamp = () => new Date().toISOString();
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const read = filename => JSON.parse(fs.readFileSync(filename, 'utf8').replace(/^\uFEFF/, ''));
const filled = value => typeof value === 'string' && value.trim().length > 0;

export function scopePath(value) {
  assert(filled(value) && !value.includes('\\') && !/[:*?\[\]\x00-\x1f]/.test(value), 'Use concrete relative paths or directory/ scopes');
  assert(!value.startsWith('/') && !value.split('/').some(p => p === '..' || p === '.' || p.toLowerCase() === '.git'), 'Unsafe scope path');
  assert(value.replace(/\/$/, '').split('/').every(Boolean), 'Empty path component');
  return value.toLowerCase();
}

function contains(parent, child) {
  const p = scopePath(parent), c = scopePath(child);
  return p === c || (p.endsWith('/') && c.startsWith(p));
}

function overlaps(left, right) { return contains(left, right) || contains(right, left); }

function atomic(filename, value) {
  const temporary = filename + '.' + crypto.randomUUID() + '.tmp';
  try {
    fs.writeFileSync(temporary, JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
    const fd = fs.openSync(temporary, 'r+');
    try { fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
    fs.renameSync(temporary, filename);
  } finally { if (fs.existsSync(temporary)) fs.unlinkSync(temporary); }
}

export class Coordinator {
  constructor(root) {
    this.root = path.resolve(root);
    this.directory = path.join(this.root, 'agents');
    this.lock = path.join(this.directory, '.coord.lock');
    this.pending = path.join(this.directory, '.coord-record.json');
  }
  role(role) { assert(ROLES.includes(role), 'Unknown role: ' + role); return role; }
  statePath(role) { return path.join(this.directory, this.role(role), 'CURRENT.json'); }
  state(role) {
    const state = read(this.statePath(role));
    assert(state.role === role, 'Checkpoint role does not match its directory');
    return state;
  }
  project() { return read(path.join(this.directory, 'PROJECT.json')); }
  workspace() {
    const git = args => execFileSync('git', args, { cwd: this.root, encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 }).trimEnd();
    return { root: this.root, head: git(['rev-parse', 'HEAD']), branch: git(['branch', '--show-current']), dirty: git(['status', '--short']) };
  }
  validateState(state) {
    assert(state.schema_version === 1 && ROLES.includes(state.role), 'Invalid checkpoint schema/role');
    assert(Number.isSafeInteger(state.revision) && state.revision > 0, 'Invalid revision');
    assert(Number.isFinite(Date.parse(state.updated_at)) && filled(state.baseline_commit), 'Missing checkpoint timestamp/baseline');
    const task = state.task;
    assert(task && filled(task.id) && filled(task.stage) && STATES.includes(task.status), 'Invalid task identity/status');
    assert(filled(task.objective) && Array.isArray(task.scope) && task.scope.length, 'Missing objective/scope');
    assert(Array.isArray(task.next_actions) && task.next_actions.length && task.next_actions.every(filled), 'Missing concrete next actions');
    for (const key of ['non_goals', 'completed', 'blockers', 'dependencies']) assert(Array.isArray(task[key]) && task[key].every(filled), 'Invalid task.' + key);
    assert(Array.isArray(state.read_next) && Array.isArray(state.evidence), 'Missing reading/evidence index');
    for (const ref of state.read_next) {
      scopePath(ref);
      assert(fs.existsSync(path.join(this.root, ref)), 'Missing read_next source: ' + ref);
    }
    for (const e of state.evidence) assert(['reported', 'verified', 'observed', 'unverified'].includes(e.kind) && filled(e.ref) && filled(e.summary), 'Evidence needs kind/ref/summary');
    assert(state.working_copy && filled(state.working_copy.attribution) && Array.isArray(state.working_copy.paths), 'Missing dirty-work attribution');
    assert(state.handoff && filled(state.handoff.summary) && filled(state.handoff.last_log), 'Missing handoff summary/log');
    assert(state.session === null || (filled(state.session.id) && filled(state.session.started_at)), 'Invalid session');
    if (state.role !== 'leader') {
      const allowed = this.project().roles[state.role].allowed_scope;
      for (const s of task.scope) assert(allowed.some(p => contains(p, s)), 'Scope outside role boundary: ' + s);
    }
  }
  check() {
    const states = ROLES.map(role => this.state(role));
    for (const s of states) this.validateState(s);
    for (let i = 0; i < states.length; i++) for (let j = i + 1; j < states.length; j++) {
      if (!states[i].session || !states[j].session) continue;
      assert(!states[i].task.scope.some(a => states[j].task.scope.some(b => overlaps(a, b))), 'Active write-scope conflict');
    }
    for (const [filename, regex] of [['LOG.md', /^## (W-\d+)/gm], ['README.md', /^(?:\| |#{2,3} )(H-\d+)(?=\s|$)/gm]]) {
      const ids = [...fs.readFileSync(path.join(this.directory, filename), 'utf8').matchAll(regex)].map(m => m[1]);
      assert(ids.length === new Set(ids).size, 'Duplicate record ids in ' + filename);
    }
    return { roles: states.length, active_sessions: states.filter(s => s.session).length, pending_record: fs.existsSync(this.pending), guard_present: fs.existsSync(this.lock) };
  }
  guarded(action) {
    const nonce = crypto.randomUUID();
    let fd;
    try { fd = fs.openSync(this.lock, 'wx'); }
    catch (error) { if (error.code === 'EEXIST') throw new Error('Coordination guard exists; no timed takeover. Inspect .coord.lock and confirm the previous command stopped.'); throw error; }
    try {
      fs.writeFileSync(fd, JSON.stringify({ nonce, pid: process.pid, created_at: stamp() }) + '\n');
      fs.fsyncSync(fd);
      this.recoverRecord();
      return action();
    } finally {
      fs.closeSync(fd);
      if (read(this.lock).nonce === nonce) fs.unlinkSync(this.lock);
    }
  }
  authorize(role, token, revision) {
    const state = this.state(role);
    this.validateState(state);
    assert(state.session?.id === token, 'Stale or absent session token; returning agents must brief and claim again');
    assert(state.revision === Number(revision), 'Revision changed; re-read checkpoint before writing');
    return state;
  }
  save(state) {
    this.validateState(state);
    if (state.session) for (const otherRole of ROLES.filter(r => r !== state.role)) {
      const other = this.state(otherRole);
      if (other.session) assert(!state.task.scope.some(a => other.task.scope.some(b => overlaps(a, b))), 'Scope conflicts with active ' + otherRole);
    }
    atomic(this.statePath(state.role), state);
    return state;
  }
  claim(role, revision, replacement) {
    return this.guarded(() => {
      const state = this.state(role);
      assert(state.revision === Number(revision), 'Revision changed; brief again');
      if (state.session) {
        assert(replacement?.previous === state.session.id && replacement.stopped === true && filled(replacement.reason), 'Active role: replacement requires exact previous session, confirmed stopped writer, and reason');
      } else assert(!replacement, 'No active session to replace; use claim');
      const previous = state.session?.id ?? null;
      state.session = { id: crypto.randomUUID(), started_at: stamp(), previous, replacement_reason: replacement?.reason ?? null };
      state.revision++;
      state.updated_at = stamp();
      return this.save(state);
    });
  }
  checkpoint(role, token, revision, patch, release = false) {
    return this.guarded(() => {
      const state = this.authorize(role, token, revision);
      assert(patch && typeof patch === 'object' && !Array.isArray(patch), 'Checkpoint patch must be an object');
      for (const key of Object.keys(patch)) assert(PATCH_KEYS.includes(key), 'Protected/unknown checkpoint field: ' + key);
      Object.assign(state, patch);
      if (release) {
        state.handoff = { ...state.handoff, released_session: token, released_at: stamp() };
        state.session = null;
      }
      state.revision++;
      state.updated_at = stamp();
      return this.save(state);
    });
  }
  // A small write-ahead record makes the LOG + NOTES + CURRENT operation retryable.
  // Recovery only completes an exact captured prefix; it never truncates foreign data.
  appendOnce(filename, before, entry) {
    const current = fs.readFileSync(filename);
    assert(current.length >= before.bytes && digest(current.subarray(0, before.bytes)) === before.sha256, 'Record prefix changed; preserve journal and inspect ' + filename);
    const suffix = current.subarray(before.bytes), wanted = Buffer.from(entry);
    if (suffix.length >= wanted.length) {
      assert(suffix.subarray(0, wanted.length).equals(wanted), 'Record collision; preserve journal');
      return;
    }
    assert(wanted.subarray(0, suffix.length).equals(suffix), 'Partial record conflicts with foreign append; preserve journal');
    const fd = fs.openSync(filename, 'a');
    try { fs.writeFileSync(fd, wanted.subarray(suffix.length)); fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
  }
  recoverRecord() {
    if (!fs.existsSync(this.pending)) return;
    const record = read(this.pending);
    this.role(record.role);
    assert(/^W-\d+$/.test(record.id), 'Invalid pending record');
    assert(record.state.role === record.role, 'Pending record role mismatch');
    this.validateState(record.state);
    const current = this.state(record.role);
    assert(current.revision === record.before_revision || (current.revision === record.state.revision && current.handoff.last_log === record.id), 'Pending checkpoint diverged; inspect before continuing');
    this.appendOnce(path.join(this.directory, 'LOG.md'), record.log_before, record.log);
    this.appendOnce(path.join(this.directory, record.role, 'NOTES.md'), record.notes_before, record.notes);
    this.save(record.state);
    fs.unlinkSync(this.pending);
  }
  record(role, token, revision, entry) {
    return this.guarded(() => {
      const state = this.authorize(role, token, revision);
      for (const key of ['title', 'changes', 'findings', 'conclusion', 'remaining', 'next', 'impact', 'evidence']) assert(filled(entry[key]), 'Record missing ' + key);
      assert(!/[\r\n]/.test(entry.title), 'Record title must be one line');
      for (const value of Object.values(entry)) if (typeof value === 'string') assert(!/^## W-\d+/m.test(value), 'Record body cannot inject numbered headings');
      const logPath = path.join(this.directory, 'LOG.md'), notesPath = path.join(this.directory, role, 'NOTES.md');
      const beforeLog = fs.readFileSync(logPath), beforeNotes = fs.readFileSync(notesPath);
      const numbers = [...beforeLog.toString().matchAll(/^## W-(\d+)/gm)].map(m => Number(m[1]));
      const id = 'W-' + String(Math.max(0, ...numbers) + 1).padStart(3, '0');
      const time = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Asia/Shanghai', dateStyle: 'short', timeStyle: 'short', hour12: false }).format(new Date());
      const log = `\n\n## ${id} · ${time} · ${entry.title}\n\n工作轮数：${id}\n时间：${time}\n执行者：${role}\n审查人：${role}\n审查对象文件：${state.task.scope.join('、')}\n修改：${entry.changes}\n发现：${entry.findings}\n结论：${entry.conclusion}\n遗留：${entry.remaining}\n下一步：${entry.next}\n`;
      const notes = `\n\n## ${id} · ${time} · ${entry.title}\n\n- 表达类型：${entry.types ?? '修改、验证'}。\n- 主题与状态：${state.task.id}；${state.task.status}。\n- 内容：${entry.findings}\n- 工程影响：${entry.impact}\n- 依据：${entry.evidence}\n- 工作范围：${state.task.scope.join('、')}。\n- 后续计划：${entry.next}\n- 未决或分歧：${entry.remaining}\n`;
      state.revision++;
      state.updated_at = stamp();
      state.handoff.last_log = id;
      atomic(this.pending, { role, id, before_revision: state.revision - 1, state, log_before: { bytes: beforeLog.length, sha256: digest(beforeLog) }, notes_before: { bytes: beforeNotes.length, sha256: digest(beforeNotes) }, log, notes });
      this.recoverRecord();
      return { id, revision: state.revision };
    });
  }
  brief(role) {
    const state = this.state(role), workspace = this.workspace();
    this.validateState(state);
    return {
      identity: role, project: this.project().goal, constraints: this.project().constraints,
      authority: this.project().authority, checkpoint: state, workspace,
      warnings: [
        ...(workspace.head !== state.baseline_commit ? ['HEAD differs from checkpoint: inspect intervening commits; old results are not current certification.'] : []),
        ...(workspace.dirty ? ['Dirty worktree: classify ownership before editing; unregistered writers may exist.'] : []),
        ...(state.session ? ['Role has an active writer; resume only your own token or confirm stopped replacement.'] : ['No registered writer does not prove other agents are stopped.']),
        ...(fs.existsSync(this.pending) ? ['Interrupted record is pending; next guarded mutation will attempt exact-prefix recovery.'] : []),
        ...(fs.existsSync(this.lock) ? ['Coordination guard exists; read-only until previous command is confirmed stopped.'] : []),
      ],
    };
  }
}

// Keep mutation/API snapshots complete; CLI discovery need not replay history.
export function conciseBrief(result) {
  const state = result.checkpoint;
  const { id, stage, status, objective, scope, non_goals, next_actions, blockers, dependencies } = state.task;
  return {
    ...result,
    checkpoint: {
      role: state.role, revision: state.revision, updated_at: state.updated_at,
      baseline_commit: state.baseline_commit, session: state.session,
      task: { id, stage, status, objective, scope, non_goals, next_actions, blockers, dependencies },
      read_next: state.read_next, last_log: state.handoff.last_log,
    },
    detail_sources: {
      checkpoint: `agents/${result.identity}/CURRENT.json`,
      full_command: `node agents/coord.mjs brief ${result.identity} --full`,
      note: '摘要不改变本地状态；写前读完整CURRENT。旧阶段/旧SHA先按authority.plan定位当前交付，勿重派已交工作。',
    },
  };
}

function cli() {
  const [command, role, ...args] = process.argv.slice(2);
  const coordinator = new Coordinator(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'));
  const option = name => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1]; };
  const json = flag => read(path.resolve(option(flag) ?? ''));
  let result;
  switch (command) {
    case 'brief': {
      if (args.some(arg => arg !== '--full')) throw new Error('Usage: brief ROLE [--full]');
      const full = coordinator.brief(role);
      full.messages = openMailbox(coordinator.root).peek(role);
      result = args.includes('--full') ? full : conciseBrief(full);
      break;
    }
    case 'check': result = coordinator.check(); break;
    case 'claim': result = coordinator.claim(role, option('--expect')); break;
    case 'takeover': result = coordinator.claim(role, option('--expect'), { previous: option('--previous'), stopped: args.includes('--previous-stopped'), reason: option('--reason') }); break;
    case 'checkpoint': result = coordinator.checkpoint(role, option('--session'), option('--expect'), json('--patch')); break;
    case 'release': result = coordinator.checkpoint(role, option('--session'), option('--expect'), json('--patch'), true); break;
    case 'record': result = coordinator.record(role, option('--session'), option('--expect'), json('--entry')); break;
    default: throw new Error('Usage: node agents/coord.mjs brief ROLE | check | claim ROLE --expect N | checkpoint/release ROLE --session ID --expect N --patch FILE | record ROLE --session ID --expect N --entry FILE | takeover ROLE --expect N --previous ID --previous-stopped --reason TEXT');
  }
  process.stdout.write(JSON.stringify(result, null, 2) + '\n');
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { cli(); } catch (error) { process.stderr.write(error.message + '\n'); process.exitCode = 1; }
}

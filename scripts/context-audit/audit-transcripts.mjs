import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

const [runPath, sessionPath] = process.argv.slice(2);
if (![runPath, sessionPath].every(p => p && path.isAbsolute(p))) {
  throw new Error('Specify the absolute run and local CLI session directories.');
}
const read = pathName => JSON.parse(fs.readFileSync(pathName, 'utf8'));
const lines = pathName => fs.readFileSync(pathName, 'utf8').split(/\r?\n/).filter(Boolean).map(l => JSON.parse(l));
const hash = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const normalize = text => text.replaceAll('\r\n', '\n').trim();
const jobs = read(path.join(runPath, 'assignment.private.json'));
const rolloutPaths = fs.readdirSync(sessionPath, { recursive: true }).filter(f => String(f).endsWith('.jsonl'));
const samples = [];
const docs = new Map();
for (const j of jobs) {
  const result = read(path.join(j.record, 'implementation.result.json'));
  const broker = lines(path.join(j.record, 'broker-read.jsonl'));
  const opened = new Set(broker.filter(r => r.opened).map(r => r.file));
  const nativeToolCalls = [];
  let template = '';
  let hostSkillCatalog = false;
  const usage = { input: 0, cached: 0, output: 0 };
  const rollout = [];
  for (const turn of result.turns) {
    const out = path.join(j.record, 'implementation-' + turn.turn + '.out');
    for (const event of lines(out)) {
      const type = event.item?.type;
      if (type && !['agent_message', 'reasoning'].includes(type)) nativeToolCalls.push(type);
    }
    if (turn.usage) {
      usage.input += turn.usage.input_tokens;
      usage.cached += turn.usage.cached_input_tokens;
      usage.output += turn.usage.output_tokens;
    }
    const rel = rolloutPaths.find(f => String(f).endsWith('-' + turn.thread + '.jsonl'));
    if (!rel) throw new Error('Missing persisted transcript for sample ' + j.index);
    const full = path.join(sessionPath, rel);
    if (rollout.some(r => r.file === rel)) continue;
    const recordedMessages = lines(full).filter(e => e.type === 'response_item' && e.payload.type === 'message')
      .flatMap(e => e.payload.content.map(b => ({ role: e.payload.role, text: b.text ?? '' })));
    template ||= recordedMessages.find(e => e.role === 'user' && /^# AGENTS\.md instructions/u.test(e.text))?.text ?? '';
    hostSkillCatalog ||= recordedMessages.some(e => e.role === 'developer' && e.text.includes('<skills_instructions>'));
    rollout.push({ file: rel, sha256: hash(full) });
  }
  const root = normalize(fs.readFileSync(path.join(j.repo, 'AGENTS.md'), 'utf8'));
  const rootInjected = normalize(template).includes(root);
  if (!rootInjected || nativeToolCalls.length > 0) throw new Error('Unexpected transcript: treatment or native tool use at index ' + j.index);
  for (const { file, bytes } of j.files) {
    const r = docs.get(file) ?? { file, available: [], injected: [], opened: [], bytesByArm: {} };
    r.available.push(j.index);
    r.bytesByArm[j.arm] = bytes;
    if (file === 'AGENTS.md' && rootInjected) r.injected.push(j.index);
    if (opened.has(file)) r.opened.push(j.index);
    docs.set(file, r);
  }
  samples.push({ index: j.index, arm: j.arm, rootInjected, hostSkillCatalog, nativeToolCalls,
    opened: [...opened], turnCount: result.turns.length, usage, rollout });
}
const summary = { samples, documents: [...docs.values()].sort((a, b) => a.file.localeCompare(b.file)) };
fs.writeFileSync(path.join(runPath, 'transcript-audit.json'), JSON.stringify(summary, null, 2) + '\n');
console.log(JSON.stringify({ samples: samples.map(({ index, arm, rootInjected, hostSkillCatalog, opened, usage }) =>
  ({ index, arm, rootInjected, hostSkillCatalog, opened: opened.length, usage })),
  documents: docs.size, openedDocuments: [...docs.values()].filter(d => d.opened.length).length }));

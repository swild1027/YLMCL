import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
if (process.argv.length !== 3) throw Error('Usage: node docs/research/probe-live-selection.mjs <Edge-or-Chrome.exe>');
const browser = path.resolve(process.argv[2]);
const frontend = path.join(root, 'frontend');
const require = createRequire(path.join(frontend, 'package.json'));
const load = name => readFileSync(path.join(root, 'server-suite-ui', name), 'utf8');
const { buildSync } = require('esbuild');
const virtual = buildSync({
  stdin: {
    contents: 'export {Virtualizer,observeElementRect,observeElementOffset,elementScroll} from "@tanstack/virtual-core";',
    resolveDir: frontend,
  },
  bundle: true, write: false, format: 'iife', globalName: 'SuiteVirtual',
}).outputFiles[0].text;
const common = load('console.js');
const start = common.indexOf('function el(');
const end = common.indexOf('function selectField(', start);
assert(start >= 0 && end > start);
const production = [common.slice(start, end), load('virtual-list.js'), load('terminal.js')].join('\n');

// Each invocation gets an independent terminal, real DOM Selection/Range and a deterministic transport clock.
function makeTerminal(view) {
  const server = 'probe';
  const drafts = new Map();
  let epoch = 1, logTimer, poll, active = false, sent = 0;
  const batches = [1000, 5, 8];
  const setTimeout = callback => { poll = callback; return 1; };
  const $ = selector => document.querySelector(selector);
  const rememberView = () => {};
  async function rpc(op, request) {
    if (op === 'preferences') return {commands: []};
    if (op !== 'logTail') throw Error('Unexpected operation: ' + op);
    if (sent && request.cursor?.offset !== sent) throw Error('Cursor mismatch');
    const count = batches.shift();
    if (!count) throw Error('Unexpected extra poll');
    const reset = sent === 0;
    const lines = Array.from({length: count}, () => 'row-' + String(sent++).padStart(4, '0'));
    return {reset, lines, channels: lines.map(() => 'system'), cursor: {generation: '1', offset: sent}};
  }
  /* PRODUCTION */
  return {
    mount: () => renderTerminal(view, epoch, {telemetry: null}),
    async advance() { const next = poll; poll = undefined; await next(); },
    get sent() { return sent; },
    dispose() { ++epoch; releaseList(); },
  };
}
async function exercise(first) {
  const view = document.body.appendChild(document.createElement('section'));
  const terminal = makeTerminal(view);
  const selection = document.getSelection();
  try {
    await terminal.mount();
    const out = view.querySelector('.raw-terminal');
    const rows = () => [...out.querySelectorAll('.terminal-line')];
    const mountedIdle = rows().length;
    out.scrollTop = first * 21;
    out.dispatchEvent(new Event('scroll'));
    out.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}));
    const pinned = rows();
    const line = index => pinned.find(node => node.textContent === 'row-' + String(index).padStart(4, '0'))?.firstChild;
    const begin = line(first);
    const end = line(first + 2);
    if (!begin || !end) throw Error('Selection endpoints were not mounted');
    const selected = document.createRange();
    selected.setStart(begin, 0);
    selected.setEnd(end, end.length);
    selection.removeAllRanges();
    selection.addRange(selected);
    document.dispatchEvent(new PointerEvent('pointerup'));
    const samples = [];
    for (const appended of [0, 5, 13]) {
      if (appended) await terminal.advance();
      const visible = rows();
      samples.push({appended, sent: terminal.sent, firstRow: visible[0].textContent, lastRow: visible.at(-1).textContent,
        mounted: visible.length, selectedText: selection.toString(), collapsed: selection.isCollapsed});
    }
    return {first, mountedIdle, samples};
  } finally {
    selection.removeAllRanges();
    terminal.dispose();
    view.remove();
  }
}

const cases = `(async () => {
  const output = document.querySelector('#result');
  try {
    const results = [await exercise(10), await exercise(990)];
    output.textContent = JSON.stringify({userAgent: navigator.userAgent, results});
  } catch (err) { output.textContent = JSON.stringify({error: String(err.stack || err)}); }
})();`;
const suite = makeTerminal.toString().replace('/* PRODUCTION */', () => production);
const js = [virtual, suite, exercise.toString(), cases].join('\n');
const css = readFileSync(path.join(frontend, 'src/launcher-theme.css'), 'utf8') + '\n' + load('console.css');
const parent = path.join(root, 'target/engineering-research-selection');
mkdirSync(parent, {recursive: true});
const work = mkdtempSync(path.join(parent, 'run-'));
const page = path.join(work, 'probe.html');
writeFileSync(page, '<!doctype html><meta charset=utf-8><style>' + css + '</style><body><pre id="result"></pre><script>' +
  js.replace(/<\/script/gi, '<\\/script') + '</script></body>', {flag: 'wx'});
const html = execFileSync(browser, ['--headless', '--no-first-run', '--no-default-browser-check',
  '--disable-extensions', '--disable-background-networking', '--user-data-dir=' + path.join(work, 'profile'),
  '--dump-dom', pathToFileURL(page).href], {encoding: 'utf8', windowsHide: true, timeout: 30000, maxBuffer: 4 * 1024 * 1024,
  stdio: ['ignore', 'pipe', 'pipe']});
const match = /<pre id="result">([\s\S]*?)<\/pre>/.exec(html);
assert(match?.[1], 'Browser returned no result');
const data = JSON.parse(match[1]);
assert(!data.error, data.error);
for (const {first, samples} of data.results) {
  assert(samples[0].selectedText.includes('row-' + String(first).padStart(4, '0')));
  assert.equal(samples[1].selectedText, samples[0].selectedText, 'Retained text changed at the first append');
  assert.deepEqual(samples.map(s => s.sent), [1000, 1005, 1013]);
  if (first === 990) assert.equal(samples[2].selectedText, samples[0].selectedText, 'Surviving control changed');
}
writeFileSync(path.join(work, 'results.json'), JSON.stringify(data, null, 2), {flag: 'wx'});
console.log(JSON.stringify(data));

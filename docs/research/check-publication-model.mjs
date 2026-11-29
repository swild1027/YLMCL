/**
 * Bounded design model for a proposed managed game-root publication.
 * One payload, one root reference, a removable before-image journal, an optional
 * external catalogue, and three fixed requests. The root reference names a
 * retained chain of immutable receipts. Single-volume steps are atomic and
 * durable in this model. Only cooperating processes and process exits are modeled.
 * No filesystem calls, network, product code or additional dependencies.
 */
import assert from 'node:assert/strict';

const requests = {
  A: { expected: 'O', bytes: 'alpha' },
  B: { expected: 'O', bytes: 'beta' },
  R: { expected: 'A', bytes: 'original' }, // different publication, same bytes as O
};
const last = chain => chain.at(-1) ?? 'O';
const bytesOf = revision => revision === 'O' ? 'original' : requests[revision].bytes;

const initial = {
  phase: 'idle', bytes: 'original', head: '', catalogue: '', journal: null,
  decisions: '', // specification observer; it never drives admission, writes or recovery
};

function admit(state, id, policy) {
  if (!policy.forgetReceipt && state.head.includes(id)) return 'known-' + id;
  const current = last(state.head);
  const expected = requests[id].expected;
  const matches = policy.compareOnlyContent
    ? bytesOf(current) === bytesOf(expected)
    : current === expected;
  return matches ? 'start' : 'conflict';
}

function successors(s, policy) {
  const edges = [];
  const step = (action, fields) => edges.push({ action, state: { ...s, ...fields } });
  if (s.phase === 'idle') {
    // A refused request and a returned known receipt leave state unchanged.
    for (const id of Object.keys(requests)) {
      if (admit(s, id, policy) !== 'start') continue;
      step('begin-' + id, {
        phase: 'write-data',
        journal: { id, oldHead: s.head, oldBytes: s.bytes, committed: false },
      });
    }
    if (s.catalogue !== s.head) step('refresh-catalogue', { catalogue: s.head });
    return edges;
  }

  const j = s.journal;
  if (s.phase !== 'down') step('exit-process', { phase: 'down' });
  switch (s.phase) {
    case 'down':
      step('reopen', { phase: j.committed ? 'cleanup' : 'undo-data' });
      break;
    case 'write-data':
      step('replace-payload', { bytes: requests[j.id].bytes, phase: 'write-ref' });
      break;
    case 'write-ref':
      step('replace-root-ref', { head: j.oldHead + j.id, phase: 'decide' });
      break;
    case 'decide':
      step('commit-' + j.id, {
        journal: { ...j, committed: true }, phase: 'cleanup',
        decisions: s.decisions + j.id,
      });
      break;
    case 'undo-data':
      step('restore-payload', { bytes: j.oldBytes, phase: 'undo-ref' });
      break;
    case 'undo-ref':
      step('restore-root-ref', { head: j.oldHead, phase: 'cleanup' });
      break;
    case 'cleanup':
      step('release-root', { journal: null, phase: 'idle' });
      break;
    default:
      throw Error('Unknown phase: ' + s.phase);
  }
  return edges;
}

function violation(s, policy) {
  let parent = 'O';
  const accepted = new Set();
  for (const id of s.decisions) {
    if (accepted.has(id)) return 'repeated-publication';
    if (requests[id].expected !== parent) return 'stale-base-accepted';
    accepted.add(id);
    parent = id;
  }

  const readable = s.phase === 'idle' || (policy.readBeforeRecovery && s.phase === 'down');
  if (!readable) return null;
  const reported = policy.trustCatalogue ? s.catalogue : s.head;
  if (reported !== s.decisions) return 'wrong-published-receipt';
  if (s.bytes !== bytesOf(parent)) return 'mixed-payload-and-decision';
  if (s.phase === 'idle') {
    for (const id of accepted) {
      if (admit(s, id, policy) !== 'known-' + id) return 'retry-loses-result';
    }
  }
  return null;
}

function explore(policy) {
  const queue = [{ state: initial, trace: [] }];
  const seen = new Set([JSON.stringify(initial)]);
  const settled = new Set();
  let edges = 0;
  let exitEdges = 0;
  for (let i = 0; i < queue.length; i++) {
    const { state, trace } = queue[i];
    const error = violation(state, policy);
    if (error) return { error, trace };
    if (state.phase === 'idle') settled.add(state.decisions || 'O');
    for (const edge of successors(state, policy)) {
      edges++;
      if (edge.action === 'exit-process') exitEdges++;
      const key = JSON.stringify(edge.state);
      if (seen.has(key)) continue;
      seen.add(key);
      queue.push({ state: edge.state, trace: [...trace, edge.action] });
    }
  }
  // From every reachable interrupted state, recovery must also finish if I/O
  // succeeds and the new owner lives. Crash loops are still in the BFS above.
  let interruptedStates = 0;
  let maxRecoverySteps = 0;
  for (const { state } of queue) {
    if (state.phase !== 'down') continue;
    interruptedStates++;
    const path = new Set();
    let current = state;
    while (current.phase !== 'idle') {
      const key = JSON.stringify(current);
      assert(!path.has(key), 'Recovery without a new exit looped');
      path.add(key);
      const progress = successors(current, policy).filter(edge => edge.action !== 'exit-process');
      assert.equal(progress.length, 1, 'Recovery requires one unambiguous next step');
      current = progress[0].state;
    }
    assert.equal(current.decisions, state.decisions, 'Recovery created a new commit');
    assert.equal(violation(current, policy), null);
    maxRecoverySteps = Math.max(maxRecoverySteps, path.size);
  }
  return {
    states: seen.size, edges, exitEdges, interruptedStates, maxRecoverySteps,
    settledHistories: [...settled].sort(),
  };
}

const proposed = explore({});
assert.deepEqual(proposed.settledHistories, ['A', 'AR', 'B', 'O']);
const controls = {};
for (const [variant, expected] of Object.entries({
  compareOnlyContent: 'stale-base-accepted',
  trustCatalogue: 'wrong-published-receipt',
  readBeforeRecovery: 'mixed-payload-and-decision',
  forgetReceipt: 'retry-loses-result',
})) {
  const result = explore({ [variant]: true });
  assert.equal(result.error, expected, variant);
  controls[variant] = result;
}
console.log(JSON.stringify({ proposed, controls }, null, 2));

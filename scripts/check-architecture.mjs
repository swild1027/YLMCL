#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

// Direct local Cargo edges. Lists are allowances, not an assertion that every
// edge must be used. A dev/build edge is not permission for a production edge.
const allowed = {
  core: {},
  storage: {},
  history: { normal: ['core', 'storage'] },
  // Session recovery is a leaf: the supervisor must not pull in launcher or UI crates.
  session: {},
  contract: { normal: ['core'] },
  download: { normal: ['core', 'storage'] },
  orchestrator: { normal: ['core', 'download', 'storage'] },
  app: { normal: ['history', 'contract', 'core', 'download', 'orchestrator', 'session', 'storage'] },
  'suite-ipc': { normal: ['download', 'storage'] },
  'server-suite': { normal: ['history', 'contract', 'core', 'download', 'orchestrator', 'storage', 'suite-ipc'] },
  'desktop-host': { normal: ['app', 'contract', 'storage', 'suite-ipc'] },
  cli: { normal: ['app', 'contract', 'core'], dev: ['orchestrator', 'storage'] },
  gpui: { normal: ['app', 'contract', 'desktop-host', 'session', 'storage'] },
};
const manifests = ['Cargo.toml', 'desktop-gpui/Cargo.toml'];
const fullName = role => 'ylmcl-' + role;
const byName = new Map(Object.entries(allowed).map(([role, edges]) => [fullName(role), edges]));

export function architectureErrors(packages, realpath = fs.realpathSync) {
  const dirs = new Map();
  const errors = new Set();
  for (const pkg of packages) {
    const dir = realpath(path.dirname(pkg.manifest_path));
    if (dirs.has(dir) && dirs.get(dir) !== pkg.name) errors.add('Multiple package names own ' + dir);
    dirs.set(dir, pkg.name);
    if (!byName.has(pkg.name)) errors.add(pkg.name + ': classify the new Cargo package in check-architecture.mjs');
  }
  for (const pkg of packages) {
    const policy = byName.get(pkg.name);
    if (!policy) continue;
    for (const dep of pkg.dependencies) {
      const kind = dep.kind ?? 'normal';
      if (!dep.path) {
        if (byName.has(dep.name)) errors.add(pkg.name + ' -> ' + dep.name + ': first-party dependencies must be local');
        continue;
      }
      const owner = dirs.get(realpath(dep.path));
      if (owner !== dep.name) {
        errors.add(pkg.name + ' -> ' + dep.name + ': local dependency does not resolve to an inventoried package');
        continue;
      }
      // Test/build uses may also reach normal dependencies already allowed.
      const targets = [...policy.normal ?? [], ...(kind === 'normal' ? [] : policy[kind] ?? [])];
      if (!targets.some(role => fullName(role) === owner)) {
        errors.add(pkg.name + ' -> ' + owner + ' (' + kind + '): dependency crosses the Cargo layer boundary');
      }
    }
  }
  return [...errors].sort();
}

// Only check resolved feature sets when dependencies are present. The ordinary
// metadata gate must still work directly after a clean checkout without a cache.
export function productFeatureErrors(graph) {
  const reserved = new Map([
    ['ylmcl-app', ['pack-fixture', 'fault-lab']],
    ['ylmcl-storage', ['fault-lab']],
    ['ylmcl-server-suite', ['forge-capture-preview']],
    ['ylmcl-gpui', ['ui-replay', 'headless-ui']],
    ...['gpui-kit','gpui-component','gpui-pre','gpui-pre-windows']
      .map(name => [name, ['test-support']]),
  ]);
  const errors = new Set();
  for (const line of graph.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const pipe = line.lastIndexOf('|');
    if (pipe < 1) throw Error('Unexpected cargo tree format');
    const name = line.split(' ', 1)[0];
    const features = line.slice(pipe + 1).replace(/\s+\(\*\)$/, '').split(',');
    for (const feature of reserved.get(name) || []) {
      if (features.includes(feature)) errors.add(name + '/' + feature + ' is for development only');
    }
  }
  return [...errors].sort();
}

function checkProduct(root) {
  const errors = [];
  for (const manifest of manifests) {
    const targets = manifest === 'Cargo.toml'
      ? ['-p', 'ylmcl-server-suite', '-p', 'ylmcl-session'] : ['-p', 'ylmcl-gpui'];
    const result = spawnSync('cargo', ['tree', '--frozen', '--target', 'x86_64-pc-windows-msvc',
      '--prefix', 'none', '--edges', 'normal,build', '--format', '{p}|{f}',
      '--manifest-path', manifest, ...targets], {cwd:root, encoding:'utf8', windowsHide:true,
      maxBuffer:16 * 1024 ** 2});
    if (result.error || result.status !== 0) throw Error(result.error?.message ?? result.stderr.trim());
    if (!result.stdout.includes('ylmcl-')) throw Error('No product package in resolved build');
    errors.push(...productFeatureErrors(result.stdout));
  }
  return errors;
}

export function loadPackages(root) {
  return manifests.flatMap(manifest => {
    const result = spawnSync('cargo', ['metadata', '--no-deps', '--locked', '--offline',
      '--format-version', '1', '--manifest-path', manifest], {
      cwd: root, encoding: 'utf8', windowsHide: true, maxBuffer: 8 * 1024 * 1024,
    });
    if (result.error || result.status !== 0) {
      throw new Error(manifest + ': ' + (result.error?.message ?? result.stderr.trim()));
    }
    return JSON.parse(result.stdout).packages;
  });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const root = path.resolve(path.dirname(process.argv[1]), '..');
    const packages = loadPackages(root);
    const errors = architectureErrors(packages);
    if (process.argv.includes('--product')) errors.push(...checkProduct(root));
    if (errors.length) {
      console.error(errors.join('\n'));
      process.exitCode = 1;
    } else {
      console.log('Cargo layer boundaries verified: ' + packages.length + ' local packages in ' + manifests.length + ' workspaces.');
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

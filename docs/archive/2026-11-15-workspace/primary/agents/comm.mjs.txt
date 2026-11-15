// Ephemeral, local conversation shared by linked worktrees. Not a task ledger.
import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const ROLES = ['leader', 'ds-executor', 'ds-reviewer', 'gpt-executor'];
const RETENTION_MS = 24 * 60 * 60 * 1000;
const role = value => {
  if (!ROLES.includes(value)) throw new Error('Unknown role: ' + value);
  return value;
};

export class Mailbox {
  constructor(directory) { this.directory = directory; }

  files(recipient) {
    const directory = path.join(this.directory, role(recipient));
    return fs.existsSync(directory) ? fs.readdirSync(directory).map(name => path.join(directory, name)) : [];
  }

  peek(recipient) {
    return this.files(recipient).filter(file => file.endsWith('.pending.json'))
      .map(file => JSON.parse(fs.readFileSync(file, 'utf8')))
      .sort((a, b) => a.created_at.localeCompare(b.created_at));
  }

  send(from, to, text) {
    role(from);
    // Routine broadcasts stay with the execution team; leader is opt-in.
    const recipients = to === 'all' ? ROLES.filter(value => value !== from && value !== 'leader') : [role(to)];
    if (!text?.trim()) throw new Error('Message must not be empty');
    const id = randomUUID();
    for (const recipient of recipients) {
      const directory = path.join(this.directory, recipient);
      fs.mkdirSync(directory, { recursive: true });
      const file = path.join(directory, id + '.pending.json');
      const temporary = file + '.tmp';
      fs.writeFileSync(temporary, JSON.stringify({ id, from, to: recipient, created_at: new Date().toISOString(), text }) + '\n');
      fs.renameSync(temporary, file);
    }
    this.prune();
    return id;
  }

  read(recipient) {
    const messages = this.peek(recipient);
    for (const message of messages) {
      const file = path.join(this.directory, recipient, message.id);
      try {
        fs.renameSync(file + '.pending.json', file + '.read.json');
        fs.utimesSync(file + '.read.json', new Date(), new Date());
      } catch (error) {
        if (error.code !== 'ENOENT') throw error; // Another reader already consumed it.
      }
    }
    this.prune();
    return messages;
  }

  prune(now = Date.now()) {
    let removed = 0;
    for (const recipient of ROLES) for (const file of this.files(recipient)) {
      if (!file.endsWith('.read.json')) continue;
      try {
        if (now - fs.statSync(file).mtimeMs < RETENTION_MS) continue;
        fs.rmSync(file, { force: true });
        removed++;
      } catch (error) { if (error.code !== 'ENOENT') throw error; }
    }
    return removed;
  }
}

export function openMailbox(root) {
  const common = execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], {
    cwd: root, encoding: 'utf8', windowsHide: true,
  }).trim();
  return new Mailbox(path.join(common, 'agent-chat'));
}

function cli() {
  const [command, from, to, ...words] = process.argv.slice(2);
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const mailbox = openMailbox(root);
  switch (command) {
    case 'send': console.log(mailbox.send(from, to, words.join(' '))); break;
    case 'read':
    case 'peek': {
      const messages = command === 'read' ? mailbox.read(from) : mailbox.peek(from);
      console.log(messages.length ? messages.map(message =>
        `[${message.id}] ${message.from} → ${message.to} (${message.created_at})\n${message.text}`,
      ).join('\n\n') : 'No unread messages.');
      break;
    }
    case 'prune': console.log(`Removed ${mailbox.prune()} read message(s).`); break;
    case 'path': console.log(mailbox.directory); break;
    default: throw new Error('Usage: node agents/comm.mjs send FROM TO|all "text" | read ROLE | peek ROLE | prune | path');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { cli(); } catch (error) { console.error(error.message); process.exitCode = 1; }
}

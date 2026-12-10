import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { brief } from './brief.mjs';
import { inspectWorkspace } from './workspace-hygiene.mjs';
test('linked-tree inspection reports its own dirty HEAD and reads only the primary handoff when requested',t=>{
 // Native realpath resolves aliases such as Windows RUNNER~1 vs runneradmin.
 const real=fs.realpathSync.native;
 const temp=real(os.tmpdir());
 const root=fs.mkdtempSync(path.join(temp,'ylmcl-brief-'));
 t.after(()=>{assert.equal(real(path.dirname(root)),temp);fs.rmSync(root,{recursive:true,force:true});});
 const git=(cwd,...args)=>execFileSync('git',args,{cwd,encoding:'utf8',windowsHide:true,stdio:['ignore','pipe','pipe']});
 git(root,'init','-b','codex/primary');git(root,'config','user.name','Fixture');git(root,'config','user.email','fixture@example.invalid');
 fs.mkdirSync(path.join(root,'agents'));fs.writeFileSync(path.join(root,'agents/CURRENT.md'),'primary facts');git(root,'add','--','agents/CURRENT.md');git(root,'commit','-m','fixture');
 const linked=path.join(root,'workspaces','linked');git(root,'worktree','add','-b','main',linked);
 fs.writeFileSync(path.join(linked,'agents/CURRENT.md'),'stale linked snapshot');
 const b=brief(linked);assert.equal(real(b.primary),real(root));assert.ok(!Object.hasOwn(b,'handoff'));assert.equal(brief(linked,{includeHandoff:true}).handoff,'primary facts');assert.equal(b.branch,'main');assert.equal(b.dirty,' M agents/CURRENT.md');
 assert.equal(b.primary_head,git(root,'rev-parse','HEAD').trim());
 git(linked,'add','--','agents/CURRENT.md');assert.equal(brief(linked).dirty,'M  agents/CURRENT.md');
 const audit=inspectWorkspace(root);assert.equal(audit.worktrees[0].isPrimary,true);assert.equal(audit.worktrees.find(w=>real(w.path)===real(linked)).isPrimary,false);
 fs.unlinkSync(path.join(root,'agents/CURRENT.md'));assert.throws(()=>brief(linked),/Primary handoff missing/);
});

import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdirSync,mkdtempSync,writeFileSync,readFileSync,unlinkSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {spawnSync} from 'node:child_process';
const scanner=readFileSync(new URL('../scripts/check-privacy.mjs',import.meta.url));
function fixture(){mkdirSync('.work',{recursive:true});const root=mkdtempSync(resolve('.work','privacy-'));mkdirSync(join(root,'.private'));writeFileSync(join(root,'check.mjs'),scanner);writeFileSync(join(root,'.private','privacy-patterns.json'),'["Example confidential marker"]');return root;}
function scan(root){return spawnSync(process.execPath,['check.mjs'],{cwd:root,encoding:'utf8'});}
function git(root,...args){const result=spawnSync('git',args,{cwd:root,encoding:'utf8'});assert.equal(result.status,0,result.stderr);}
test('privacy scan excludes local private files and detects public content and paths',()=>{
 const root=fixture();writeFileSync(join(root,'.private','note.txt'),'Example confidential marker');assert.equal(scan(root).status,0);
 writeFileSync(join(root,'leak.txt'),'Example confidential marker');assert.equal(scan(root).status,1);unlinkSync(join(root,'leak.txt'));
 writeFileSync(join(root,'Example confidential marker.txt'),'Neutral');assert.equal(scan(root).status,1);
});
test('privacy scan detects staged content independently of working copy',()=>{
 const root=fixture();git(root,'init','--quiet');writeFileSync(join(root,'example.txt'),'Example confidential marker');git(root,'add','example.txt');
 writeFileSync(join(root,'example.txt'),'Neutral replacement');const result=scan(root);assert.equal(result.status,1);assert.match(result.stderr,/index:/);
});
test('privacy scan detects deleted confidential content in Git history',()=>{
 const root=fixture();git(root,'init','--quiet');writeFileSync(join(root,'example.txt'),'Example confidential marker');git(root,'add','example.txt');
 git(root,'-c','user.name=Example','-c','user.email=example@example.invalid','-c','commit.gpgsign=false','commit','--quiet','-m','Neutral test fixture');
 unlinkSync(join(root,'example.txt'));git(root,'add','-u');
 const result=scan(root);assert.equal(result.status,1);assert.match(result.stderr,/history:/);
});
test('privacy scan identifies P9 backup and export files by name', () => {
 const root = fixture();
 const archive = 'test-profile.lcbackup';
 const personal = 'lifecontrol-data-20261209.json';
 writeFileSync(join(root, archive), 'example');
 writeFileSync(join(root, personal), '{}');
 const files = scan(root);
 assert.equal(files.status, 1);
 assert(files.stderr.includes(archive));
 assert(files.stderr.includes(personal));

 mkdirSync(join(root, 'backup-safety'));
 const safety = 'backup-safety/example.lcbackup';
 writeFileSync(join(root, safety), 'example');
 git(root, 'init', '--quiet');
 git(root, 'add', safety);
 assert(scan(root).stderr.includes('tracked: ' + safety));
});

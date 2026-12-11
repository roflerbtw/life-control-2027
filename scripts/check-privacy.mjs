import {readdirSync,readFileSync,existsSync,lstatSync} from 'node:fs';
import {join,relative} from 'node:path';
import {spawnSync} from 'node:child_process';
const skip=new Set(['.private','.tools','.work','.git','target','node_modules','dist','backups','backup-safety','.recovery-pending','gen']);
const recoveryDirectory=/^(?:\.p9-recovery-|recovered-)/;
const privateFile=/\.(?:db|sqlite|sqlite3|backup|lcbackup)(?:[-.]|$)|(?:^|[\\/])(?:backup-settings\.json|lifecontrol-(?:data|templates|statistics|diagnostic)-[^/\\]+\.(?:json|csv)|\.lifecontrol-[^/\\]+\.part|\.p9-install-[^/\\]+)$/i;
const privatePath=path=>path.split(/[\\/]/).some(part=>skip.has(part)||recoveryDirectory.test(part))||privateFile.test(path);
function files(dir='.') {return readdirSync(dir).flatMap(name=>{
  if(skip.has(name)||recoveryDirectory.test(name)) return [];
  const p=join(dir,name),s=lstatSync(p);
  if(s.isSymbolicLink()) throw new Error(`Public symlink requires review: ${p}`);
  return s.isDirectory()?files(p):[p];
});}
// Sensitive terms stay private; only counts/paths are reported.
const patternFile='.private/privacy-patterns.json';
const privateTerms=existsSync(patternFile)?JSON.parse(readFileSync(patternFile,'utf8')):[];
const forbidden=privateTerms.map(s=>s.toLocaleLowerCase());
const personalPaths=/[A-Z]:[\\/]Users[\\/]|\/Users\/|\/home\//i;
const secret=/-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{30,}/;
const issues=[];let scanned=0;
function inspect(path,text){
  if(personalPaths.test(text)||secret.test(text)||forbidden.some(s=>text.toLocaleLowerCase().includes(s))) issues.push(path);
}
for(const file of files()){
  const path=relative('.',file);
  inspect(path,path);
  if(privateFile.test(path)) {issues.push(path);continue;}
  const data=readFileSync(file);
  if(data.includes(0)) {
    const approvedIcons=/^src-tauri[\\/]icons[\\/].+\.(png|ico|icns)$/.test(path);
    const reviewedScreens=/^docs[\\/]screenshots[\\/](01-welcome|02-day-dark|03-builder|04-history|05-statistics|06-marathons|07-learning|08-goals|09-settings|10-light-theme|11-dark-theme)\.png$/.test(path);
    const helpIllustrations=/^src[\\/]help[\\/]illustrations[\\/](schedule|backup)\.webp$/.test(path);
    if(!approvedIcons&&!reviewedScreens&&!helpIllustrations) issues.push(`${path}: unexpected binary`);
    continue;
  }
  inspect(path,data.toString('utf8'));scanned++;
}
const git=spawnSync('git',['rev-parse','--is-inside-work-tree'],{encoding:'utf8'});
if(git.error) throw new Error('Git unavailable: history inspection cannot run');
let history='NOT APPLICABLE: no Git repository/history';
if(git.status===0){
  const tracked=spawnSync('git',['ls-files','-z'],{encoding:'utf8'});
  if(tracked.status!==0) throw new Error('Cannot inspect tracked paths');
  for(const path of tracked.stdout.split('\0').filter(Boolean)) {
    if(privatePath(path)) {issues.push(`tracked: ${path}`);continue;}
    const staged=spawnSync('git',['show',`:${path}`],{encoding:'utf8',maxBuffer:16*1024*1024});
    if(staged.status!==0) throw new Error('Cannot inspect staged blob');
    inspect(`index: ${path}`,path+'\n'+staged.stdout);
  }
  const commits=spawnSync('git',['rev-list','--all'],{encoding:'utf8'});
  if(commits.status!==0) throw new Error('Cannot inspect Git history');
  for(const commit of commits.stdout.trim().split('\n').filter(Boolean)) {
    const tree=spawnSync('git',['ls-tree','-r','--name-only',commit],{encoding:'utf8'});
    if(tree.status!==0) throw new Error('Cannot read commit tree');
    for(const path of tree.stdout.trim().split('\n').filter(Boolean)) {
      if(privatePath(path)) {issues.push(`history path: ${commit.slice(0,8)} ${path}`);continue;}
      const blob=spawnSync('git',['show',`${commit}:${path}`],{encoding:'utf8',maxBuffer:16*1024*1024});
      if(blob.status!==0) throw new Error('Cannot inspect history blob');
      inspect(`history: ${commit.slice(0,8)} ${path}`,path+'\n'+blob.stdout);
    }
  }
  history='PASS: all reachable commits scanned (rerun before publication)';
}
console.log(`Public files scanned: ${scanned}; private terms loaded: ${privateTerms.length}; ${history}`);
if(issues.length){console.error([...new Set(issues)].join('\n'));process.exitCode=1;}
else console.log('PASS: no configured personal data, private artifacts, secrets or user paths in public files');
if(!existsSync(patternFile)) console.log('LIMITATION: private personal-term dictionary absent; manual review required');

import {readFileSync,writeFileSync,mkdirSync,readdirSync,copyFileSync,statSync} from 'node:fs';
import {join,dirname} from 'node:path';
const data=JSON.parse(readFileSync('.work/cargo-metadata.json','utf8').replace(/^\uFEFF/,''));
const packages=data.packages.filter(p=>p.source).sort((a,b)=>a.name.localeCompare(b.name));
const lock=JSON.parse(readFileSync('package-lock.json','utf8'));
const npm=Object.entries(lock.packages).filter(([path])=>path).map(([path,p])=>({name:path.split('node_modules/').at(-1),version:p.version,license:p.license??JSON.parse(readFileSync(join(path,'package.json'),'utf8')).license,dev:!!p.dev,path}));
const rows=packages.map(p=>`| ${p.name} | ${p.version} | ${p.license??'UNKNOWN'} | [source](https://crates.io/crates/${p.name}/${p.version}) |`);
const npmRows=npm.sort((a,b)=>a.name.localeCompare(b.name)).map(p=>`| ${p.name} | ${p.version} | ${p.license??'UNKNOWN'} | ${p.dev?'build/QA':'runtime/resource'} |`);
const mpl=packages.filter(p=>p.license?.includes('MPL-2.0'));
mkdirSync('resources/licenses',{recursive:true});
let notices=0;
function copyNotices(root,prefix){for(const name of readdirSync(root)){const source=join(root,name);if(/^(licen[cs]e|ofl|notice)([._-]|$)/i.test(name)&&statSync(source).isFile()){copyFileSync(source,join('resources/licenses',`${prefix}-${name}`));notices++;}}}
for(const p of npm.filter(p=>!p.dev))copyNotices(p.path,p.name.replace(/[^A-Za-z0-9._-]/g,'_'));
for(const p of mpl)copyNotices(dirname(p.manifest_path),`rust-${p.name}`);
const report=`# Third-party dependency licenses — P2\n\nProject code: MIT (approved), see LICENSE. Generated from locked Windows desktop Cargo metadata and package-lock.json. No local source paths are published here.\n\n## Rust dependencies (${packages.length})\n\n| Package | Locked version | Declared license | Source |\n|---|---|---|---|\n${rows.join('\n')}\n\n## npm dependencies (${npm.length})\n\n| Package | Locked version | Declared license | Scope |\n|---|---|---|---|\n${npmRows.join('\n')}\n\n## Notices and remaining release work\n\n${notices} upstream license/notice files copied to resources/licenses: shipped frontend resources and MPL-declared crates. Manrope is OFL-1.1; Lucide is ISC. SQLite's bundled C sources carry a public-domain dedication; wrappers have their own declared licenses.\n\nMPL-2.0 declarations: ${mpl.map(p=>`${p.name} ${p.version}`).join(', ')}. These are not relabeled MIT. Before public executable distribution, preserve applicable notices and provide the corresponding covered source under MPL as required by [Mozilla MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/) and its [FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/). No upstream files were modified. The complete executable release notice/source process is a P10 gate; this report is not a claim that the installer is ready.\n\nAlso retain Unicode-3.0 notices for the packages that require them and applicable MIT/Apache/BSD/Zlib texts in the final distribution. Build-only/other-platform entries do not automatically mean those binaries are shipped. No publication has occurred.\n`;
writeFileSync('docs/DEPENDENCY-LICENSES.md',report);
const missing=packages.filter(p=>!p.license).length+npm.filter(p=>!p.license).length;
console.log(`License inventory: ${packages.length} Rust, ${npm.length} npm; missing declarations ${missing}; copied notices ${notices}; MPL declarations ${mpl.length}`);
if(missing)process.exitCode=1;

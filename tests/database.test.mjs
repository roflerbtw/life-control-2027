import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync, backup } from 'node:sqlite';
import { readFileSync, mkdirSync, mkdtempSync } from 'node:fs';
import { resolve } from 'node:path';
const sql = readFileSync(new URL('../src-tauri/migrations/001_initial.sql', import.meta.url), 'utf8');
const universal = ['002_universal.sql','003_approved_rules.sql'].map(f=>readFileSync(new URL(`../src-tauri/migrations/${f}`,import.meta.url),'utf8')).join('\n');
function db() {
  const d = new DatabaseSync(':memory:');
  d.exec('PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;');
  d.exec(sql); d.exec(universal); d.exec('COMMIT; PRAGMA foreign_keys=ON;');
  d.exec("INSERT INTO categories(id,name) VALUES('routine','Example category')");
  d.prepare('INSERT INTO template_versions(id,kind,version,created_at) VALUES(?,?,?,?)').run('weekday-1','custom',1,'2030-01-01T00:00:00Z');
  d.prepare('INSERT INTO days(date,template_id,timezone) VALUES(?,?,?)').run('2030-01-07','weekday-1','Etc/UTC');
  return d;
}
function task(d,id,status='pending',required=1,reason=null) {
  d.prepare(`INSERT INTO tasks(id,day,title,category,required,planned_start,planned_end,deadline,point_event,status,reason,marked_at)
    VALUES(?,'2030-01-07','Тест','routine',?,100,200,200,0,?,?,?)`).run(id,required,status,reason,['done','late'].includes(status)?200:null);
}
test('migration seeds contain no fictional results, book progress or durations',()=>{
  const d = new DatabaseSync(':memory:'); d.exec(sql);d.exec(universal);
  for (const table of ['days','tasks','day_results','time_sessions','achievements','books','marathons','template_versions','goal_definitions']) assert.equal(d.prepare(`SELECT count(*) n FROM ${table}`).get().n,0);
  assert.equal(d.prepare('PRAGMA user_version').get().user_version,3); d.close();
});
test('approved discipline formula, pending denominator, exclusions and no result',()=>{
  const d=db(); task(d,'a','done');task(d,'b','late');task(d,'c','excused',1,'Самочувствие');task(d,'d','missed',0);
  assert.equal(d.prepare('SELECT score FROM discipline_live').get().score,90);
  task(d,'e');assert.equal(d.prepare('SELECT score FROM discipline_live').get().score,60);
  d.exec('DELETE FROM tasks'); assert.equal(d.prepare('SELECT score FROM discipline_live').get().score,null); d.close();
});
test('mandatory miss and cancellation require nonblank reasons; status constrained',()=>{
  const d=db(); for (const s of ['missed','excused','fake']) assert.throws(()=>task(d,s,s,1,' ')); d.close();
});
test('unknown actual values stay NULL; invalid measured intervals rejected',()=>{
  const d=db();task(d,'a','done');const r=d.prepare('SELECT actual_start,actual_end,actual_seconds,source FROM tasks').get();
  assert.deepEqual({...r},{actual_start:null,actual_end:null,actual_seconds:null,source:null});
  assert.throws(()=>d.exec("UPDATE tasks SET actual_seconds=120"));
  assert.throws(()=>d.exec("UPDATE tasks SET actual_start=20,actual_end=10,source='user'")); d.close();
});
test('atomic rollback, foreign keys and integrity',()=>{
  const d=db();d.exec('BEGIN IMMEDIATE');task(d,'a');
  assert.throws(()=>task(d,'a'));d.exec('ROLLBACK');assert.equal(d.prepare('SELECT count(*) n FROM tasks').get().n,0);
  assert.throws(()=>d.exec("DELETE FROM template_versions"));
  assert.equal(d.prepare('PRAGMA integrity_check').get().integrity_check,'ok');assert.equal(d.prepare('PRAGMA foreign_key_check').all().length,0);d.close();
});
test('template immutability and append-only audit',()=>{
  const d=db();d.exec(`INSERT INTO audit_log(entity,entity_id,operation,at,reason) VALUES('day','2030-01-07','edit',1,'Исправление')`);
  assert.throws(()=>d.exec('DELETE FROM audit_log'));assert.throws(()=>d.exec("UPDATE audit_log SET reason='x'"));
  assert.throws(()=>d.exec('UPDATE template_versions SET version=2'));d.close();
});
test('snapshot formula validated in database',()=>{
  const d=db(); assert.throws(()=>d.exec("INSERT INTO day_results VALUES('2030-01-07',1,1,2,1,1,0,100,'standard-v1',0)"));
  d.exec("INSERT INTO day_results VALUES('2030-01-07',1,1,2,1,1,0,90,'standard-v1',0)");
  assert.throws(()=>d.exec("INSERT INTO day_results VALUES('2030-01-07',2,1,0,0,0,0,100,'standard-v1',0)"));d.close();
});
test('all seven task statuses accepted with their required evidence',()=>{
  const d=db();for(const s of ['pending','active','done','late','rescheduled','missed','excused']) task(d,s,s,1,'Причина');
  assert.equal(d.prepare('SELECT count(*) n FROM tasks').get().n,7);d.close();
});
test('independent weekly schedules, flexible and cross-midnight tasks',()=>{
  const d=db();
  d.exec("INSERT INTO template_tasks(id,template_id,title,required,start_min,end_min,end_day_offset,weekdays) VALUES('a','weekday-1','Night task',1,1410,30,1,1)");
  d.exec("INSERT INTO template_tasks(id,template_id,title,required,weekdays) VALUES('b','weekday-1','Flexible task',0,64)");
  assert.throws(()=>d.exec("INSERT INTO template_tasks(id,template_id,title,required,start_min,end_min,end_day_offset,weekdays) VALUES('c','weekday-1','Invalid',1,1410,30,0,1)"));
  assert.equal(d.prepare("SELECT weekdays FROM template_tasks WHERE id='b'").get().weekdays,64);d.close();
});
test('SQLite online backup preserves committed WAL data and passes integrity', async()=>{
  mkdirSync('.work',{recursive:true});const dir=mkdtempSync(resolve('.work','backup-'));
  const original=new DatabaseSync(resolve(dir,'source.db'));original.exec('PRAGMA journal_mode=WAL; PRAGMA foreign_keys=OFF');original.exec(sql);original.exec(universal);original.exec('PRAGMA foreign_keys=ON');
  original.exec("INSERT INTO settings VALUES('test.backup','42')");
  await backup(original,resolve(dir,'copy.db'));const copy=new DatabaseSync(resolve(dir,'copy.db'));
  assert.equal(copy.prepare("SELECT value_json FROM settings WHERE key='test.backup'").get().value_json,'42');
  assert.equal(copy.prepare('PRAGMA integrity_check').get().integrity_check,'ok');
  assert.deepEqual(copy.prepare('PRAGMA foreign_key_check').all(),[]);copy.close();original.close();
});

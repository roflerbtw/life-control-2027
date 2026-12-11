import {test} from 'node:test';
import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync} from 'node:fs';
const sql=['001_initial.sql','002_universal.sql','003_approved_rules.sql'].map(f=>readFileSync(new URL(`../src-tauri/migrations/${f}`,import.meta.url),'utf8'));
function db(){const d=new DatabaseSync(':memory:');d.exec('PRAGMA foreign_keys=OFF;BEGIN IMMEDIATE');sql.forEach(s=>d.exec(s));d.exec('COMMIT;PRAGMA foreign_keys=ON');return d;}
test('arbitrary categories and all goal types',()=>{
 const d=db();d.exec("INSERT INTO categories VALUES('custom','Моя категория','#123456','star')");
 for(const [i,kind] of ['check','quantity','duration','composite'].entries()) d.prepare('INSERT INTO goal_definitions(id,title,kind,required) VALUES(?,?,?,1)').run(String(i),'Цель',kind);
 assert.equal(d.prepare('SELECT count(*) n FROM goal_definitions').get().n,4);d.close();
});
test('custom rules freeze snapshots; pending never earns configured miss points',()=>{
 const d=db();d.exec("INSERT INTO discipline_rules VALUES('custom',1,100,50,20,5,'2030-01-01'); INSERT INTO days(date,timezone,rule_id) VALUES('2030-01-01','Etc/UTC','custom'); INSERT INTO tasks(id,day,title,required,status) VALUES('t','2030-01-01','Example',1,'pending')");
 assert.equal(d.prepare('SELECT score FROM discipline_live').get().score,0);
 d.exec("UPDATE tasks SET status='missed',reason='Example reason'");assert.equal(d.prepare('SELECT score FROM discipline_live').get().score,20);
 assert.throws(()=>d.exec("INSERT INTO day_results VALUES('2030-01-01',1,0,1,0,0,0,20,'custom',0)"));
 d.exec("INSERT INTO day_results VALUES('2030-01-01',1,0,1,0,0,0,20,'custom',1)");
 assert.throws(()=>d.exec("UPDATE discipline_rules SET late=10"));assert.throws(()=>d.exec("UPDATE days SET rule_id='standard-v1'"));
 assert.throws(()=>d.exec('UPDATE day_results SET score=100'));d.close();
});
test('one-off recurrence, seven-day masks, position and reminder configuration',()=>{
 const d=db();d.exec("INSERT INTO template_versions VALUES('template','custom',1,'2030-01-01','Example','standard-v1')");
 d.exec("INSERT INTO template_tasks(id,template_id,title,required,weekdays,once_on,position) VALUES('once','template','Example',0,0,'2030-01-01',5)");
 d.exec("INSERT INTO reminders VALUES('r',NULL,'once',-10,15,1)");
 assert.throws(()=>d.exec("INSERT INTO template_tasks(id,template_id,title,required,weekdays) VALUES('invalid','template','Example',0,0)"));
 assert.equal(d.prepare('SELECT repeat_minutes FROM reminders').get().repeat_minutes,15);d.close();
});
test('subtasks are separate from discipline denominator',()=>{
 const d=db();d.exec("INSERT INTO days(date,timezone) VALUES('2030-01-01','Etc/UTC'); INSERT INTO tasks(id,day,title,required) VALUES('parent','2030-01-01','Example',1)");
 for(let i=0;i<20;i++)d.prepare('INSERT INTO subtasks(id,task_id,title) VALUES(?,?,?)').run(String(i),'parent','Part');
 assert.equal(d.prepare('SELECT accountable FROM discipline_live').get().accountable,1);d.close();
});

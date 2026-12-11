-- Startup migration only; caller disables FK enforcement before BEGIN and checks
-- foreign_key_check before COMMIT, then restores FK enforcement unconditionally.
DROP VIEW discipline_live;
CREATE TABLE discipline_rules(
 id TEXT PRIMARY KEY, version INTEGER NOT NULL CHECK(version>0),
 on_time REAL NOT NULL CHECK(on_time BETWEEN 0 AND 100),
 late REAL NOT NULL CHECK(late BETWEEN 0 AND on_time),
 missed REAL NOT NULL CHECK(missed BETWEEN 0 AND late),
 grace_minutes INTEGER NOT NULL CHECK(grace_minutes BETWEEN 0 AND 1440),
 created_at TEXT NOT NULL
) STRICT;
INSERT INTO discipline_rules VALUES('standard-v1',1,100,80,0,30,strftime('%Y-%m-%dT%H:%M:%fZ','now'));
CREATE TRIGGER rules_no_update BEFORE UPDATE ON discipline_rules BEGIN SELECT RAISE(ABORT,'create a new rule version'); END;
CREATE TRIGGER rules_no_delete BEFORE DELETE ON discipline_rules BEGIN SELECT RAISE(ABORT,'rule history is immutable'); END;
CREATE TABLE template_versions_new(
 id TEXT PRIMARY KEY, kind TEXT NOT NULL, version INTEGER NOT NULL CHECK(version>0),
 created_at TEXT NOT NULL, name TEXT NOT NULL DEFAULT '',
 rule_id TEXT NOT NULL DEFAULT 'standard-v1' REFERENCES discipline_rules(id), UNIQUE(kind,version)
) STRICT;
INSERT INTO template_versions_new(id,kind,version,created_at) SELECT id,kind,version,created_at FROM template_versions;
DROP TABLE template_versions;
ALTER TABLE template_versions_new RENAME TO template_versions;
CREATE TRIGGER templates_no_update BEFORE UPDATE ON template_versions BEGIN SELECT RAISE(ABORT,'create a new template version'); END;
CREATE TRIGGER templates_no_delete BEFORE DELETE ON template_versions BEGIN SELECT RAISE(ABORT,'template history is immutable'); END;
CREATE TABLE categories(id TEXT PRIMARY KEY, name TEXT NOT NULL CHECK(length(trim(name))>0), color TEXT NOT NULL DEFAULT '#9080d0', icon TEXT NOT NULL DEFAULT 'circle') STRICT;
INSERT INTO categories(id,name) SELECT category,category FROM template_tasks UNION SELECT category,category FROM tasks;
CREATE TABLE template_tasks_new(
 id TEXT PRIMARY KEY, template_id TEXT NOT NULL REFERENCES template_versions(id),
 title TEXT NOT NULL CHECK(length(trim(title))>0), category TEXT REFERENCES categories(id),
 required INTEGER NOT NULL CHECK(required IN (0,1)),
 start_min INTEGER CHECK(start_min BETWEEN 0 AND 1439),
 end_min INTEGER CHECK(end_min BETWEEN 0 AND 1440),
 point_event INTEGER NOT NULL DEFAULT 0 CHECK(point_event IN (0,1)),
 sleep INTEGER NOT NULL DEFAULT 0 CHECK(sleep IN (0,1)),
 description TEXT NOT NULL DEFAULT '', duration_minutes INTEGER CHECK(duration_minutes>0),
 end_day_offset INTEGER NOT NULL DEFAULT 0 CHECK(end_day_offset BETWEEN 0 AND 1),
 weekdays INTEGER NOT NULL DEFAULT 127 CHECK(weekdays BETWEEN 0 AND 127),
 once_on TEXT, active_from TEXT, active_until TEXT,
 parallel INTEGER NOT NULL DEFAULT 0 CHECK(parallel IN (0,1)),
 grace_minutes INTEGER CHECK(grace_minutes BETWEEN 0 AND 1440),
 position INTEGER NOT NULL DEFAULT 0,
 CHECK((start_min IS NULL AND end_min IS NULL) OR (start_min IS NOT NULL AND end_min IS NOT NULL)),
 CHECK(start_min IS NULL OR end_min+1440*end_day_offset>=start_min),
 CHECK(once_on IS NOT NULL OR weekdays>0),
 CHECK(active_until IS NULL OR active_from IS NULL OR active_until>=active_from)
) STRICT;
INSERT INTO template_tasks_new(id,template_id,title,category,required,start_min,end_min,point_event,sleep,weekdays)
 SELECT t.id,t.template_id,t.title,t.category,t.required,t.start_min,t.end_min,t.point_event,t.sleep,
 CASE v.kind WHEN 'weekday' THEN 31 WHEN 'weekend' THEN 96 ELSE 127 END
 FROM template_tasks t JOIN template_versions v ON v.id=t.template_id;
DROP TABLE template_tasks;
ALTER TABLE template_tasks_new RENAME TO template_tasks;
CREATE INDEX template_tasks_schedule ON template_tasks(template_id,position);
CREATE TRIGGER template_tasks_no_update BEFORE UPDATE ON template_tasks BEGIN SELECT RAISE(ABORT,'create a new template version'); END;
CREATE TRIGGER template_tasks_no_delete BEFORE DELETE ON template_tasks BEGIN SELECT RAISE(ABORT,'template history is immutable'); END;
-- Days retain a frozen rule reference. Ad hoc days need no source template.
CREATE TABLE days_new(
 date TEXT PRIMARY KEY CHECK(length(date)=10 AND date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
 template_id TEXT REFERENCES template_versions(id), timezone TEXT NOT NULL,
 state TEXT NOT NULL DEFAULT 'open' CHECK(state IN ('open','closed')),
 notes TEXT NOT NULL DEFAULT '', closed_at TEXT, revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
 rule_id TEXT NOT NULL DEFAULT 'standard-v1' REFERENCES discipline_rules(id),
 CHECK((state='open' AND closed_at IS NULL) OR (state='closed' AND closed_at IS NOT NULL))
) STRICT;
INSERT INTO days_new(date,template_id,timezone,state,notes,closed_at,revision) SELECT * FROM days;
DROP TABLE days;
ALTER TABLE days_new RENAME TO days;
CREATE TABLE tasks_new(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date), template_task_id TEXT REFERENCES template_tasks(id),
 title TEXT NOT NULL CHECK(length(trim(title))>0), category TEXT REFERENCES categories(id),
 required INTEGER NOT NULL CHECK(required IN (0,1)),
 planned_start INTEGER, planned_end INTEGER, deadline INTEGER,
 point_event INTEGER NOT NULL DEFAULT 0 CHECK(point_event IN (0,1)),
 actual_start INTEGER, actual_end INTEGER,
 actual_seconds INTEGER CHECK(actual_seconds>=0), marked_at INTEGER,
 source TEXT CHECK(source IN ('user','timer','system')),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','active','done','late','rescheduled','missed','excused')),
 reason TEXT, comment TEXT NOT NULL DEFAULT '', revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
 description TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL DEFAULT 0,
 parallel INTEGER NOT NULL DEFAULT 0 CHECK(parallel IN (0,1)),
 grace_minutes INTEGER CHECK(grace_minutes BETWEEN 0 AND 1440),
 duration_minutes INTEGER CHECK(duration_minutes>0),
 CHECK((planned_start IS NULL AND planned_end IS NULL) OR (planned_start IS NOT NULL AND planned_end IS NOT NULL AND planned_end>=planned_start)),
 CHECK(actual_end IS NULL OR (actual_start IS NOT NULL AND actual_end>=actual_start)),
 CHECK((actual_start IS NULL AND actual_end IS NULL AND actual_seconds IS NULL) OR source IS NOT NULL),
 CHECK(status NOT IN ('done','late') OR marked_at IS NOT NULL),
 CHECK(NOT (status='missed' AND required=1) OR length(trim(coalesce(reason,'')))>0),
 CHECK(status!='excused' OR length(trim(coalesce(reason,'')))>0)
) STRICT;
INSERT INTO tasks_new(id,day,template_task_id,title,category,required,planned_start,planned_end,deadline,point_event,actual_start,actual_end,actual_seconds,marked_at,source,status,reason,comment,revision)
 SELECT * FROM tasks;
DROP TABLE tasks;
ALTER TABLE tasks_new RENAME TO tasks;
CREATE INDEX tasks_day ON tasks(day,status);
CREATE TRIGGER day_rule_immutable BEFORE UPDATE OF rule_id ON days WHEN NEW.rule_id!=OLD.rule_id BEGIN SELECT RAISE(ABORT,'day rule is frozen'); END;
CREATE INDEX tasks_deadline ON tasks(deadline) WHERE status IN ('pending','active','rescheduled');
CREATE TABLE day_results_new(
 day TEXT NOT NULL REFERENCES days(date), revision INTEGER NOT NULL CHECK(revision>0),
 at INTEGER NOT NULL, accountable INTEGER NOT NULL CHECK(accountable>=0),
 on_time INTEGER NOT NULL CHECK(on_time>=0), late INTEGER NOT NULL CHECK(late>=0),
 excused INTEGER NOT NULL CHECK(excused>=0), score REAL,
 rule_id TEXT NOT NULL DEFAULT 'standard-v1' REFERENCES discipline_rules(id),
 -- v1 did not store this counter. Preserve unknown as NULL during migration.
 missed_count INTEGER CHECK(missed_count>=0),
 PRIMARY KEY(day,revision), CHECK(on_time+late+coalesce(missed_count,0)<=accountable),
 CHECK((accountable=0 AND score IS NULL) OR (accountable>0 AND score IS NOT NULL AND score BETWEEN 0 AND 100))
) STRICT;
INSERT INTO day_results_new(day,revision,at,accountable,on_time,late,excused,score) SELECT * FROM day_results;
DROP TABLE day_results;
ALTER TABLE day_results_new RENAME TO day_results;
CREATE TRIGGER result_formula BEFORE INSERT ON day_results BEGIN
 SELECT CASE WHEN NEW.missed_count IS NULL THEN RAISE(ABORT,'explicit missed count required') END;
 SELECT CASE WHEN NEW.accountable>0 AND abs(NEW.score-(SELECT
 (NEW.on_time*r.on_time+NEW.late*r.late+NEW.missed_count*r.missed)/NEW.accountable
 FROM discipline_rules r WHERE r.id=NEW.rule_id))>0.000001 THEN RAISE(ABORT,'invalid discipline score') END;
 SELECT CASE WHEN NEW.rule_id!=(SELECT rule_id FROM days WHERE date=NEW.day) THEN RAISE(ABORT,'day rule mismatch') END;
END;
CREATE TRIGGER results_no_update BEFORE UPDATE ON day_results BEGIN SELECT RAISE(ABORT,'create a new result revision'); END;
CREATE TRIGGER results_no_delete BEFORE DELETE ON day_results BEGIN SELECT RAISE(ABORT,'result history is immutable'); END;
CREATE TABLE goal_definitions(
 id TEXT PRIMARY KEY, title TEXT NOT NULL CHECK(length(trim(title))>0),
 kind TEXT NOT NULL CHECK(kind IN ('check','quantity','duration','composite')),
 unit TEXT, target REAL CHECK(target>0), required INTEGER NOT NULL CHECK(required IN (0,1)),
 config_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(config_json)),
 version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))
) STRICT;
CREATE TABLE goals(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date), task_id TEXT UNIQUE REFERENCES tasks(id),
 definition_id TEXT REFERENCES goal_definitions(id),
 kind TEXT NOT NULL CHECK(kind IN ('check','quantity','duration','composite')),
 target_count REAL CHECK(target_count>0), target_seconds INTEGER CHECK(target_seconds>0),
 load_json TEXT NOT NULL CHECK(json_valid(load_json))
) STRICT;
INSERT INTO goals(id,day,task_id,kind,target_count,target_seconds,load_json)
 SELECT id,day,task_id,CASE WHEN target_seconds IS NOT NULL THEN 'duration' ELSE 'composite' END,target_count,target_seconds,
 json_set(load_json,'$.legacy_kind',kind) FROM physical_goals;
CREATE TABLE goal_entries(
 id TEXT PRIMARY KEY, goal_id TEXT NOT NULL REFERENCES goals(id), slot INTEGER NOT NULL CHECK(slot>=0),
 amount REAL CHECK(amount>=0), seconds INTEGER CHECK(seconds>=0), at INTEGER NOT NULL,
 source TEXT NOT NULL CHECK(source IN ('user','timer','system')), session_id TEXT REFERENCES time_sessions(id),
 UNIQUE(goal_id,slot)
) STRICT;
INSERT INTO goal_entries(id,goal_id,slot,amount,seconds,at,source) SELECT * FROM physical_entries;
DROP TABLE physical_entries;
DROP TABLE physical_goals;
CREATE TABLE subtasks(
 id TEXT PRIMARY KEY, task_id TEXT REFERENCES tasks(id), template_task_id TEXT REFERENCES template_tasks(id),
 title TEXT NOT NULL CHECK(length(trim(title))>0), position INTEGER NOT NULL DEFAULT 0,
 completed INTEGER NOT NULL DEFAULT 0 CHECK(completed IN (0,1)), amount REAL CHECK(amount>=0),
 CHECK((task_id IS NOT NULL)+(template_task_id IS NOT NULL)=1)
) STRICT;
CREATE TABLE reminders(
 id TEXT PRIMARY KEY, task_id TEXT REFERENCES tasks(id), template_task_id TEXT REFERENCES template_tasks(id),
 offset_minutes INTEGER NOT NULL, repeat_minutes INTEGER CHECK(repeat_minutes>0),
 enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
 CHECK((task_id IS NOT NULL)+(template_task_id IS NOT NULL)=1)
) STRICT;
CREATE TABLE learning_directions(id TEXT PRIMARY KEY,title TEXT NOT NULL,description TEXT NOT NULL DEFAULT '',archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))) STRICT;
ALTER TABLE time_sessions ADD COLUMN direction_id TEXT REFERENCES learning_directions(id);
CREATE VIEW discipline_live AS
SELECT d.date AS day, count(t.id) AS accountable,
 coalesce(sum(t.status='done'),0) AS on_time, coalesce(sum(t.status='late'),0) AS late,
 CASE WHEN count(t.id)=0 THEN NULL ELSE
 sum(CASE t.status WHEN 'done' THEN r.on_time WHEN 'late' THEN r.late WHEN 'missed' THEN r.missed ELSE 0 END)/count(t.id) END AS score
FROM days d JOIN discipline_rules r ON r.id=d.rule_id
LEFT JOIN tasks t ON t.day=d.date AND t.required=1 AND t.status!='excused'
GROUP BY d.date;
INSERT INTO settings VALUES('onboarding.completed','false');
UPDATE settings SET value_json='2' WHERE key='data.format';
INSERT INTO schema_migrations(version) VALUES(2);
PRAGMA user_version=2;

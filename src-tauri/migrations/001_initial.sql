-- Caller owns BEGIN IMMEDIATE / COMMIT. Never run on an unversioned existing schema.
CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE template_versions(
 id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('weekday','weekend')),
 version INTEGER NOT NULL CHECK(version>0), created_at TEXT NOT NULL,
 UNIQUE(kind,version)
) STRICT;
CREATE TABLE template_tasks(
 id TEXT PRIMARY KEY, template_id TEXT NOT NULL REFERENCES template_versions(id),
 title TEXT NOT NULL CHECK(length(trim(title))>0), category TEXT NOT NULL,
 required INTEGER NOT NULL CHECK(required IN (0,1)),
 start_min INTEGER NOT NULL CHECK(start_min BETWEEN 0 AND 1439),
 end_min INTEGER NOT NULL CHECK(end_min BETWEEN 0 AND 1440),
 point_event INTEGER NOT NULL DEFAULT 0 CHECK(point_event IN (0,1)),
 sleep INTEGER NOT NULL DEFAULT 0 CHECK(sleep IN (0,1))
) STRICT;
CREATE TABLE days(
 date TEXT PRIMARY KEY CHECK(length(date)=10 AND date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
 template_id TEXT NOT NULL REFERENCES template_versions(id), timezone TEXT NOT NULL,
 state TEXT NOT NULL DEFAULT 'open' CHECK(state IN ('open','closed')),
 notes TEXT NOT NULL DEFAULT '', closed_at TEXT, revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
 CHECK((state='open' AND closed_at IS NULL) OR (state='closed' AND closed_at IS NOT NULL))
) STRICT;
CREATE TABLE tasks(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date), template_task_id TEXT REFERENCES template_tasks(id),
 title TEXT NOT NULL CHECK(length(trim(title))>0), category TEXT NOT NULL,
 required INTEGER NOT NULL CHECK(required IN (0,1)),
 planned_start INTEGER NOT NULL, planned_end INTEGER NOT NULL CHECK(planned_end>=planned_start),
 deadline INTEGER NOT NULL, point_event INTEGER NOT NULL CHECK(point_event IN (0,1)),
 actual_start INTEGER, actual_end INTEGER,
 actual_seconds INTEGER CHECK(actual_seconds>=0), marked_at INTEGER,
 source TEXT CHECK(source IN ('user','timer','system')),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','active','done','late','rescheduled','missed','excused')),
 reason TEXT, comment TEXT NOT NULL DEFAULT '', revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
 CHECK(actual_end IS NULL OR (actual_start IS NOT NULL AND actual_end>=actual_start)),
 CHECK((actual_start IS NULL AND actual_end IS NULL AND actual_seconds IS NULL) OR source IS NOT NULL),
 CHECK(status NOT IN ('done','late') OR marked_at IS NOT NULL),
 CHECK(NOT (status='missed' AND required=1) OR length(trim(coalesce(reason,'')))>0),
 CHECK(status!='excused' OR length(trim(coalesce(reason,'')))>0)
) STRICT;
CREATE INDEX tasks_day ON tasks(day,status);
CREATE INDEX tasks_deadline ON tasks(deadline) WHERE status IN ('pending','active','rescheduled');
CREATE TABLE task_moves(
 id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id), moved_at INTEGER NOT NULL,
 old_start INTEGER NOT NULL, old_end INTEGER NOT NULL, new_start INTEGER NOT NULL,
 new_end INTEGER NOT NULL CHECK(new_end>=new_start), reason TEXT NOT NULL
) STRICT;
CREATE TABLE audit_log(
 id INTEGER PRIMARY KEY, entity TEXT NOT NULL, entity_id TEXT NOT NULL,
 operation TEXT NOT NULL, at INTEGER NOT NULL, reason TEXT NOT NULL,
 before_json TEXT CHECK(before_json IS NULL OR json_valid(before_json)),
 after_json TEXT CHECK(after_json IS NULL OR json_valid(after_json))
) STRICT;
CREATE INDEX audit_entity ON audit_log(entity,entity_id,id);
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit_log BEGIN SELECT RAISE(ABORT,'audit is append-only'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit_log BEGIN SELECT RAISE(ABORT,'audit is append-only'); END;
CREATE TRIGGER templates_no_update BEFORE UPDATE ON template_versions BEGIN SELECT RAISE(ABORT,'create a new template version'); END;
CREATE TRIGGER template_tasks_no_update BEFORE UPDATE ON template_tasks BEGIN SELECT RAISE(ABORT,'create a new template version'); END;
CREATE TRIGGER templates_no_delete BEFORE DELETE ON template_versions BEGIN SELECT RAISE(ABORT,'template history is immutable'); END;
CREATE TRIGGER template_tasks_no_delete BEFORE DELETE ON template_tasks BEGIN SELECT RAISE(ABORT,'template history is immutable'); END;
CREATE TABLE day_results(
 day TEXT NOT NULL REFERENCES days(date), revision INTEGER NOT NULL,
 at INTEGER NOT NULL, accountable INTEGER NOT NULL CHECK(accountable>=0),
 on_time INTEGER NOT NULL CHECK(on_time>=0), late INTEGER NOT NULL CHECK(late>=0),
 excused INTEGER NOT NULL CHECK(excused>=0), score REAL,
 PRIMARY KEY(day,revision), CHECK(on_time+late<=accountable),
 CHECK((accountable=0 AND score IS NULL) OR (accountable>0 AND score IS NOT NULL AND abs(score-100.0*(on_time+0.8*late)/accountable)<0.000001))
) STRICT;
CREATE TABLE physical_goals(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date), task_id TEXT UNIQUE REFERENCES tasks(id),
 kind TEXT NOT NULL,
 target_count INTEGER CHECK(target_count>0), target_seconds INTEGER CHECK(target_seconds>0),
 load_json TEXT NOT NULL CHECK(json_valid(load_json)), UNIQUE(day,kind)
) STRICT;
CREATE TABLE physical_entries(
 id TEXT PRIMARY KEY, goal_id TEXT NOT NULL REFERENCES physical_goals(id),
 slot INTEGER NOT NULL CHECK(slot>=0), reps INTEGER CHECK(reps>=0),
 seconds INTEGER CHECK(seconds>=0), at INTEGER NOT NULL, source TEXT NOT NULL CHECK(source IN ('user','timer','system')),
 UNIQUE(goal_id,slot)
) STRICT;
CREATE TABLE time_sessions(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date), task_id TEXT REFERENCES tasks(id),
 kind TEXT NOT NULL CHECK(kind IN ('learning','reading','walking','computer','idle','game','app')),
 started_at INTEGER NOT NULL, ended_at INTEGER CHECK(ended_at>=started_at),
 source TEXT NOT NULL CHECK(source IN ('user','timer','system')),
 topic TEXT, notes TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX sessions_day ON time_sessions(day,kind,started_at);
CREATE TABLE session_segments(
 id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES time_sessions(id),
 started_at INTEGER NOT NULL, ended_at INTEGER CHECK(ended_at>=started_at)
) STRICT;
CREATE UNIQUE INDEX one_live_segment ON session_segments(session_id) WHERE ended_at IS NULL;
CREATE TABLE books(
 id TEXT PRIMARY KEY, title TEXT NOT NULL, author TEXT,
 pages INTEGER CHECK(pages>0), current_page INTEGER CHECK(current_page>=0),
 status TEXT NOT NULL DEFAULT 'planned' CHECK(status IN ('planned','reading','finished','paused')),
 CHECK(pages IS NULL OR current_page IS NULL OR current_page<=pages)
) STRICT;
CREATE TABLE reading_entries(
 id TEXT PRIMARY KEY, book_id TEXT NOT NULL REFERENCES books(id), session_id TEXT REFERENCES time_sessions(id),
 day TEXT NOT NULL REFERENCES days(date), page_from INTEGER CHECK(page_from>=0), page_to INTEGER CHECK(page_to>=page_from),
 seconds INTEGER CHECK(seconds>=0), source TEXT NOT NULL CHECK(source IN ('user','timer'))
) STRICT;
CREATE TABLE marathons(
 id TEXT PRIMARY KEY, title TEXT NOT NULL, starts_on TEXT NOT NULL, ends_on TEXT NOT NULL CHECK(ends_on>=starts_on),
 target REAL NOT NULL CHECK(target BETWEEN 0 AND 100)
) STRICT;
CREATE TABLE achievements(id TEXT PRIMARY KEY, marathon_id TEXT REFERENCES marathons(id), day TEXT REFERENCES days(date), kind TEXT NOT NULL, earned_at INTEGER NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY, value_json TEXT NOT NULL CHECK(json_valid(value_json))) STRICT;
CREATE TABLE notification_deliveries(
 event_key TEXT PRIMARY KEY, due_at INTEGER NOT NULL, delivered_at INTEGER,
 snoozed_until INTEGER, status TEXT NOT NULL CHECK(status IN ('pending','sent','expired','cancelled'))
) STRICT;
CREATE TABLE activity_samples(
 id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL CHECK(ended_at>started_at),
 app_name TEXT, idle INTEGER NOT NULL CHECK(idle IN (0,1))
) STRICT;
CREATE INDEX activity_time ON activity_samples(started_at);
CREATE VIEW discipline_live AS
SELECT day, count(*) AS accountable,
 sum(status='done') AS on_time, sum(status='late') AS late,
 100.0*(sum(status='done')+0.8*sum(status='late'))/count(*) AS score
FROM tasks WHERE required=1 AND status!='excused' GROUP BY day;
-- Historical schema only. No personal seeds are embedded in public sources.
INSERT INTO settings VALUES('monitoring.enabled','false'),('data.format','1');
INSERT INTO schema_migrations(version) VALUES(1);
PRAGMA user_version=1;

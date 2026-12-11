ALTER TABLE marathons ADD COLUMN description TEXT NOT NULL DEFAULT '';
ALTER TABLE marathons ADD COLUMN state TEXT NOT NULL DEFAULT 'draft'
 CHECK(state IN ('draft','active','completed','ended_early','cancelled'));
ALTER TABLE marathons ADD COLUMN launched_at INTEGER;
ALTER TABLE marathons ADD COLUMN finished_at INTEGER;
ALTER TABLE marathons ADD COLUMN counted_until TEXT;
ALTER TABLE marathons ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0);
CREATE INDEX marathons_calendar ON marathons(state,starts_on,ends_on);
CREATE TABLE marathon_objectives(
 id TEXT PRIMARY KEY, marathon_id TEXT NOT NULL REFERENCES marathons(id),
 title TEXT NOT NULL, metric TEXT NOT NULL
   CHECK(metric IN ('manual','goal_count','goal_seconds','habit_days','learning_seconds','reading_seconds')),
 goal_id TEXT REFERENCES goal_definitions(id),
 target REAL NOT NULL CHECK(target>0), upper_target REAL CHECK(upper_target>=target), unit TEXT NOT NULL,
 position INTEGER NOT NULL,
 CHECK((metric IN ('goal_count','goal_seconds','habit_days'))=(goal_id IS NOT NULL))
) STRICT;
CREATE INDEX marathon_objectives_by_plan ON marathon_objectives(marathon_id,position);
CREATE TABLE marathon_values(
 objective_id TEXT NOT NULL REFERENCES marathon_objectives(id),
 date TEXT NOT NULL, amount REAL NOT NULL CHECK(amount>=0), recorded_at INTEGER NOT NULL,
 PRIMARY KEY(objective_id,date)
) STRICT;
ALTER TABLE achievements ADD COLUMN valid INTEGER NOT NULL DEFAULT 1 CHECK(valid IN (0,1));
CREATE INDEX goals_definition_days ON goals(definition_id,day);
CREATE INDEX reading_entries_day ON reading_entries(day,session_id);
CREATE INDEX session_segments_history ON session_segments(session_id,started_at,ended_at);
CREATE INDEX marathon_objectives_goal ON marathon_objectives(goal_id) WHERE goal_id IS NOT NULL;
CREATE VIEW finalized_days AS
 SELECT d.date,r.score,r.target_score,r.accountable,r.on_time,r.late,r.missed_count,r.excused
 FROM days d LEFT JOIN day_results r ON r.day=d.date
   AND r.revision=(SELECT max(x.revision) FROM day_results x WHERE x.day=d.date)
 WHERE d.state='closed';
INSERT INTO schema_migrations(version) VALUES(6);
UPDATE settings SET value_json='6' WHERE key='data.format';
PRAGMA user_version=6;

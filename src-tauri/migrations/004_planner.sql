CREATE TABLE planner_schedules(
 id TEXT PRIMARY KEY, version_id TEXT NOT NULL UNIQUE REFERENCES template_versions(id),
 archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))
) STRICT;
INSERT INTO planner_schedules(id,version_id)
 SELECT id,id FROM template_versions AS v
 WHERE version=(SELECT max(version) FROM template_versions WHERE kind=v.kind);

CREATE TABLE planner_weekdays(
 weekday INTEGER PRIMARY KEY CHECK(weekday BETWEEN 1 AND 7),
 schedule_id TEXT NOT NULL REFERENCES planner_schedules(id)
) STRICT;
WITH weekdays(day) AS (VALUES(1),(2),(3),(4),(5),(6),(7))
INSERT INTO planner_weekdays
 SELECT day,(SELECT s.id FROM planner_schedules s
 JOIN template_versions v ON v.id=s.version_id
 WHERE EXISTS(SELECT 1 FROM template_tasks t WHERE t.template_id=v.id AND t.weekdays & (1 << (day-1)) <> 0)
 ORDER BY v.created_at,v.id LIMIT 1)
 FROM weekdays WHERE EXISTS(SELECT 1 FROM planner_schedules s JOIN template_tasks t ON t.template_id=s.version_id
 WHERE t.weekdays & (1 << (day-1)) <> 0);

CREATE TABLE planner_task_heads(
 id TEXT PRIMARY KEY, schedule_id TEXT NOT NULL REFERENCES planner_schedules(id),
 task_version TEXT NOT NULL UNIQUE REFERENCES template_tasks(id), position INTEGER NOT NULL,
 category TEXT REFERENCES categories(id)
) STRICT;
CREATE INDEX planner_tasks_by_schedule ON planner_task_heads(schedule_id,position,id);
INSERT INTO planner_task_heads
 SELECT t.id,s.id,t.id,t.position,t.category FROM planner_schedules s JOIN template_tasks t ON t.template_id=s.version_id;
ALTER TABLE template_tasks ADD COLUMN color TEXT;
ALTER TABLE template_tasks ADD COLUMN icon TEXT;
ALTER TABLE template_tasks ADD COLUMN comment TEXT NOT NULL DEFAULT '';
ALTER TABLE template_tasks ADD COLUMN fold TEXT NOT NULL DEFAULT 'reject' CHECK(fold IN ('reject','earlier','later'));
ALTER TABLE categories ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1));
ALTER TABLE tasks ADD COLUMN color TEXT;
ALTER TABLE tasks ADD COLUMN icon TEXT;
ALTER TABLE tasks ADD COLUMN category_name TEXT;
UPDATE tasks SET
 category_name=(SELECT name FROM categories WHERE id=tasks.category),
 color=(SELECT color FROM categories WHERE id=tasks.category),
 icon=(SELECT icon FROM categories WHERE id=tasks.category)
 WHERE category IS NOT NULL;
CREATE INDEX template_tasks_once_on ON template_tasks(once_on) WHERE once_on IS NOT NULL;
CREATE INDEX goal_by_day ON goals(day);
CREATE INDEX subtasks_by_template ON subtasks(template_task_id,position);
CREATE INDEX subtasks_by_task ON subtasks(task_id,position);
CREATE INDEX reminders_by_template ON reminders(template_task_id,offset_minutes);
CREATE INDEX reminders_by_task ON reminders(task_id,offset_minutes);
CREATE TABLE planner_task_moves(
 id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id), moved_at INTEGER NOT NULL,
 old_start INTEGER, old_end INTEGER, new_start INTEGER NOT NULL,
 new_end INTEGER NOT NULL CHECK(new_end>=new_start),
 reason TEXT NOT NULL,
 CHECK((old_start IS NULL AND old_end IS NULL) OR (old_start IS NOT NULL AND old_end IS NOT NULL))
) STRICT;
INSERT INTO planner_task_moves SELECT * FROM task_moves;
DROP TABLE task_moves;
ALTER TABLE planner_task_moves RENAME TO task_moves;
CREATE INDEX task_moves_by_task ON task_moves(task_id,moved_at);
CREATE INDEX task_active_interval ON tasks(planned_start,planned_end) WHERE status IN ('pending','active','rescheduled');
INSERT INTO schema_migrations(version) VALUES(4);
UPDATE settings SET value_json='4' WHERE key='data.format';
PRAGMA user_version=4;

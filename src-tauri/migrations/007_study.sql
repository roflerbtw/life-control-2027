ALTER TABLE learning_directions ADD COLUMN color TEXT NOT NULL DEFAULT '#8962DC';
ALTER TABLE learning_directions ADD COLUMN icon TEXT NOT NULL DEFAULT 'book';
ALTER TABLE learning_directions ADD COLUMN starts_on TEXT;
ALTER TABLE learning_directions ADD COLUMN target_seconds INTEGER CHECK(target_seconds>0);
ALTER TABLE learning_directions ADD COLUMN topics TEXT NOT NULL DEFAULT '';
ALTER TABLE learning_directions ADD COLUMN notes TEXT NOT NULL DEFAULT '';
ALTER TABLE learning_directions ADD COLUMN status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','paused','finished'));
ALTER TABLE books ADD COLUMN genre TEXT NOT NULL DEFAULT '';
ALTER TABLE books ADD COLUMN description TEXT NOT NULL DEFAULT '';
ALTER TABLE books ADD COLUMN rating INTEGER CHECK(rating BETWEEN 1 AND 5);
ALTER TABLE books ADD COLUMN notes TEXT NOT NULL DEFAULT '';
ALTER TABLE books ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1));

CREATE TABLE study_book_covers(
 book_id TEXT PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
 mime TEXT NOT NULL CHECK(mime IN ('image/png','image/jpeg','image/webp')),
 data BLOB NOT NULL CHECK(length(data) BETWEEN 1 AND 524288)
) STRICT;
CREATE TABLE study_readings(
 id TEXT PRIMARY KEY,
 book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
 is_current INTEGER NOT NULL DEFAULT 1 CHECK(is_current IN (0,1)),
 starts_on TEXT,
 finished_on TEXT,
 baseline_page INTEGER CHECK(baseline_page>=0),
 CHECK(finished_on IS NULL OR starts_on IS NULL OR finished_on>=starts_on)
) STRICT;
CREATE UNIQUE INDEX study_current_reading ON study_readings(book_id) WHERE is_current=1;
CREATE INDEX study_finished_readings ON study_readings(finished_on) WHERE finished_on IS NOT NULL;
INSERT INTO study_readings(id,book_id,baseline_page)
 SELECT 'first-reading:'||id,id,current_page FROM books;
ALTER TABLE reading_entries ADD COLUMN run_id TEXT REFERENCES study_readings(id);
UPDATE reading_entries SET run_id='first-reading:'||book_id;
CREATE INDEX study_reading_progress ON reading_entries(run_id,day,session_id);
CREATE INDEX study_reading_book_pages ON reading_entries(book_id,page_to);
CREATE INDEX study_reading_sessions ON reading_entries(session_id) WHERE session_id IS NOT NULL;

CREATE TABLE study_sessions(
 session_id TEXT PRIMARY KEY REFERENCES time_sessions(id) ON DELETE CASCADE,
 timezone TEXT NOT NULL,
 planned_seconds INTEGER CHECK(planned_seconds>0),
 run_id TEXT REFERENCES study_readings(id),
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0)
) STRICT;
CREATE TABLE study_session_days(
 session_id TEXT NOT NULL REFERENCES study_sessions(session_id) ON DELETE CASCADE,
 day TEXT NOT NULL,
 seconds INTEGER NOT NULL CHECK(seconds>=0),
 PRIMARY KEY(session_id,day)
) STRICT, WITHOUT ROWID;
CREATE INDEX study_time_by_day ON study_session_days(day,session_id);
CREATE INDEX study_sessions_by_task ON time_sessions(task_id) WHERE task_id IS NOT NULL;
CREATE INDEX study_sessions_by_direction ON time_sessions(direction_id) WHERE direction_id IS NOT NULL;
CREATE INDEX study_segment_interval ON session_segments(started_at,ended_at) WHERE ended_at IS NOT NULL;
CREATE INDEX study_continuous_interval ON time_sessions(started_at,ended_at)
 WHERE kind IN ('reading','learning') AND ended_at IS NOT NULL;
CREATE TABLE study_session_edits(
 session_id TEXT NOT NULL REFERENCES study_sessions(session_id),
 revision INTEGER NOT NULL,
 at INTEGER NOT NULL,
 reason TEXT NOT NULL CHECK(length(trim(reason))>0),
 previous_json TEXT NOT NULL CHECK(json_valid(previous_json)),
 PRIMARY KEY(session_id,revision)
) STRICT, WITHOUT ROWID;
CREATE TABLE study_timer(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1),
 data TEXT NOT NULL CHECK(json_valid(data))
) STRICT;
CREATE TABLE study_task_links(
 template_id TEXT REFERENCES planner_task_heads(id) ON DELETE CASCADE,
 task_id TEXT REFERENCES tasks(id) ON DELETE CASCADE,
 direction_id TEXT REFERENCES learning_directions(id),
 book_id TEXT REFERENCES books(id),
 CHECK((template_id IS NULL)<>(task_id IS NULL)),
 CHECK((direction_id IS NULL)<>(book_id IS NULL) OR
   (task_id IS NOT NULL AND direction_id IS NULL AND book_id IS NULL))
) STRICT;
CREATE UNIQUE INDEX study_task_link_instance ON study_task_links(task_id);
CREATE UNIQUE INDEX study_task_link_template ON study_task_links(template_id);
ALTER TABLE tasks ADD COLUMN study_template_head TEXT;
UPDATE tasks SET study_template_head=(SELECT id FROM planner_task_heads WHERE task_version=tasks.template_task_id)
 WHERE template_task_id IS NOT NULL;
INSERT INTO schema_migrations(version) VALUES(7);
PRAGMA user_version=7;

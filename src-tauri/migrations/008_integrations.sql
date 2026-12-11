CREATE TABLE personal_reminders(
 id TEXT PRIMARY KEY,
 title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 120),
 date TEXT NOT NULL,
 minute INTEGER NOT NULL CHECK(minute BETWEEN 0 AND 1439),
 weekdays INTEGER NOT NULL CHECK(weekdays BETWEEN 0 AND 127),
 important INTEGER NOT NULL CHECK(important IN (0,1)),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;

CREATE TABLE reminder_events(
 event_key TEXT PRIMARY KEY,
 token TEXT NOT NULL UNIQUE,
 kind TEXT NOT NULL,
 title TEXT NOT NULL,
 body TEXT NOT NULL,
 task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
 due_at INTEGER NOT NULL,
 important INTEGER NOT NULL CHECK(important IN (0,1)),
 state TEXT NOT NULL CHECK(state IN ('queued','claimed','sent','suppressed','expired','failed')),
 action TEXT CHECK(action IN ('open','snooze','done'))
) STRICT;
CREATE INDEX reminder_queue ON reminder_events(due_at) WHERE state='queued';
CREATE INDEX reminder_retention ON reminder_events(due_at);

INSERT INTO schema_migrations(version) VALUES(8);
PRAGMA user_version=8;

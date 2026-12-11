CREATE TABLE activity_intervals(
 start_ms INTEGER PRIMARY KEY,
 end_ms INTEGER NOT NULL CHECK(end_ms > start_ms),
 state TEXT NOT NULL CHECK(state IN ('active','idle')),
 executable TEXT,
 category TEXT,
 role TEXT CHECK(role IN ('work','game','other')),
 CHECK(
   (executable IS NULL AND category IS NULL AND role IS NULL)
   OR (state='active' AND executable IS NOT NULL AND category IS NOT NULL AND role IS NOT NULL)
 )
) STRICT;

CREATE INDEX activity_interval_end ON activity_intervals(end_ms);
INSERT INTO schema_migrations(version) VALUES(9);
PRAGMA user_version=9;

CREATE TABLE sleep_entries(
 id TEXT PRIMARY KEY, day TEXT NOT NULL REFERENCES days(date),
 planned_bed INTEGER NOT NULL, planned_wake INTEGER NOT NULL CHECK(planned_wake>=planned_bed),
 actual_bed INTEGER, actual_wake INTEGER,
 source TEXT CHECK(source IN ('user','system','timer')),
 CHECK(actual_wake IS NULL OR actual_bed IS NULL OR actual_wake>=actual_bed),
 CHECK((actual_bed IS NULL AND actual_wake IS NULL) OR source IS NOT NULL)
) STRICT;
CREATE INDEX sleep_day ON sleep_entries(day);
CREATE VIEW sleep_facts AS SELECT *,
 CASE WHEN actual_bed IS NOT NULL AND actual_wake IS NOT NULL THEN actual_wake-actual_bed ELSE NULL END actual_seconds
 FROM sleep_entries;
INSERT INTO schema_migrations(version) VALUES(3);
UPDATE settings SET value_json='3' WHERE key='data.format';
PRAGMA user_version=3;

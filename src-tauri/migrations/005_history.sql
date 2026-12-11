ALTER TABLE tasks ADD COLUMN actual_end_only INTEGER
 CHECK(actual_end_only IS NULL OR (actual_start IS NULL AND actual_end IS NULL AND source IS NOT NULL));
ALTER TABLE tasks ADD COLUMN event_at INTEGER;
ALTER TABLE day_results ADD COLUMN target_score REAL CHECK(target_score BETWEEN 0 AND 100);
ALTER TABLE audit_log ADD COLUMN history_day TEXT REFERENCES days(date);
CREATE INDEX history_audit_day ON audit_log(history_day,id DESC) WHERE history_day IS NOT NULL;
CREATE INDEX history_audit_entity ON audit_log(entity,entity_id,id DESC);
INSERT INTO schema_migrations(version) VALUES(5);
UPDATE settings SET value_json='5' WHERE key='data.format';
PRAGMA user_version=5;

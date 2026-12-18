-- Results and schedule advancement are committed together. A crashed worker's
-- uncompleted slot becomes eligible again after its lease expires.
CREATE TABLE scheduled_test_claims (
    plan_id TEXT PRIMARY KEY NOT NULL REFERENCES scheduled_test_plans(id) ON DELETE CASCADE,
    token TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE TRIGGER scheduled_test_edit_releases_claim AFTER UPDATE ON scheduled_test_plans
BEGIN
    DELETE FROM scheduled_test_claims WHERE plan_id = NEW.id;
END;

-- Store only display replacements when the source dimensions need masking.
ALTER TABLE legacy_usage_history ADD COLUMN ops_request_label TEXT;
ALTER TABLE legacy_usage_history ADD COLUMN ops_model_label TEXT;
CREATE TABLE ops_usage_drilldown_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL, records INTEGER NOT NULL CHECK(records>=0)
) STRICT;
ALTER TABLE ops_archived_error_details ADD COLUMN duration_ms INTEGER;
ALTER TABLE ops_archived_error_details ADD COLUMN source_account_platform TEXT;
ALTER TABLE ops_error_detail_manifest ADD COLUMN drilldown_captured INTEGER NOT NULL DEFAULT 0
    CHECK(drilldown_captured IN (0,1));

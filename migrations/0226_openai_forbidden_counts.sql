-- The three-hour window starts at the first structured 403. Older accounts start empty.
CREATE TABLE openai_forbidden_counts (
    account_id TEXT PRIMARY KEY REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    credential_tag BLOB NOT NULL CHECK(length(credential_tag)=32),
    hits INTEGER NOT NULL CHECK(hits>0),
    expires_at INTEGER NOT NULL
) STRICT;

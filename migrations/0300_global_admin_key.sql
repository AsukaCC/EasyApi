-- Preserve captured absence after deletion. The original key is never stored here.
CREATE TABLE global_admin_key (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    digest BLOB CHECK(digest IS NULL OR length(digest)=32),
    mask_envelope BLOB,
    CHECK((digest IS NULL)=(mask_envelope IS NULL))
) STRICT;

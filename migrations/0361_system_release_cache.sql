-- A short-lived release lookup can be shared by processes serving the same installation.
CREATE TABLE system_release_cache (
    repository TEXT PRIMARY KEY,
    requested_us INTEGER NOT NULL,
    fetched_us INTEGER NOT NULL,
    tag_name TEXT NOT NULL,
    release_info TEXT NOT NULL CHECK(json_valid(release_info))
) STRICT;

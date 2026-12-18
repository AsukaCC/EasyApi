-- A reset or rollover deletes the old window together with its reservations.
CREATE TABLE web_search_reservations (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL REFERENCES web_search_quota(kind) ON DELETE CASCADE,
    deadline_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX web_search_reservations_window ON web_search_reservations(kind,deadline_ms);
CREATE TABLE web_search_proxy_cooldowns (
    proxy_id TEXT PRIMARY KEY,
    until_ms INTEGER NOT NULL
) STRICT;
ALTER TABLE message_calls ADD COLUMN web_search_emulated INTEGER NOT NULL DEFAULT 0
    CHECK(web_search_emulated IN (0,1) AND (web_search_emulated=0 OR
      (state IN ('metered','settled') AND haiku_cache_version=1 AND haiku_text_quote IS NOT NULL
       AND input_tokens=0 AND output_tokens=0 AND haiku_read=0 AND haiku_create=0)));

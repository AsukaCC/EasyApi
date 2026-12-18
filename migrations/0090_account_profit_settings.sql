-- PostgreSQL NUMERIC(20,10) exceeds signed 64-bit units at its upper bound.
CREATE TABLE account_profit_settings (
    account_id TEXT PRIMARY KEY NOT NULL,
    cost_e10 TEXT NOT NULL CHECK (
        length(cost_e10) BETWEEN 1 AND 20 AND cost_e10 NOT GLOB '*[^0-9]*'
        AND (cost_e10 = '0' OR substr(cost_e10,1,1) <> '0')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

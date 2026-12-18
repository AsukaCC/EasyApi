-- Existing candidates may know the creation time without having captured updated_at.
ALTER TABLE legacy_account_kinds ADD COLUMN updated_us INTEGER;

-- Creation is immutable. An existing binding may have been edited since import,
-- so retain its local updated_at. Split seconds and microseconds before formatting.
WITH stamps AS (
    SELECT account_id,
        strftime('%Y-%m-%dT%H:%M:%S', created_us / 1000000 - (created_us % 1000000 < 0), 'unixepoch')
        || printf('.%06dZ', (created_us % 1000000 + 1000000) % 1000000) AS stamp
    FROM bound_account_creation_times
)
UPDATE upstream_account_data AS d SET created_at=s.stamp
FROM stamps AS s WHERE d.account_id=s.account_id AND d.created_at<>s.stamp;

-- Operational account reads use this view. Backups and ledger lookups use the base table.
CREATE VIEW managed_upstream_accounts AS
SELECT * FROM upstream_accounts
WHERE platform IN ('openai', 'antigravity', 'deepseek', 'typesafe');

-- Preserve all providers in the source tables for backup and reconciliation.
DROP VIEW managed_upstream_accounts;
CREATE VIEW managed_upstream_accounts AS
SELECT * FROM upstream_accounts WHERE platform = 'openai';

CREATE VIEW managed_groups AS
SELECT * FROM groups WHERE platform IN ('openai', 'composite');

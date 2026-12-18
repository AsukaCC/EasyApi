-- Retain legacy groups, routes and key bindings for backup and reconciliation.
DROP VIEW managed_groups;
CREATE VIEW managed_groups AS SELECT * FROM groups WHERE platform = 'openai';

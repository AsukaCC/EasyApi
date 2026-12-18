-- Membership, proxy, concurrency and the global/Spark windows belong to the routed account.
-- Only the parent's credential health gates the use of its OAuth material.
CREATE VIEW openai_shadow_credentials AS
SELECT shadow.id AS account_id, parent.id AS owner_id, pd.credential_tag AS owner_tag
FROM upstream_accounts AS shadow
JOIN upstream_accounts AS parent ON parent.id = shadow.parent_account_id
JOIN upstream_account_data AS pd ON pd.account_id = parent.id
WHERE shadow.platform = 'openai' AND shadow.account_type = 'oauth' AND shadow.deleted_at IS NULL
  AND parent.platform = 'openai' AND parent.account_type = 'oauth'
  AND parent.parent_account_id IS NULL AND parent.deleted_at IS NULL
  AND pd.status = 'active' AND coalesce(pd.temp_unschedulable_until, 0) <= unixepoch()
  AND (NOT pd.auto_pause OR pd.expires_at IS NULL OR pd.expires_at > unixepoch());

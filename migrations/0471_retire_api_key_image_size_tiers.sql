INSERT OR IGNORE INTO account_extra_cleanup(account_id)
SELECT d.account_id
FROM upstream_account_data d
JOIN upstream_accounts a ON a.id = d.account_id
WHERE a.platform = 'openai' AND a.account_type = 'apikey';

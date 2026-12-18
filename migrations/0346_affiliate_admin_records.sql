CREATE INDEX affiliate_transfer_time ON user_affiliate_ledger(created_us DESC, id)
    WHERE action = 'transfer';
CREATE INDEX affiliate_accrual_source_recipient ON user_affiliate_ledger(source_user_id, user_id)
    WHERE action = 'accrue';

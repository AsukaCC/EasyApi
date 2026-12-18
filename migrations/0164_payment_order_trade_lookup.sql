CREATE INDEX payment_order_trade_lookup ON payment_history_records(trade_no)
WHERE kind='order' AND deleted_us IS NULL;

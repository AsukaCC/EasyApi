-- Indexed admin read model, not a queue of payment commands. Parent is the original
-- user UUID for an order and the original order UUID for an audit event.
CREATE TABLE payment_history_records (
    kind TEXT NOT NULL CHECK(kind IN ('order','audit')), id TEXT NOT NULL, parent TEXT NOT NULL,
    created_us INTEGER NOT NULL, deleted_us INTEGER, status TEXT NOT NULL, order_type TEXT NOT NULL,
    payment_type TEXT NOT NULL, email TEXT NOT NULL, name TEXT NOT NULL, trade_no TEXT NOT NULL,
    envelope BLOB NOT NULL, PRIMARY KEY(kind,id)
) STRICT;
CREATE INDEX payment_history_owner ON payment_history_records(kind,parent,created_us DESC,id DESC);
CREATE INDEX payment_history_time ON payment_history_records(created_us DESC,id DESC) WHERE kind='order' AND deleted_us IS NULL;
CREATE INDEX payment_history_status ON payment_history_records(status,created_us DESC,id DESC) WHERE kind='order' AND deleted_us IS NULL;
CREATE TABLE legacy_payment_order_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL, orders INTEGER NOT NULL,
    archived_orders INTEGER NOT NULL, audit_logs INTEGER NOT NULL, unlinked_audit_logs INTEGER NOT NULL
) STRICT;

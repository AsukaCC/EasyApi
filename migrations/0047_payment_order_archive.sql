-- One local event is both the soft delete and its audit receipt. Imported rows stay immutable.
CREATE TABLE payment_order_archives (
    id TEXT PRIMARY KEY NOT NULL,
    order_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    actor_id TEXT NOT NULL REFERENCES users(id),
    source_id TEXT NOT NULL,
    deleted_at TEXT NOT NULL,
    action TEXT GENERATED ALWAYS AS ('ORDER_ARCHIVED') VIRTUAL,
    operator TEXT GENERATED ALWAYS AS ('admin') VIRTUAL,
    detail TEXT GENERATED ALWAYS AS (json_object('deleted_at',deleted_at)) VIRTUAL,
    FOREIGN KEY(kind,order_id) REFERENCES payment_history_records(kind,id)
) STRICT;

CREATE VIEW visible_payment_orders AS
SELECT r.* FROM payment_history_records r WHERE r.kind='order' AND r.deleted_us IS NULL
AND NOT EXISTS(SELECT 1 FROM payment_order_archives a WHERE a.order_id=r.id);

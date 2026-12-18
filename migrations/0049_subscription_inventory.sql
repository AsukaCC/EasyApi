-- Offline opening inventory, not mutable live stock. No defaults for an older candidate.
CREATE TABLE legacy_plan_stock (
    id TEXT PRIMARY KEY NOT NULL,
    stock_quantity INTEGER CHECK (stock_quantity IS NULL OR stock_quantity >= 0),
    stock_frozen INTEGER NOT NULL CHECK (stock_frozen >= 0 AND (stock_quantity IS NULL OR stock_quantity >= stock_frozen))
) STRICT;
CREATE TABLE legacy_order_inventory (
    id TEXT PRIMARY KEY NOT NULL, kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    plan_id TEXT, inventory_status TEXT NOT NULL CHECK(inventory_status IN ('NONE','RESERVED','CONSUMED','RELEASED')),
    reserved_us INTEGER, consumed_us INTEGER, released_us INTEGER,
    FOREIGN KEY(kind,id) REFERENCES payment_history_records(kind,id)
) STRICT;
-- Keep missing plan references as evidence. A hard-deleted plan cannot be reconstructed from an order.
CREATE INDEX legacy_stock_reservations ON legacy_order_inventory(plan_id) WHERE inventory_status='RESERVED';
CREATE TABLE legacy_stock_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1) REFERENCES legacy_payment_order_manifest(singleton),
    source_id TEXT NOT NULL, plans INTEGER NOT NULL, orders INTEGER NOT NULL,
    reserved INTEGER NOT NULL, orphan_reservations INTEGER NOT NULL, plans_with_difference INTEGER NOT NULL
) STRICT;

-- Create a mutable catalog while retaining the opening inventory for reconciliation.
CREATE TABLE managed_payment_plans (
    id TEXT PRIMARY KEY NOT NULL,
    group_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    price TEXT NOT NULL,
    original_price TEXT,
    currency TEXT NOT NULL DEFAULT '',
    validity_days INTEGER NOT NULL DEFAULT 30,
    validity_unit TEXT NOT NULL DEFAULT 'day',
    reset_card_count INTEGER NOT NULL DEFAULT 0 CHECK(reset_card_count>=0),
    reset_card_validity_days INTEGER NOT NULL DEFAULT 30 CHECK(reset_card_validity_days>0),
    features TEXT NOT NULL DEFAULT '',
    product_name TEXT NOT NULL DEFAULT '',
    for_sale INTEGER NOT NULL DEFAULT 1 CHECK(for_sale IN (0,1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL,
    stock_quantity INTEGER CHECK(stock_quantity IS NULL OR stock_quantity >= 0)
) STRICT;

CREATE INDEX managed_payment_plans_order ON managed_payment_plans(sort_order,id);

INSERT INTO managed_payment_plans SELECT p.*,s.stock_quantity
FROM payment_plan_details p JOIN legacy_plan_stock s USING(id);

CREATE TRIGGER initialize_imported_payment_plan AFTER INSERT ON payment_plan_details
BEGIN
    INSERT INTO managed_payment_plans SELECT p.*,s.stock_quantity
    FROM payment_plan_details p JOIN legacy_plan_stock s USING(id) WHERE p.id=NEW.id;
END;

CREATE VIEW admin_payment_plan_catalog AS
SELECT p.*,coalesce(s.stock_frozen,0) AS stock_frozen,g.platform AS group_platform,
    g.name AS group_name,g.rate_units,g.config
FROM managed_payment_plans p LEFT JOIN current_plan_stock s USING(id)
LEFT JOIN groups g ON g.id=p.group_id AND g.deleted_at IS NULL;

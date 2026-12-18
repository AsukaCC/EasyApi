CREATE TABLE payment_plan_details (
    id TEXT PRIMARY KEY NOT NULL REFERENCES legacy_plan_stock(id),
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
    updated_us INTEGER NOT NULL
) STRICT;

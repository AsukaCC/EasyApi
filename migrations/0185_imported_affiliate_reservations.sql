ALTER TABLE affiliate_refund_reservations ADD COLUMN imported INTEGER NOT NULL DEFAULT 0 CHECK(imported IN (0,1));

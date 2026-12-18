ALTER TABLE panel_settings ADD COLUMN support_tickets_enabled INTEGER NOT NULL DEFAULT 0 CHECK(support_tickets_enabled IN (0,1));
ALTER TABLE panel_settings ADD COLUMN support_tickets_user_visible INTEGER NOT NULL DEFAULT 0 CHECK(support_tickets_user_visible IN (0,1));
ALTER TABLE panel_settings ADD COLUMN support_ticket_account_enabled INTEGER NOT NULL DEFAULT 1 CHECK(support_ticket_account_enabled IN (0,1));
ALTER TABLE panel_settings ADD COLUMN support_ticket_refund_enabled INTEGER NOT NULL DEFAULT 1 CHECK(support_ticket_refund_enabled IN (0,1));

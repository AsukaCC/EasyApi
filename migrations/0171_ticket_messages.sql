CREATE TABLE support_ticket_messages(
    id TEXT PRIMARY KEY,
    ticket_id TEXT NOT NULL REFERENCES support_tickets(id) ON DELETE CASCADE,
    document TEXT NOT NULL CHECK(json_valid(document) AND document->>'id'=id AND document->>'ticket_id'=ticket_id),
    created_us INTEGER NOT NULL
) STRICT;
CREATE INDEX ticket_message_time ON support_ticket_messages(ticket_id,created_us,id);
CREATE TABLE ticket_refund_details(
    ticket_id TEXT PRIMARY KEY REFERENCES support_tickets(id) ON DELETE CASCADE,
    document TEXT NOT NULL CHECK(json_valid(document))
) STRICT;
ALTER TABLE support_ticket_import ADD COLUMN messages INTEGER CHECK(messages>=0);
ALTER TABLE support_ticket_import ADD COLUMN refunds INTEGER CHECK(refunds>=0);

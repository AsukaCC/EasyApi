CREATE TABLE support_tickets (
    id TEXT PRIMARY KEY,
    document TEXT NOT NULL CHECK(json_valid(document) AND document->>'id'=id),
    user_id TEXT GENERATED ALWAYS AS (document->>'user_id') STORED NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    category TEXT GENERATED ALWAYS AS (document->>'category') STORED NOT NULL CHECK(category IN ('ACCOUNT','REFUND')),
    status TEXT GENERATED ALWAYS AS (document->>'status') STORED NOT NULL CHECK(status IN ('PENDING_USER','PENDING_ADMIN','IN_PROGRESS','CANCELLED','CLOSED','RESOLVED')),
    order_id TEXT GENERATED ALWAYS AS (document->>'order_id') STORED,
    updated_us INTEGER NOT NULL,
    user_activity_us INTEGER,
    admin_activity_us INTEGER
) STRICT;
CREATE INDEX support_ticket_owner_time ON support_tickets(user_id,updated_us DESC,id);
CREATE INDEX support_ticket_time ON support_tickets(updated_us DESC,id);
CREATE UNIQUE INDEX support_ticket_active_refund ON support_tickets(order_id) WHERE category='REFUND' AND status IN ('PENDING_USER','PENDING_ADMIN','IN_PROGRESS');
CREATE TABLE support_ticket_reads(
    id TEXT PRIMARY KEY,
    ticket_id TEXT NOT NULL REFERENCES support_tickets(id) ON DELETE CASCADE,
    reader_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    read_us INTEGER NOT NULL,
    UNIQUE(ticket_id,reader_id)
) STRICT;
CREATE TABLE support_ticket_import(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    tickets INTEGER NOT NULL,
    reads INTEGER NOT NULL
) STRICT;

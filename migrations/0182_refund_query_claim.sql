ALTER TABLE ticket_payment_refunds ADD COLUMN query_in_flight INTEGER NOT NULL DEFAULT 0
    CHECK(query_in_flight IN (0,1));
-- An 0181 pending row may have a worker using its original lease.
UPDATE ticket_payment_refunds SET query_in_flight=1 WHERE status IN ('SUBMITTING','PENDING');

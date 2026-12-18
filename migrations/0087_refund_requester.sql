-- Historical attribution survives removal of the requester in the source.
ALTER TABLE legacy_payment_refunds ADD COLUMN requested_by TEXT;

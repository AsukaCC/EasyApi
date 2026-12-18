-- Give existing receipts an independent public UUID, without changing their
-- accounting, idempotency identity or timestamps. New receipts supply a UUID.
ALTER TABLE wallet_usage_debits ADD COLUMN public_id TEXT NOT NULL DEFAULT '';
UPDATE wallet_usage_debits SET public_id=lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-'||substr('89ab',1+(random() & 3),1)||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6)));
CREATE UNIQUE INDEX wallet_usage_public_id ON wallet_usage_debits(public_id);
CREATE TRIGGER require_wallet_usage_public_id BEFORE INSERT ON wallet_usage_debits WHEN length(NEW.public_id)<>36 BEGIN SELECT RAISE(ABORT,'missing wallet entry ID'); END;
CREATE TRIGGER keep_wallet_usage_public_id BEFORE UPDATE OF public_id ON wallet_usage_debits WHEN OLD.public_id<>NEW.public_id BEGIN SELECT RAISE(ABORT,'immutable wallet entry ID'); END;
DROP INDEX wallet_usage_by_owner;
CREATE INDEX wallet_usage_by_owner ON wallet_usage_debits(user_id,created_at_us DESC,public_id DESC);

-- The historical admin view, not a replayable wallet journal.
CREATE TABLE legacy_wallet_history (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    action TEXT NOT NULL, amount TEXT NOT NULL, source_id TEXT NOT NULL, notes TEXT NOT NULL,
    created_at_us INTEGER NOT NULL
) STRICT;
CREATE INDEX legacy_wallet_history_owner ON legacy_wallet_history(user_id,created_at_us DESC,id DESC);
CREATE TABLE legacy_wallet_history_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), amount_sum TEXT NOT NULL
) STRICT;

-- Only the timestamp needed for range selection is indexed. Financial details
-- remain in the authenticated order envelope, including after order archival.
CREATE TABLE payment_report_dates (
    order_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL DEFAULT 'order' CHECK (kind='order'),
    ready INTEGER NOT NULL DEFAULT 0 CHECK (ready IN (0,1)),
    paid_us INTEGER,
    FOREIGN KEY (kind,order_id) REFERENCES payment_history_records(kind,id) ON DELETE CASCADE
) STRICT;
INSERT INTO payment_report_dates(order_id)
SELECT id FROM payment_history_records WHERE kind='order' AND order_type='balance';
CREATE INDEX payment_report_backfill ON payment_report_dates(order_id) WHERE ready=0;
CREATE INDEX payment_report_paid ON payment_report_dates(paid_us,order_id) WHERE paid_us IS NOT NULL;
CREATE INDEX payment_report_pending ON payment_history_records(id)
WHERE kind='order' AND order_type='balance' AND status='PENDING';
CREATE TRIGGER payment_report_order_insert AFTER INSERT ON payment_history_records
WHEN NEW.kind='order' AND NEW.order_type='balance'
BEGIN INSERT INTO payment_report_dates(order_id) VALUES(NEW.id); END;
CREATE TRIGGER payment_report_order_update AFTER UPDATE OF envelope ON payment_history_records
WHEN NEW.kind='order' AND NEW.order_type='balance'
BEGIN UPDATE payment_report_dates SET ready=0,paid_us=NULL WHERE order_id=NEW.id; END;

use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const TICKETS:&str="SELECT id,user_id,category,status,origin,title,api_key_id,nullif(api_key_name_snapshot,'') api_key_name_snapshot,group_id,
    nullif(group_name_snapshot,'') group_name_snapshot,order_id,refund_id,refund_decision,approved_principal_amount,reviewer_id,reviewed_at,
    nullif(reopen_count,0) reopen_count,resolved_at,closed_at,last_user_activity_at,last_admin_activity_at,created_at,updated_at FROM public.support_tickets";
const READS: &str = "SELECT id,ticket_id,reader_id,read_at FROM public.support_ticket_reads";
const MESSAGES:&str="SELECT id,ticket_id,author_id,author_role,kind,nullif(body,'') body,nullif(event_type,'') event_type,
    event_data::text event_data,created_at FROM public.support_ticket_messages";
const REFUNDS:&str="SELECT r.id,t.id AS linked_ticket,r.user_id=t.user_id AS owner_matches,r.order_id,r.ticket_id,r.source,r.status,
    r.currency,r.requested_principal_amount,r.principal_amount,r.fee_amount,r.refund_fee_rate,r.refund_fee_amount,r.gateway_amount,
    r.base_points,r.bonus_points,r.bonus_expired_offset,r.affiliate_rebate_points,r.provider_refund_id,r.reason,
    nullif(r.error_code,'') error_code,nullif(r.error_message,'') error_message,r.submitted_at,r.settled_at,r.created_at
    FROM public.support_tickets t JOIN public.payment_refunds r ON r.id=t.refund_id";

fn text<'a>(doc: &'a Value, key: &str) -> Result<&'a str> {
    doc[key].as_str().context("missing ticket field")
}
fn time(doc: &Value, key: &str) -> Result<Option<i64>> {
    doc[key]
        .as_str()
        .map(|v| chrono::DateTime::parse_from_rfc3339(v).map(|t| t.timestamp_micros()))
        .transpose()
        .context("invalid ticket timestamp")
}

impl Stage {
    pub(super) async fn collect_ticket_history(&mut self, pg: &mut PgConnection) -> Result<()> {
        for (table, select) in [
            ("support_tickets", TICKETS),
            ("support_ticket_reads", READS),
            ("support_ticket_messages", MESSAGES),
            ("ticket_refund_details", REFUNDS),
            (
                "refund_recovery_records",
                "SELECT id,order_id,user_id,idempotency_key,request_fingerprint,provider_request_id,provider_refund_id,reason,error_code,error_message FROM public.payment_refunds",
            ),
        ] {
            let sql = format!(
                "SELECT CASE WHEN octet_length(doc)<=$1 THEN doc END FROM (SELECT jsonb_strip_nulls(to_jsonb(t))::text doc FROM ({select}) t ORDER BY id) records"
            );
            let mut rows = sqlx::query_scalar::<_, Option<String>>(&sql)
                .bind(MAX_ROW as i64)
                .fetch(&mut *pg);
            let mut count = 0_i64;
            while let Some(raw) = rows.try_next().await? {
                self.write_frame(
                    table,
                    raw.context("ticket record exceeds migration bound")?
                        .as_bytes(),
                )?;
                count += 1;
            }
            self.write_frame(table, b"\0")?;
            self.write_frame(table, &count.to_be_bytes())?;
        }
        Ok(())
    }

    pub(super) async fn install_ticket_history(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let mut tickets = 0_i64;
        loop {
            let frame = self.read_frame("support_tickets")?;
            if frame.as_slice() == b"\0" {
                break;
            }
            let raw = std::str::from_utf8(&frame)?;
            let doc: Value = serde_json::from_str(raw)?;
            let input = (
                time(&doc, "updated_at")?.context("missing ticket update time")?,
                time(&doc, "last_user_activity_at")?,
                time(&doc, "last_admin_activity_at")?,
            );
            let saved:(String,i64,Option<i64>,Option<i64>)=sqlx::query_as("INSERT INTO support_tickets(id,document,updated_us,user_activity_us,admin_activity_us) VALUES(?,?,?,?,?) RETURNING document,updated_us,user_activity_us,admin_activity_us")
                .bind(text(&doc,"id")?).bind(raw).bind(input.0).bind(input.1).bind(input.2).fetch_one(&mut *tx).await?;
            ensure!(
                saved.0 == raw && (saved.1, saved.2, saved.3) == input,
                "ticket readback mismatch"
            );
            tickets += 1;
        }
        let expected =
            i64::from_be_bytes(self.read_frame("support_tickets")?.as_slice().try_into()?);
        ensure!(tickets == expected, "source ticket count mismatch");
        let mut reads = 0_i64;
        loop {
            let frame = self.read_frame("support_ticket_reads")?;
            if frame.as_slice() == b"\0" {
                break;
            }
            let doc: Value = serde_json::from_slice(&frame)?;
            let id = text(&doc, "id")?;
            let ticket = text(&doc, "ticket_id")?;
            let reader = text(&doc, "reader_id")?;
            let us = time(&doc, "read_at")?.context("missing read time")?;
            let saved:(String,String,String,i64)=sqlx::query_as("INSERT INTO support_ticket_reads(id,ticket_id,reader_id,read_us) VALUES(?,?,?,?) RETURNING id,ticket_id,reader_id,read_us")
                .bind(id).bind(ticket).bind(reader).bind(us).fetch_one(&mut *tx).await?;
            ensure!(
                (
                    saved.0.as_str(),
                    saved.1.as_str(),
                    saved.2.as_str(),
                    saved.3
                ) == (id, ticket, reader, us),
                "ticket read marker mismatch"
            );
            reads += 1;
        }
        let expected = i64::from_be_bytes(
            self.read_frame("support_ticket_reads")?
                .as_slice()
                .try_into()?,
        );
        ensure!(reads == expected, "source ticket read count mismatch");
        let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM support_tickets),(SELECT count(*) FROM support_ticket_reads)").fetch_one(&mut *tx).await?;
        ensure!(counts == (tickets, reads), "ticket import count mismatch");
        let messages = self.install_ticket_details(&mut tx, true).await?;
        let refunds = self.install_ticket_details(&mut tx, false).await?;
        self.install_refund_recovery(&mut tx, store).await?;
        sqlx::query("INSERT INTO support_ticket_import(singleton,source_id,tickets,reads,messages,refunds) VALUES(1,?,?,?,?,?)")
            .bind(&self.source)
            .bind(tickets)
            .bind(reads)
            .bind(messages)
            .bind(refunds)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }

    async fn install_refund_recovery(
        &mut self,
        db: &mut sqlx::SqliteConnection,
        store: &easyapi::Store,
    ) -> Result<()> {
        let table = "refund_recovery_records";
        let mut installed = 0i64;
        loop {
            let frame = self.read_frame(table)?;
            if frame.as_slice() == b"\0" {
                break;
            }
            let doc = serde_json::from_slice(&frame)?;
            store.import_refund_recovery_record(db, &doc).await?;
            installed += 1;
        }
        let source = i64::from_be_bytes(self.read_frame(table)?.as_slice().try_into()?);
        let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_payment_refunds),(SELECT count(*) FROM refund_recovery_records)").fetch_one(db).await?;
        ensure!(
            installed == source && counts == (source, source),
            "refund recovery record count mismatch"
        );
        Ok(())
    }

    async fn install_ticket_details(
        &mut self,
        db: &mut sqlx::SqliteConnection,
        messages: bool,
    ) -> Result<i64> {
        let table = if messages {
            "support_ticket_messages"
        } else {
            "ticket_refund_details"
        };
        let mut installed = 0_i64;
        loop {
            let frame = self.read_frame(table)?;
            if frame.as_slice() == b"\0" {
                break;
            }
            let mut doc: Value = serde_json::from_slice(&frame)?;
            if messages {
                let raw = std::str::from_utf8(&frame)?;
                let created = time(&doc, "created_at")?.context("missing ticket message time")?;
                let saved:(String,i64)=sqlx::query_as("INSERT INTO support_ticket_messages(id,ticket_id,document,created_us) VALUES(?,?,?,?) RETURNING document,created_us")
                    .bind(text(&doc,"id")?).bind(text(&doc,"ticket_id")?).bind(raw).bind(created).fetch_one(&mut *db).await?;
                ensure!(
                    saved.0 == raw && saved.1 == created,
                    "ticket message readback mismatch"
                );
            } else {
                let ticket = text(&doc, "linked_ticket")?.to_owned();
                let fields = doc.as_object_mut().context("invalid ticket refund")?;
                ensure!(
                    fields.remove("owner_matches") == Some(Value::Bool(true)),
                    "ticket refund owner mismatch"
                );
                fields.remove("linked_ticket");
                let order = text(&doc, "order_id")?;
                let linked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM support_tickets t JOIN legacy_payment_refunds r ON r.id=t.document->>'refund_id' AND r.user_id=t.user_id WHERE t.id=? AND r.id=? AND r.order_id=? AND (t.order_id IS NULL OR t.order_id=r.order_id))")
                    .bind(&ticket).bind(text(&doc,"id")?).bind(order).fetch_one(&mut *db).await?;
                ensure!(linked, "ticket refund accounting link mismatch");
                let raw = doc.to_string();
                let saved:String=sqlx::query_scalar("INSERT INTO ticket_refund_details(ticket_id,document) VALUES(?,?) RETURNING document")
                    .bind(ticket).bind(&raw).fetch_one(&mut *db).await?;
                ensure!(raw == saved, "ticket refund readback mismatch");
            }
            installed += 1;
        }
        let expected = i64::from_be_bytes(self.read_frame(table)?.as_slice().try_into()?);
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(db)
            .await?;
        ensure!(
            installed == expected && installed == total,
            "ticket detail count mismatch"
        );
        Ok(installed)
    }
}

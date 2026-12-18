use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Datelike};
use serde_json::Value;
use sqlx::PgConnection;

const TIME: &str = "timestamp with time zone";
const SNAPSHOT_FIELDS: &[&str] = &[
    "provider_instance_id",
    "provider_key",
    "payment_mode",
    "merchant_app_id",
    "merchant_id",
    "currency",
];
pub(super) struct Layout {
    pub table: &'static str,
    pub kind: &'static str,
    fields: &'static [(&'static str, &'static str)],
}
pub(super) const TABLES: [Layout; 2] = [
    Layout {
        table: "payment_orders",
        kind: "order",
        fields: &[
            (
                "uuid",
                "id user_id ?plan_id ?subscription_group_id ?provider_instance_id ?refund_requested_by ?bonus_grant_id ?wallet_hold_id",
            ),
            (
                "numeric(20,8)",
                "amount wallet_amount wallet_bonus_amount wallet_recharge_amount base_points bonus_points credited_points affiliate_rebate_points reversed_base_points reversed_bonus_points reversed_affiliate_points",
            ),
            (
                "numeric(20,2)",
                "pay_amount gateway_base_amount principal_amount fee_amount refund_amount refunded_principal_amount refunded_fee_amount refunded_gateway_amount",
            ),
            ("numeric(10,4)", "fee_rate"),
            (
                "text",
                "?user_notes ?pay_url ?qr_code ?qr_code_img ?refund_reason ?refund_request_reason ?failed_reason ?src_url",
            ),
            ("character varying(255)", "user_email src_host"),
            ("character varying(100)", "user_name"),
            ("character varying(50)", "client_ip"),
            ("character varying(64)", "recharge_code out_trade_no"),
            ("character varying(30)", "payment_type status ?provider_key"),
            ("character varying(128)", "payment_trade_no"),
            ("character varying(20)", "order_type"),
            ("character varying(16)", "inventory_status"),
            ("character varying(3)", "currency"),
            ("boolean", "wallet_only force_refund"),
            ("jsonb", "?bonus_tier_snapshot ?provider_snapshot"),
            (
                "integer",
                "?subscription_days subscription_reset_card_count subscription_reset_card_validity_days",
            ),
            (
                TIME,
                "created_at updated_at expires_at ?deleted_at ?bonus_expires_at ?refund_deadline ?refund_at ?refund_requested_at ?paid_at ?completed_at ?failed_at",
            ),
        ],
    },
    Layout {
        table: "payment_audit_logs",
        kind: "audit",
        fields: &[
            ("uuid", "id order_id"),
            ("character varying(50)", "action"),
            ("text", "detail"),
            ("character varying(100)", "operator"),
            (TIME, "created_at"),
        ],
    },
];

impl Layout {
    fn columns(&self) -> impl Iterator<Item = (&'static str, &'static str, bool)> {
        self.fields.iter().flat_map(|&(ty, names)| {
            names
                .split_ascii_whitespace()
                .map(move |name| (ty, name.trim_start_matches('?'), !name.starts_with('?')))
        })
    }
    pub async fn select(&self, pg: &mut PgConnection) -> Result<String> {
        let actual:Vec<(String,String,bool)>=sqlx::query_as("SELECT a.attname::text,pg_catalog.format_type(a.atttypid,a.atttypmod),a.attnotnull FROM pg_catalog.pg_attribute a WHERE a.attrelid=to_regclass('public.' || $1) AND a.attnum>0 AND NOT a.attisdropped").bind(self.table).fetch_all(pg).await?;
        let mut columns = vec![];
        for (ty, n, required) in self.columns() {
            ensure!(
                actual
                    .iter()
                    .any(|(name, t, r)| name == n && t == ty && *r == required),
                "unsupported {} schema at {}",
                self.table,
                n
            );
            columns.push(if n == "provider_snapshot" {
                // Keep unrecognized provider configuration outside the migration frame.
                let fields = SNAPSHOT_FIELDS.iter().map(|k| format!("'{k}', CASE WHEN jsonb_typeof(provider_snapshot->'{k}')='string' THEN provider_snapshot->'{k}' END")).collect::<Vec<_>>().join(",");
                format!("jsonb_strip_nulls(jsonb_build_object({fields})) AS snapshot_identity, COALESCE(provider_snapshot IN ('{{}}'::jsonb,'null'::jsonb), true) AS empty_provider_snapshot")
            } else if ty == TIME {
                format!("(extract(epoch FROM {n})*1000000)::bigint AS {n}")
            } else {
                n.to_owned()
            });
        }
        if self.kind == "order" {
            // Preserve the voucher identity even if it is later removed from
            // the live catalog. A used recharge voucher suppresses wallet credit.
            columns.push("CASE WHEN order_type='balance' AND recharge_code<>'' THEN
                (SELECT json_build_object('id',c.id,'status',c.status,'owner_matches',c.used_by=payment_orders.user_id)
                 FROM public.redeem_codes c WHERE c.code=payment_orders.recharge_code) END AS source_recharge_voucher".into());
        }
        Ok(format!(
            "SELECT row_to_json(r)::text FROM (SELECT {} FROM public.{}) r",
            columns.join(","),
            self.table
        ))
    }
    pub fn project(&self, mut row: Value, source: &str) -> Result<(Value, i64, Option<i64>)> {
        let created = row["created_at"]
            .as_i64()
            .context("invalid payment creation time")?;
        let deleted = row["deleted_at"].as_i64();
        let data = row.as_object_mut().context("invalid payment row")?;
        ensure!(
            data.len() == self.columns().count() + 2 * usize::from(self.kind == "order"),
            "unexpected payment projection field"
        );
        if self.kind == "order" {
            ensure!(
                data.get("snapshot_identity")
                    .and_then(Value::as_object)
                    .is_some_and(|s| s
                        .iter()
                        .all(|(k, v)| SNAPSHOT_FIELDS.contains(&k.as_str()) && v.is_string())),
                "invalid payment identity projection"
            );
        }
        for (ty, n, required) in self.columns().filter(|(_, n, _)| *n != "provider_snapshot") {
            let v = data.get_mut(n).context("incomplete payment record")?;
            if v.is_null() {
                ensure!(!required, "missing required payment field");
                continue;
            }
            if ty == TIME {
                let d =
                    DateTime::from_timestamp_micros(v.as_i64().context("invalid payment time")?)
                        .context("invalid payment time")?;
                ensure!(
                    (0..=9999).contains(&d.year()),
                    "payment time outside RFC3339"
                );
                let mut stamp = d.format("%Y-%m-%dT%H:%M:%S").to_string();
                if d.timestamp_subsec_micros() != 0 {
                    stamp.push_str(
                        format!(".{:06}", d.timestamp_subsec_micros()).trim_end_matches('0'),
                    );
                }
                stamp.push('Z');
                *v = stamp.into();
            } else if ty.starts_with("numeric") {
                ensure!(v.is_number(), "non-finite payment amount");
            }
        }
        data.remove("deleted_at");
        if self.kind == "order" {
            let inventory = data
                .remove("inventory_status")
                .context("missing inventory status")?;
            ensure!(
                matches!(
                    inventory.as_str(),
                    Some("NONE" | "RESERVED" | "CONSUMED" | "RELEASED")
                ),
                "unknown inventory status"
            );
            let hold = data
                .remove("wallet_hold_id")
                .context("missing wallet hold projection")?;
            ensure!(
                hold.is_null()
                    || hold
                        .as_str()
                        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()),
                "invalid wallet hold UUID"
            );
            let snapshot = data
                .remove("snapshot_identity")
                .context("missing payment identity")?;
            let source_currency = data["currency"].clone();
            let currency = if data["order_type"] == "balance" {
                [data.get("currency"), snapshot.get("currency")]
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_ascii_uppercase())
                    .find(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
                    .unwrap_or_else(|| "CNY".into())
            } else {
                String::new()
            };
            data.insert("currency".into(), currency.into());
            let empty_snapshot = data
                .remove("empty_provider_snapshot")
                .and_then(|v| v.as_bool())
                .context("missing provider snapshot provenance")?;
            ensure!(
                !empty_snapshot || snapshot.as_object().is_some_and(|s| s.is_empty()),
                "inconsistent provider snapshot provenance"
            );
            data.insert("__archive_v1".into(),serde_json::json!({"source":source,"inventory_status":inventory,"wallet_hold_id":hold,"provider_snapshot":snapshot,"empty_provider_snapshot":empty_snapshot}));
            let voucher = data
                .remove("source_recharge_voucher")
                .context("missing recharge voucher projection")?;
            if data["order_type"] == "balance" {
                data["__archive_v1"]["source_recharge_voucher"] = voucher;
            }
            if data["order_type"] == "subscription" {
                data["__archive_v1"]["source_currency"] = source_currency;
            }
            if data["order_type"] != "subscription" {
                data.remove("subscription_reset_card_count");
                data.remove("subscription_reset_card_validity_days");
            }
            if data["force_refund"] == false {
                data.remove("force_refund");
            }
            if !data["bonus_tier_snapshot"].is_null()
                && data["bonus_tier_snapshot"]
                    .as_object()
                    .context("invalid payment bonus snapshot")?
                    .is_empty()
            {
                data.remove("bonus_tier_snapshot");
            }
        }
        data.retain(|k, v| {
            !(v.is_null()
                || v == ""
                    && matches!(
                        k.as_str(),
                        "user_email"
                            | "user_name"
                            | "recharge_code"
                            | "payment_trade_no"
                            | "client_ip"
                            | "src_host"
                            | "action"
                            | "detail"
                            | "operator"
                    ))
        });
        Ok((row, created, deleted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw_order() -> Value {
        let mut row = json!({});
        for (ty, n, required) in TABLES[0].columns() {
            if n == "provider_snapshot" {
                row["snapshot_identity"] = json!({});
                row["empty_provider_snapshot"] = false.into();
            } else {
                row[n] = if !required {
                    Value::Null
                } else if ty == TIME || ty == "integer" || ty.starts_with("numeric") {
                    json!(0)
                } else if ty == "boolean" {
                    false.into()
                } else {
                    "".into()
                };
            }
        }
        row["order_type"] = "balance".into();
        row["source_recharge_voucher"] = Value::Null;
        row["inventory_status"] = "NONE".into();
        row
    }
    fn project(row: &Value) -> Result<Value> {
        Ok(TABLES[0].project(row.clone(), "fixture")?.0)
    }
    #[test]
    fn payment_history_currency_and_nullable_fields_match_original_dto() {
        let mut row = raw_order();
        row["user_notes"] = "".into();
        row["snapshot_identity"] = json!({"currency":" eur ","provider_instance_id":"fixture-instance","merchant_id":"merchant"});
        for (stored, expected) in [("usd", "USD"), ("x?z", "EUR"), ("", "EUR")] {
            row["currency"] = stored.into();
            let dto = project(&row).unwrap();
            assert_eq!(dto["currency"], expected);
            assert_eq!(dto["user_notes"], "");
            assert_eq!(
                dto["__archive_v1"]["provider_snapshot"],
                row["snapshot_identity"]
            );
            assert!(dto.get("user_name").is_none() && dto.get("snapshot_identity").is_none());
        }
        row["snapshot_identity"] = json!({});
        assert_eq!(project(&row).unwrap()["currency"], "CNY");
        row["order_type"] = "subscription".into();
        row["bonus_tier_snapshot"] = json!({});
        let dto = project(&row).unwrap();
        assert_eq!(dto["currency"], "");
        assert_eq!(dto["__archive_v1"]["source_currency"], "");
        row["currency"] = "USD".into();
        assert_eq!(
            project(&row).unwrap()["__archive_v1"]["source_currency"],
            "USD"
        );
        assert_eq!(dto["subscription_reset_card_count"], 0);
        assert!(dto.get("bonus_tier_snapshot").is_none());
    }
    #[test]
    fn payment_history_refuses_unexpected_or_unrepresentable_fields() {
        for (k, v) in [
            ("provider_snapshot", json!({})),
            ("amount", "NaN".into()),
            ("snapshot_identity", json!({"unexpected":"field"})),
            ("bonus_tier_snapshot", json!([])),
            ("expires_at", json!(null)),
            ("inventory_status", json!("unknown")),
            ("wallet_hold_id", json!("")),
        ] {
            let mut row = raw_order();
            row[k] = v;
            assert!(project(&row).is_err());
        }
    }
}

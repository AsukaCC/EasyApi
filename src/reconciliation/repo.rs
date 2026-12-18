use super::{Error, Filter};
use crate::wallet::Amount;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

#[derive(sqlx::FromRow)]
struct Receipt {
    id: String,
    state: String,
    user_id: String,
    key_id: String,
    account_id: String,
    created_us: i64,
    measured_us: Option<i64>,
    requested_model: Option<String>,
    estimate: String,
    actual_cost: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    event_cost: Option<String>,
    debit: Option<String>,
    subscription_id: Option<String>,
    subscription_charge: Option<String>,
    subscription_matches: bool,
    event_matches: bool,
    debit_owner_matches: bool,
}
impl Receipt {
    fn assessment(&self) -> &'static str {
        let artifacts =
            self.debit.is_some() || self.event_cost.is_some() || self.subscription_charge.is_some();
        let cost = self.actual_cost.as_deref().and_then(|raw| {
            if self.subscription_id.is_some() {
                crate::usage_cost_e10(raw).map(|units| units > 0)
            } else {
                Amount::canonical(raw)
                    .filter(|v| *v >= Amount::default())
                    .map(|v| v > Amount::default())
            }
        });
        match self.state.as_str() {
            "sending" if !artifacts => "unconfirmed",
            "metered" if !artifacts && cost.is_some() => "awaiting_settlement",
            "settled"
                if self.event_matches
                    && cost.is_some_and(|positive| {
                        if !positive {
                            self.debit.is_none() && self.subscription_charge.is_none()
                        } else if self.subscription_id.is_some() {
                            self.debit.is_none() && self.subscription_matches
                        } else {
                            self.subscription_charge.is_none()
                                && self.debit_owner_matches
                                && self.debit.as_deref().and_then(|d| d.strip_prefix('-'))
                                    == self.actual_cost.as_deref()
                        }
                    }) =>
            {
                "matched"
            }
            _ => "mismatch",
        }
    }
    fn public(&self) -> Result<Value, Error> {
        let time = |us| {
            chrono::DateTime::from_timestamp_micros(us)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
                .ok_or(Error::Storage)
        };
        Ok(json!({
            "request_id": self.id, "state": self.state, "assessment": self.assessment(),
            "created_at": time(self.created_us)?, "measured_at": self.measured_us.map(time).transpose()?,
            "user_id": self.user_id, "key_id": self.key_id, "account_id": self.account_id,
            "requested_model": self.requested_model, "estimate": self.estimate, "actual_cost": self.actual_cost,
            "input_tokens": self.input_tokens, "output_tokens": self.output_tokens,
            "event_cost": self.event_cost, "wallet_debit": self.debit, "subscription_id": self.subscription_id, "subscription_charge": self.subscription_charge
        }))
    }
}
pub(super) async fn page(db: &mut SqliteConnection, f: &Filter) -> Result<Value, Error> {
    if !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM installation WHERE singleton=1 AND native_dispatch=1)",
    )
    .fetch_one(&mut *db)
    .await?
    {
        return Err(Error::History);
    }
    let mut q = QueryBuilder::<Sqlite>::new(
        "SELECT m.id,m.state,m.user_id,m.key_id,m.account_id,m.created_us,m.measured_us,
                m.requested_model,m.estimate,m.actual_cost,m.input_tokens,m.output_tokens,
                e.actual_cost AS event_cost,w.amount AS debit,m.subscription_id,sc.actual_cost AS subscription_charge,
                coalesce(sc.subscription_id=m.subscription_id AND sc.actual_cost=m.actual_cost,0) AS subscription_matches,
                coalesce(e.actual_cost=m.actual_cost AND e.user_id=m.user_id AND e.at_us=m.measured_us,0) AS event_matches,
                coalesce(w.user_id=m.user_id,0) AS debit_owner_matches
         FROM message_calls m
         LEFT JOIN usage_cost_events e ON e.id=m.id
         LEFT JOIN wallet_usage_debits w ON w.key_id=m.key_id AND w.request_tag=m.request_tag
         LEFT JOIN subscription_usage_charges sc ON sc.receipt_id=m.id
         WHERE ",
    );
    if let Some(id) = &f.id {
        q.push("m.id=").push_bind(id);
    } else if f.state == "pending" {
        q.push("m.state<>'settled'");
    } else {
        q.push("m.state=").push_bind(&f.state);
    }
    if let Some((us, id)) = &f.before {
        q.push(" AND (m.created_us,m.id)<(")
            .push_bind(*us)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    let mut rows = q
        .push(" ORDER BY m.created_us DESC,m.id DESC LIMIT ")
        .push_bind(i64::from(f.limit) + 1)
        .build_query_as::<Receipt>()
        .fetch_all(db)
        .await?;
    let more = rows.len() > usize::from(f.limit);
    rows.truncate(usize::from(f.limit));
    let next = rows
        .last()
        .filter(|_| more)
        .map(|r| format!("{}:{}", r.created_us, r.id));
    Ok(
        json!({"items":rows.iter().map(Receipt::public).collect::<Result<Vec<_>,_>>()?,"next_cursor":next}),
    )
}

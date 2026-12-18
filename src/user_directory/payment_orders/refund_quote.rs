use super::{Error, Record, Result, Store, member, success};
use crate::{
    groups::{point_number, point_units},
    wallet::{Amount, Balances},
};
use axum::{
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde_json::{Number, Value, json};
mod amounts;

fn query_principal(raw: &str) -> Result<Number> {
    if let Ok(number) = raw.parse::<Number>() {
        return Ok(number);
    }
    let unsigned = raw.trim_start_matches(['+', '-']);
    if ["nan", "inf", "infinity"]
        .iter()
        .any(|s| unsigned.eq_ignore_ascii_case(s))
    {
        return Err(Error::Protected(
            "INVALID_AMOUNT",
            "principal_amount must be positive",
        ));
    }
    // Query parameters also accept decimal notation such as +001.20, .5 and 2.
    let input = raw.strip_prefix(['+', '-']).unwrap_or(raw);
    let end = input.find(['e', 'E']).unwrap_or(input.len());
    let (mantissa, exponent) = input.split_at(end);
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return Err(Error::Protected("", "Invalid principal_amount"));
    }
    let sign = if raw.starts_with('-') { "-" } else { "" };
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let fraction = if fraction.is_empty() { "0" } else { fraction };
    format!("{sign}{whole}.{fraction}{exponent}")
        .parse()
        .map_err(|_| Error::Protected("", "Invalid principal_amount"))
}

fn principal_cents(amount: &Number) -> Result<i128> {
    let cents = point_units(amount.as_str(), 2).map_err(|_| {
        Error::Protected(
            "INVALID_AMOUNT",
            "principal_amount allows at most 2 decimal places",
        )
    })?;
    if cents <= 0 {
        return Err(Error::Protected(
            "INVALID_AMOUNT",
            "principal_amount must be positive",
        ));
    }
    Ok(cents)
}

fn units(doc: &Value, key: &str, scale: u32) -> Result<i128> {
    match doc.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(n)) => {
            point_units(n.as_str(), scale).map_err(|_| Error::OrderUnavailable)
        }
        _ => Err(Error::OrderUnavailable),
    }
}

fn forbidden(reason: &'static str, msg: &'static str) -> Error {
    Error::OrderCreate(StatusCode::FORBIDDEN, reason, msg)
}

pub(in crate::user_directory) async fn get(
    State(store): State<Store>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = member::subject(&store, &mut tx, &headers).await?;
    let id = member::parse_id(&raw)?;
    let query = query.unwrap_or_default();
    let requested = form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "principal_amount")
        .map(|(_, v)| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let parsed = requested.as_deref().map(query_principal).transpose()?;
    let quote = calculate(&store, &mut tx, &id, &owner, parsed.as_ref()).await?;
    tx.commit().await?;
    Ok(success(quote))
}

pub(in crate::user_directory) async fn calculate(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    id: &str,
    owner: &str,
    requested: Option<&Number>,
) -> Result<Value> {
    super::available(db).await?;
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::OrderNotFound)?;
    let doc = row.open_internal(store)?;
    if doc["user_id"] != owner {
        return Err(forbidden("FORBIDDEN", "no permission"));
    }
    if doc["order_type"] != "balance" {
        return Err(Error::Protected(
            "INVALID_ORDER_TYPE",
            "only point recharge orders can be refunded",
        ));
    }
    if !matches!(
        doc["status"].as_str(),
        Some("COMPLETED" | "PARTIALLY_REFUNDED" | "REFUND_FAILED")
    ) {
        return Err(Error::Protected(
            "INVALID_STATUS",
            "order status does not allow a new refund",
        ));
    }
    let disabled = || {
        forbidden(
            "REFUND_DISABLED",
            if doc["wallet_only"] == true {
                "refund is not available for this payment provider"
            } else {
                "refund is not enabled for this payment provider"
            },
        )
    };
    let provider = super::provider_binding::refund(store, db, &doc)
        .await?
        .map_err(|_| disabled())?;
    if doc["wallet_only"] != true && !provider.enabled {
        return Err(disabled());
    }
    let snapshot = amounts::Totals::read(&doc)?;
    let config = super::super::balance_write::read_config(db).await?;
    let rate = units(&config, "refund_fee_rate", 2)?;
    let remaining = snapshot.remaining();
    let asked = requested
        .map(principal_cents)
        .transpose()?
        .unwrap_or(remaining)
        .min(remaining);
    if remaining <= 0 {
        return Err(Error::Protected(
            "ALREADY_REFUNDED",
            "order principal has already been fully refunded",
        ));
    }
    let balances = sqlx::query_as::<_, Balances>("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(owner)
        .fetch_one(&mut *db)
        .await?;
    let [base, bonus, _, _, _] = balances.amounts().ok_or(Error::Data)?;
    let max = snapshot.affordable((base.units() + bonus.units()).max(0), rate);
    let eligible = provider.allow_user
        && doc["completed_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_some_and(|t| t <= DateTime::<Utc>::from(std::time::SystemTime::now()));
    let mut quote = json!({"order_id":id,"currency":"CNY","requested_principal_amount":point_number(asked,2),"remaining_principal_amount":point_number(remaining,2),
        "max_refundable_principal_amount":point_number(max,2),"self_service_eligible":eligible,"requires_ticket":!eligible||max==0,
        "principal_amount":0,"fee_amount":0,"refund_fee_rate":0,"refund_fee_amount":0,"gateway_amount":0,"base_points":0,"bonus_points":0,"points_to_hold":0,"bonus_expired_offset":0,"affiliate_rebate_points":0});
    if max == 0 {
        quote["blocked_reason"] = "INSUFFICIENT_POINTS".into();
    } else {
        let actual = asked.min(max);
        let changes = snapshot.deltas(actual, rate).ok_or(Error::Protected(
            "INVALID_REFUND_STATE",
            "cumulative refund state exceeds the requested target",
        ))?;
        let ledger: Vec<String> = sqlx::query_scalar(
            "SELECT amount FROM user_affiliate_ledger WHERE source_order_id=? AND action='accrue'",
        )
        .bind(id)
        .fetch_all(&mut *db)
        .await?;
        let total = ledger
            .iter()
            .try_fold(0_i128, |n, s| n.checked_add(Amount::canonical(s)?.units()))
            .ok_or(Error::Data)?
            .max(units(&doc, "affiliate_rebate_points", 8)?);
        let affiliate =
            (snapshot.target(total, actual) - units(&doc, "reversed_affiliate_points", 8)?).max(0);
        for (key, value, scale) in [
            ("principal_amount", actual, 2),
            ("fee_amount", changes.fee, 2),
            ("refund_fee_amount", changes.charge, 2),
            ("gateway_amount", changes.gateway, 2),
            ("refund_fee_rate", rate, 2),
            ("base_points", changes.base, 8),
            ("bonus_points", changes.bonus, 8),
            ("points_to_hold", changes.base + changes.bonus, 8),
            ("affiliate_rebate_points", affiliate, 8),
        ] {
            quote[key] = point_number(value, scale).into();
        }
    }
    Ok(quote)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn principal_inputs_preserve_individual_cents() {
        for (raw, cents) in [
            ("90071992547409.93", 9007199254740993),
            ("+001.20", 120),
            (".5e1", 500),
            ("2.", 200),
        ] {
            assert_eq!(
                query_principal(raw).and_then(|n| principal_cents(&n)).ok(),
                Some(cents)
            );
        }
        for raw in ["90071992547409.931", "-1", "0", "NaN", "inf", "1x", "0.001"] {
            assert!(
                query_principal(raw)
                    .and_then(|n| principal_cents(&n))
                    .is_err()
            );
        }
    }
}

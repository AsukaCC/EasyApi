use super::{Error, Result, Store};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) fn imported_order(doc: &Value) -> bool {
    matches!(doc["order_type"].as_str(), Some("subscription" | "balance"))
        && doc["__archive_v1"]["source"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
}

fn field(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub(super) struct RefundProvider {
    pub id: String,
    pub key: String,
    pub enabled: bool,
    pub allow_user: bool,
}

// Refunds use an explicit instance, including disabled instances that processed
// historical payments. The directory supplies its type when the snapshot omits it.
pub(super) async fn refund(
    store: &Store,
    db: &mut SqliteConnection,
    doc: &Value,
) -> Result<std::result::Result<RefundProvider, &'static str>> {
    let snapshot = &doc["__archive_v1"]["provider_snapshot"];
    let column = field(&doc["provider_instance_id"]);
    let saved = field(&snapshot["provider_instance_id"]);
    let Some(id) = saved.or(column) else {
        return Ok(Err("refund provider instance is unavailable for order"));
    };
    if column.is_some_and(|column| !column.eq_ignore_ascii_case(id)) {
        return Ok(Err("order provider snapshot instance mismatch"));
    }
    let id = uuid::Uuid::parse_str(id).map_or_else(|_| id.to_owned(), |id| id.to_string());
    let Some(entry) =
        crate::user_directory::provider_directory::managed::refund_instance(store, db, &id).await?
    else {
        return Ok(Err("refund provider instance is missing"));
    };
    let key = field(&entry["provider_key"]).ok_or(Error::Data)?;
    if field(&snapshot["provider_key"]).is_some_and(|saved| !saved.eq_ignore_ascii_case(key)) {
        return Ok(Err("order provider snapshot key mismatch"));
    }
    Ok(Ok(RefundProvider {
        id,
        key: key.to_owned(),
        enabled: entry["refund_enabled"] == true,
        allow_user: entry["allow_user_refund"] == true,
    }))
}

// Keep the immutable order binding for a verified payment. Orders without
// either instance field require a unique match in the full historical catalog.
pub(super) async fn resolve(
    store: &Store,
    db: &mut SqliteConnection,
    doc: &Value,
) -> Result<Option<(String, String)>> {
    let archive = &doc["__archive_v1"];
    let snapshot = &archive["provider_snapshot"];
    let key = field(&doc["provider_key"]);
    let saved_key = field(&snapshot["provider_key"]);
    let id = field(&doc["provider_instance_id"]);
    let saved_id = field(&snapshot["provider_instance_id"]);
    if !imported_order(doc) {
        return Ok(key
            .zip(id)
            .filter(|_| key == saved_key && id == saved_id)
            .map(|(key, id)| (key.to_owned(), id.to_owned())));
    }
    if id.is_some() || saved_id.is_some() {
        // The provider instance defines the actual channel. A historical column
        // may name the customer-facing payment method. Check the stored snapshot
        // against the instance just as for a refund on the same order.
        return Ok(refund(store, db, doc)
            .await?
            .ok()
            .map(|binding| (binding.key, binding.id)));
    }
    if archive["empty_provider_snapshot"] != true
        || !snapshot.as_object().is_some_and(|s| s.is_empty())
    {
        return Ok(None);
    }
    let entries = crate::user_directory::provider_directory::all_entries(store, db).await?;
    let entry = unique_legacy_instance(
        &entries,
        key.unwrap_or(""),
        field(&doc["payment_type"]).unwrap_or(""),
    );
    Ok(entry.and_then(|e| {
        Some((
            field(&e["provider_key"])?.to_owned(),
            field(&e["id"])?.to_owned(),
        ))
    }))
}

// A migrated order can contain the merchant order number as a temporary
// channel reference. Once replaced, only the recorded channel ID is valid.
pub(super) fn matches_trade(doc: &Value, actual: &str) -> bool {
    field(&doc["payment_trade_no"]).is_none_or(|saved| {
        saved == actual || (imported_order(doc) && doc["out_trade_no"] == saved)
    })
}

pub(super) fn merchant_matches(doc: &Value, field: &str, actual: &str) -> bool {
    let archive = &doc["__archive_v1"];
    let actual = actual.trim();
    !actual.is_empty()
        && match archive["provider_snapshot"][field].as_str().map(str::trim) {
            Some(expected) if !expected.is_empty() && imported_order(doc) => {
                expected.eq_ignore_ascii_case(actual)
            }
            Some(expected) if !expected.is_empty() => expected == actual,
            _ => imported_order(doc),
        }
}

pub(super) fn accepts_cny_payment(doc: &Value) -> bool {
    if !imported_order(doc) {
        return doc["order_type"] == "balance" && doc["currency"] == "CNY";
    }
    imported_currency(doc).as_deref() == Some("CNY")
}

// The public subscription DTO has an empty currency; use the source column
// and the provider snapshot that were sealed when the order was imported.
pub(super) fn imported_currency(doc: &Value) -> Option<String> {
    if !imported_order(doc) || doc["wallet_only"] != false {
        return None;
    }
    let amount = crate::groups::point_units(doc["pay_amount"].as_number()?.as_str(), 2).ok()?;
    if amount <= 0 {
        return None;
    }
    let archive = &doc["__archive_v1"];
    let currency = if doc["order_type"] == "balance" {
        &doc["currency"]
    } else {
        &archive["source_currency"]
    };
    let stored = currency.as_str().map(str::trim);
    let source = stored.filter(|s| !s.is_empty());
    let snapshot = field(&archive["provider_snapshot"]["currency"]);
    if source
        .zip(snapshot)
        .is_some_and(|(a, b)| !a.eq_ignore_ascii_case(b))
    {
        return None;
    }
    let code = source.or(snapshot).or(stored.map(|_| "CNY"))?;
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic()))
        .then(|| code.to_ascii_uppercase())
}

pub(super) fn unique_legacy_instance<'a>(
    entries: &'a [Value],
    key: &str,
    method: &str,
) -> Option<&'a Value> {
    let method = crate::payment_config::base_method(method);
    if key.is_empty() && method.is_empty() {
        return None;
    }
    let mut matches = entries.iter().filter(|entry| {
        let provider = entry["provider_key"].as_str().unwrap_or("");
        if !key.is_empty() && provider != key {
            return false;
        }
        if method.is_empty() || provider == method {
            return true;
        }
        if method == "stripe" || provider == "stripe" {
            return false;
        }
        entry["supported_types"].as_array().is_none_or(|types| {
            types.is_empty()
                || types
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|t| match t.trim() {
                        "alipay_direct" => method == "alipay",
                        "wxpay_direct" => method == "wxpay",
                        other => other == method,
                    })
        })
    });
    let entry = matches.next()?;
    matches.next().is_none().then_some(entry)
}

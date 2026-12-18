use super::{Error, Result, create, crypto, dto::Proxy, latency, repo};
use crate::{
    Store,
    auth::{Subject, keys::Keys},
};
use axum::http::StatusCode;
use serde::{
    Deserialize, Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::fmt;

#[derive(Default)]
pub(super) struct Item {
    protocol: String,
    host: String,
    port: i64,
    username: String,
    password: String,
}

impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Item;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("proxy endpoint fields")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Item, M::Error> {
                let mut item = Item::default();
                while let Some(field) = map.next_key::<String>()? {
                    match field.to_ascii_lowercase().as_str() {
                        "protocol" => create::assign(&mut map, &mut item.protocol)?,
                        "host" => create::assign(&mut map, &mut item.host)?,
                        "port" => create::assign(&mut map, &mut item.port)?,
                        "username" => create::assign(&mut map, &mut item.username)?,
                        "password" => create::assign(&mut map, &mut item.password)?,
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(item)
            }
        }
        d.deserialize_map(Fields)
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Option<Item>>> {
    struct Fields;
    impl<'de> Visitor<'de> for Fields {
        type Value = Vec<Option<Item>>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("batch proxy request")
        }
        fn visit_map<M: MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut rows = Vec::new();
            while let Some(key) = map.next_key::<String>()? {
                if key.eq_ignore_ascii_case("proxies") {
                    rows = map
                        .next_value::<Option<Vec<Option<Item>>>>()?
                        .unwrap_or_default();
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(rows)
        }
    }
    serde_json::Deserializer::from_slice(bytes)
        .deserialize_map(Fields)
        .ok()
        .filter(|rows| !rows.is_empty())
        .ok_or(Error::Bad("Invalid request"))
}

impl From<Item> for Proxy {
    fn from(item: Item) -> Self {
        Self {
            protocol: item.protocol.trim().into(),
            host: item.host.trim().into(),
            port: item.port,
            username: item.username.trim().into(),
            password: item.password.trim().into(),
            name: "default".into(),
            status: "active".into(),
            fallback_mode: "none".into(),
            ..Default::default()
        }
    }
}

async fn exists(db: &mut SqliteConnection, keys: &Keys, row: &Proxy) -> Result<bool> {
    // These parameters fail PostgreSQL's int4/text binding before the create attempt.
    if i32::try_from(row.port).is_err()
        || [&row.host, &row.username, &row.password]
            .iter()
            .any(|v| v.contains('\0'))
    {
        return Err(Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "internal error",
        ));
    }
    let tag = crypto::auth_match(keys, &row.username, &row.password);
    let found: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_upstream_proxies WHERE host=? AND port=? AND auth_match_tag=?)")
        .bind(&row.host).bind(row.port).bind(&tag).fetch_one(&mut *db).await?;
    if found {
        return Ok(true);
    }
    // Backfill only pre-upgrade rows sharing this address. The partial index also covers NULL tags.
    loop {
        let pending:Vec<(String,Vec<u8>)> = sqlx::query_as("SELECT id,auth_sealed FROM current_upstream_proxies WHERE host=? AND port=? AND auth_match_tag IS NULL LIMIT 64")
            .bind(&row.host).bind(row.port).fetch_all(&mut *db).await?;
        if pending.is_empty() {
            return Ok(false);
        }
        for (id, blob) in pending {
            let (user, password) = crypto::open(keys, &id, &blob)?;
            let stored = crypto::auth_match(keys, &user, &password);
            sqlx::query("UPDATE upstream_proxies SET auth_match_tag=? WHERE id=?")
                .bind(&stored)
                .bind(id)
                .execute(&mut *db)
                .await?;
            if stored == tag {
                return Ok(true);
            }
        }
    }
}

pub(super) async fn save(store: &Store, who: &Subject, rows: Vec<Option<Item>>) -> Result<Value> {
    let total = rows.len();
    let mut created = 0;
    let probe = latency::batch_queue(store.clone());
    for item in rows {
        let row = Proxy::from(item.unwrap_or_default());
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        repo::authorize_write(&mut tx, who).await?;
        if exists(&mut tx, &store.1, &row).await? {
            tx.commit().await?;
            continue;
        }
        let id = uuid::Uuid::now_v7().to_string();
        if create::insert_endpoint(&mut tx, &store.1, &id, &row, None)
            .await
            .is_err()
        {
            tx.rollback().await?;
            continue;
        }
        tx.commit().await?;
        created += 1;
        let _ = probe.send((id, crypto::probe_endpoint(&store.1, &row)));
    }
    Ok(json!({"created":created,"skipped":total-created}))
}

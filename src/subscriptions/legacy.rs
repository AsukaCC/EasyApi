//! Offline import only. Never attach private snapshots from the source database.
use crate::auth;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

pub fn reset_fingerprint(uid: &str, id: &str) -> String {
    // Match Go json.Marshal string escaping in the fingerprint (normal upstream IDs are UUIDs).
    let payload = json!({"subscription_id":id})
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/subscriptions/:id/reset-card\nuser:{uid}\n{payload}"
    )))
}

fn legacy_namespace(actor_scope: &str) -> String {
    format!(
        "scoped-admin:{}",
        hex::encode(Sha256::digest(format!(
            "admin.subscriptions.extend\0{actor_scope}"
        )))
    )
}

pub fn legacy_extend_namespace(id: &str, policy: &str) -> anyhow::Result<String> {
    let policy = serde_json::from_str(policy)?;
    let actor = auth::scoped::receipt_actor_scope(id, &policy)
        .map_err(|_| anyhow::anyhow!("invalid admin key policy"))?;
    Ok(legacy_namespace(&actor))
}

// Imported relation snapshots may contain private fields. Only attach the same, independently
// projected public DTO if it matches the source digest; never synthesize a newer profile.
pub async fn checked_receipt(
    db: &mut SqliteConnection,
    mut receipt: Value,
) -> std::result::Result<Option<Value>, sqlx::Error> {
    let Some(id) = receipt["id"].as_str() else {
        return Ok(None);
    };
    let relation = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT user_id, group_id, assigned_by FROM user_subscriptions WHERE id=? AND deleted_at IS NULL",
    ).bind(id).fetch_optional(&mut *db).await?;
    let Some((uid, gid, actor)) = relation else {
        return Ok(None);
    };
    if receipt["user_id"] != uid || receipt["group_id"] != gid {
        return Ok(None);
    }
    let mut people = vec![uid.as_str()];
    if let Some(id) = actor.as_deref() {
        people.push(id);
    }
    let users = crate::user_directory::subscription_users(db, &json!(people).to_string())
        .await
        .map_err(|_| sqlx::Error::Protocol("cannot verify historical subscription user".into()))?;
    let groups = crate::groups::subscription_groups(db, &json!([gid]).to_string())
        .await
        .map_err(|_| sqlx::Error::Protocol("cannot verify historical subscription group".into()))?;
    for (k, projected) in [
        ("user", users.get(&uid)),
        (
            "assigned_by_user",
            actor.as_ref().and_then(|a| users.get(a)),
        ),
        ("group", groups.get(&gid)),
    ] {
        if let Some(expected) = receipt.get(k) {
            let Some(safe) = projected else {
                return Ok(None);
            };
            if Some(hex::encode(Sha256::digest(safe.to_string())).as_str()) != expected.as_str() {
                return Ok(None);
            }
            receipt[k] = safe.clone();
        }
    }
    Ok(Some(receipt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_attach_verified_public_profiles_to_imported_receipts() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("receipt.sqlite"))
            .await
            .unwrap();
        let mut db = store.0.acquire().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
             INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
             INSERT INTO groups(id,name) VALUES('g','Group');
             INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,updated_at_us)
             VALUES('s','u','g',1,10,3);"
        ).execute(&mut *db).await.unwrap();

        for stale in [
            json!({"id":"missing","user_id":"u","group_id":"g"}),
            json!({"id":"s","user_id":"another","group_id":"g"}),
            json!({"id":"s","user_id":"u","group_id":"another"}),
            json!({"id":"s","user_id":"u","group_id":"g","user":"incorrect"}),
            json!({"id":"s","user_id":"u","group_id":"g","assigned_by_user":"missing"}),
        ] {
            assert!(checked_receipt(&mut db, stale).await.unwrap().is_none());
        }

        let users = crate::user_directory::subscription_users(&mut db, r#"["u"]"#)
            .await
            .ok()
            .unwrap();
        let profile = &users["u"];
        assert!(profile.get("password_hash").is_none());
        let digest = hex::encode(Sha256::digest(profile.to_string()));
        let raw = json!({"id":"s","user_id":"u","group_id":"g","user":digest});
        let checked = checked_receipt(&mut db, raw).await.unwrap().unwrap();
        assert_eq!(&checked["user"], profile);
    }
}

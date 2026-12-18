use super::Error;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

pub(super) async fn add(
    db: &mut SqliteConnection,
    id: &str,
    username: &str,
    profile: &mut Value,
) -> Result<(), Error> {
    let avatar = profile["avatar_url"].as_str().unwrap_or_default().trim();
    let username = username.trim();
    let rows: Vec<(String,bool,bool)> = sqlx::query_as(
        "WITH ranked AS (
             SELECT provider, avatar_url_hash, display_name_hash,
                    row_number() OVER (PARTITION BY provider ORDER BY sort_time_us DESC, provider_key, identity_id) AS n
             FROM profile_identity_sources WHERE user_id=?
         ) SELECT provider, ? AND avatar_url_hash=?, ? AND display_name_hash=?
           FROM ranked WHERE n=1 ORDER BY CASE provider WHEN 'oidc' THEN 1 WHEN 'wechat' THEN 2 WHEN 'dingtalk' THEN 3 ELSE 4 END")
        .bind(id).bind(!avatar.is_empty()).bind(Sha256::digest(avatar).to_vec())
        .bind(!username.is_empty()).bind(Sha256::digest(username).to_vec()).fetch_all(db).await?;
    for (provider, avatar_match, name_match) in rows {
        let source = json!({"provider":provider,"source":provider});
        if avatar_match && profile.get("avatar_source").is_none() {
            profile["avatar_source"] = source.clone();
            profile["profile_sources"]["avatar"] = source.clone();
        }
        if name_match && profile.get("username_source").is_none() {
            for field in ["username", "display_name", "nickname"] {
                profile[format!("{field}_source")] = source.clone();
                profile["profile_sources"][field] = source.clone();
            }
        }
    }
    Ok(())
}

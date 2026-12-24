//! Group-scoped OpenAI account affinity for explicit and content-derived sessions.
use super::{Gateway, Result, usage};
use crate::accounts::openai_ws::SessionPreference;
use axum::http::HeaderMap;

pub(super) fn explicit_header(headers: &HeaderMap) -> Option<&str> {
    [
        "session-id",
        "session_id",
        "conversation_id",
        "x-session-affinity",
        "x-session-id",
        "x-opencode-session",
        "x-conversation-id",
    ]
    .into_iter()
    .filter_map(|k| headers.get(k)?.to_str().ok())
    .map(str::trim)
    .find(|s| !s.is_empty())
}

// Use the original wire body. Normalizing only the JSON fragments
// used in the seed preserves Go's field ordering, number and string encoding.
fn append_json(seed: &mut String, label: &str, value: gjson::Value<'_>) {
    seed.push_str(label);
    let raw = value.json();
    let normalized = serde_json::from_str(raw).ok().and_then(|mut value| {
        crate::accounts::go_json::normalize_numbers(&mut value)?;
        crate::accounts::go_json::encode(&value)
    });
    seed.push_str(normalized.as_deref().unwrap_or(raw));
}

fn body_seed(body: &str, routed_model: Option<&str>) -> Option<String> {
    // Bodies can contain long message histories. Scan the root once, keeping
    // the first occurrence of each field, as the pinned gjson reader does.
    let root = gjson::parse(body);
    let [
        mut explicit,
        mut model,
        mut instructions,
        mut messages,
        mut input,
    ]: [gjson::Value<'_>; 5] = Default::default();
    root.each(|key, value| {
        let field = match key.str() {
            "prompt_cache_key" => &mut explicit,
            "model" => &mut model,
            "instructions" => &mut instructions,
            "messages" => &mut messages,
            "input" => &mut input,
            _ => return true,
        };
        if !field.exists() {
            *field = value;
        }
        explicit.str().trim().is_empty()
    });
    if !explicit.str().trim().is_empty() {
        return Some(explicit.str().trim().to_owned());
    }
    let mut seed = String::from("compat_cs_");

    let model = routed_model.unwrap_or(model.str());
    if !model.is_empty() {
        seed.push_str("model=");
        seed.push_str(model);
    }
    let prefix = seed.len();
    if !instructions.str().is_empty() {
        seed.push_str("|instructions=");
        seed.push_str(instructions.str());
    }
    let chat = messages.kind() == gjson::Kind::Array;
    let items = if chat { messages } else { input };
    if items.kind() == gjson::Kind::String {
        seed.push_str("|input=");
        seed.push_str(items.str());
    } else if items.kind() == gjson::Kind::Array {
        let mut first_user = true;
        let mut system_prefix = true;
        items.each(|_, item| {
            match item.get("role").str() {
                "system" | "developer" if system_prefix => {
                    append_json(&mut seed, "|system=", item.get("content"));
                }
                "user" if first_user => {
                    append_json(&mut seed, "|first_user=", item.get("content"));
                    first_user = false;
                    system_prefix = false;
                }
                _ => system_prefix = false,
            }
            if !chat && first_user && item.get("type").str() == "input_text" {
                seed.push_str("|first_user=");
                seed.push_str(item.get("text").str());
                first_user = false;
            }
            true
        });
    }
    (seed.len() > prefix).then_some(seed)
}

pub(super) struct Session {
    tag: Vec<u8>,
    mode: crate::gemini_config::openai_gateway::Affinity,
}

impl Session {
    pub(super) fn from_messages(
        g: &Gateway,
        headers: &HeaderMap,
        body: &[u8],
        model: &str,
    ) -> Option<Self> {
        let raw = std::str::from_utf8(body).ok()?;
        Self::from_request(g, headers, raw).or_else(|| {
            let user = gjson::get(raw, "metadata.user_id");
            let user = user.str().trim();
            if user.is_empty() {
                return None;
            }
            Self::from_seed(g, &format!("{model}-{user}"))
        })
    }

    pub(super) fn from_request(g: &Gateway, headers: &HeaderMap, body: &str) -> Option<Self> {
        Self::from_routed_request(g, headers, body, None)
    }

    pub(super) fn from_routed_request(
        g: &Gateway,
        headers: &HeaderMap,
        body: &str,
        model: Option<&str>,
    ) -> Option<Self> {
        let meta = headers
            .get("x-codex-turn-metadata")
            .and_then(|h| serde_json::from_slice::<serde_json::Value>(h.as_bytes()).ok());
        let field = |name: &str| {
            meta.as_ref()?
                .get(name)?
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        };
        if let Some(header) = field("root_thread_id")
            .or_else(|| explicit_header(headers))
            .or_else(|| field("thread_id"))
        {
            return Self::from_seed(g, header);
        }
        Self::from_seed(g, &body_seed(body, model)?)
    }

    pub(super) fn from_seed(g: &Gateway, seed: &str) -> Option<Self> {
        let seed = seed.trim();
        (!seed.is_empty()).then(|| Self {
            mode: g.store.gateway_policy().affinity,
            // Keep the digest domain used by existing search session bindings.
            tag: crate::personal_keys::crypto::digest(
                &g.store.1,
                b"openai/search/session/v1",
                seed.as_bytes(),
            ),
        })
    }

    fn scoped(&self, key_id: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"openai/affinity/v2");
        digest.update(&self.tag);
        digest.update(key_id.as_bytes());
        digest.finalize().into()
    }

    pub(super) async fn preference(
        &self,
        auth: &mut usage::Authorized,
        group: &str,
        platform_wide: bool,
        excluded: &[String],
    ) -> Result<Option<SessionPreference>> {
        if self.mode == crate::gemini_config::openai_gateway::Affinity::Relaxed {
            return Ok(None);
        }
        let tag = self.scoped(&auth.row.id);
        let row: Option<(String, bool, bool)> = sqlx::query_as(
            "SELECT s.account_id,EXISTS(
                SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
                WHERE a.id=s.account_id AND a.deleted_at IS NULL AND a.platform='openai'
                AND d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AND coalesce(d.rate_limit_reset_at,0)<=?3
                AND coalesce(d.overload_until,0)<=?3 AND coalesce(d.temp_unschedulable_until,0)<=?3
                AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?3)
                AND (?4 OR EXISTS(SELECT 1 FROM upstream_account_groups b
                                  WHERE b.account_id=a.id AND b.group_id=s.group_id))),
                EXISTS(SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
                 WHERE a.id=s.account_id AND a.deleted_at IS NULL AND a.platform='openai'
                 AND d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AND coalesce(d.rate_limit_reset_at,0)<=?3+300 AND coalesce(d.temp_unschedulable_until,0)<=?3+300 AND coalesce(d.overload_until,0)<=?3+300 AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?3)
                 AND (?4 OR EXISTS(SELECT 1 FROM upstream_account_groups b WHERE b.account_id=a.id AND b.group_id=s.group_id)))
             FROM openai_search_sessions s WHERE s.group_id=?1 AND s.session_tag=?2 AND s.expires_at>?3",
        )
        .bind(group)
        .bind(tag.as_slice())
        .bind(auth.now.timestamp())
        .bind(platform_wide)
        .fetch_optional(&mut *auth.tx)
        .await?;
        let Some((account_id, eligible, retain)) = row else {
            return Ok(None);
        };
        // A retry excludes accounts for just this request. Keep the durable
        // binding even if account state has changed since the first attempt.
        if retain && excluded.contains(&account_id) {
            return Ok(None);
        }
        if eligible
            || retain && self.mode == crate::gemini_config::openai_gateway::Affinity::Preferred
        {
            return Ok(Some(SessionPreference { account_id }));
        }
        sqlx::query("DELETE FROM openai_search_sessions WHERE group_id=? AND session_tag=? AND account_id=?")
            .bind(group).bind(tag.as_slice()).bind(account_id).execute(&mut *auth.tx).await?;
        Ok(None)
    }

    pub(super) async fn bind(
        &self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        group: &str,
        account: &str,
        profit_gate: Option<&crate::accounts::profit_control::Gate>,
    ) -> Result<()> {
        if self.mode == crate::gemini_config::openai_gateway::Affinity::Relaxed {
            return Ok(());
        }
        let tag = self.scoped(&auth.row.id);
        let now = auth.now.timestamp();
        let priority_until = now.saturating_add(1800);
        let ttl = i64::try_from(g.store.gateway_session_ttl().as_secs()).unwrap_or(i64::MAX);
        sqlx::query("DELETE FROM openai_search_sessions WHERE (group_id,session_tag) IN
            (SELECT group_id,session_tag FROM openai_search_sessions WHERE expires_at<=? ORDER BY expires_at LIMIT 64)")
        .bind(now).execute(&mut *auth.tx).await?;
        // A cost veto can be temporary. Under profit control, a replacement
        // may serve this request without moving or renewing the live binding.
        sqlx::query("INSERT INTO openai_search_sessions(group_id,session_tag,account_id,priority_until,expires_at)
        VALUES(?,?,?,?,?) ON CONFLICT(group_id,session_tag) DO UPDATE SET account_id=excluded.account_id,
        priority_until=excluded.priority_until,expires_at=excluded.expires_at
        WHERE NOT ? OR openai_search_sessions.expires_at<=? OR openai_search_sessions.account_id=excluded.account_id")
        .bind(group).bind(tag.as_slice()).bind(account).bind(priority_until).bind(now.saturating_add(ttl.max(1800)))
        .bind(profit_gate.is_some() || self.mode==crate::gemini_config::openai_gateway::Affinity::Preferred).bind(now)
        .execute(&mut *auth.tx).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::body_seed;

    #[test]
    fn chat_affinity_ignores_tools_and_late_instructions() {
        let body = r#"{"model":"m","model":"ignored","tools":[ {"b":1.0,"a":"<&>"} ],
            "messages":[{"role":"user","content":"one"},{"role":"assistant","content":"ok"},
                {"role":"user","content":"two"},{"role":"developer","content":null}],
            "input":"ignored"}"#;
        assert_eq!(
            body_seed(body, None).as_deref(),
            Some(r#"compat_cs_model=m|first_user="one""#)
        );
        assert_eq!(
            body_seed(r#"{"prompt_cache_key":"  id ","model":"m"}"#, None).as_deref(),
            Some("id")
        );
        assert_eq!(body_seed(r#"{"prompt_cache_key":"","input":[{"type":"input_text","text":"one"},{"role":"developer","content":"late"}]}"#, None).as_deref(),
            Some("compat_cs_|first_user=one"));
        assert_eq!(body_seed("{}", None), None);
    }
}

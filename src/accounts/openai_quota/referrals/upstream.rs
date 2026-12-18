use super::*;
use serde::{Deserialize, Serialize};
const URL: &str = "https://chatgpt.com/backend-api/referrals/invite";
const UNKNOWN: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_REFERRAL_SEND_UNKNOWN",
    "invitation outcome is unknown; check the invitation status in Codex before sending again",
);
const INVALID: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_REFERRAL_INVALID_RESPONSE",
    "invalid invitation eligibility response",
);

pub(super) fn program(source: &Source) -> &'static str {
    let workspace = source
        .owner_fields
        .credentials
        .get("account_type")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("workspace"));
    if workspace
        || matches!(
            credential(source, "plan_type")
                .to_ascii_lowercase()
                .as_str(),
            "team"
                | "business"
                | "self_serve_business_prolite"
                | "self_serve_business_usage_based"
                | "free_workspace"
                | "enterprise"
                | "enterprise_cbp_usage_based"
                | "enterprise_cbp_automation"
                | "edu"
                | "education"
        )
    {
        "codex_referral_workspace"
    } else {
        "codex_referral_consumer"
    }
}

#[derive(Deserialize)]
struct Eligibility {
    should_show: Option<bool>,
    remaining_send_capacity: Option<i64>,
    remaining_reward_capacity: Option<i64>,
    requires_explicit_confirmation: Option<bool>,
    offer_id: Option<String>,
    title: Option<String>,
    description: Option<String>,
    rules: Option<Vec<String>>,
    grants: Option<Vec<Grant>>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Grant {
    grant_type: String,
    recipient: String,
    amount: f64,
}

impl Eligibility {
    fn snapshot(self, program: &str) -> Value {
        let shown = self.should_show.unwrap_or(false);
        let rewarded = self.grants.as_ref().is_some_and(|g| !g.is_empty())
            || self
                .offer_id
                .as_deref()
                .is_some_and(|s| !s.is_empty() && s != "none");
        let available = if !shown {
            Some(0)
        } else if rewarded {
            self.remaining_send_capacity
                .zip(self.remaining_reward_capacity)
                .map(|(s, r)| s.min(r).max(0))
        } else {
            self.remaining_send_capacity.map(|s| s.max(0))
        };
        let mut value = json!({"program_id":program, "available_invites":available, "fetched_at": chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp(),
            "should_show":shown, "remaining_send_capacity":self.remaining_send_capacity, "remaining_reward_capacity":self.remaining_reward_capacity,
            "requires_explicit_confirmation": self.requires_explicit_confirmation});
        for (key, text) in [
            ("offer_id", self.offer_id),
            ("title", self.title),
            ("description", self.description),
        ] {
            if let Some(text) = text.filter(|s| !s.is_empty()) {
                value[key] = text.into();
            }
        }
        if let Some(rules) = self.rules.filter(|r| !r.is_empty()) {
            value["rules"] = json!(rules)
        }
        if let Some(grants) = self.grants.filter(|g| !g.is_empty()) {
            value["grants"] = json!(grants)
        }
        value
    }
}

fn status_error(status: StatusCode) -> Error {
    let (status, reason, msg) = match status.as_u16() {
        400 | 422 => (
            StatusCode::BAD_REQUEST,
            "OPENAI_REFERRAL_REJECTED",
            "the invitation request was rejected; check the email and eligibility",
        ),
        401 => (
            StatusCode::BAD_GATEWAY,
            "OPENAI_REFERRAL_AUTH_ERROR",
            "upstream authentication failed; refresh the account credentials",
        ),
        403 => (
            status,
            "OPENAI_REFERRAL_FORBIDDEN",
            "this account is not eligible for invitations",
        ),
        409 => (
            status,
            "OPENAI_REFERRAL_ALREADY_EXISTS",
            "an invitation already exists for this recipient",
        ),
        429 => (
            status,
            "OPENAI_REFERRAL_RATE_LIMITED",
            "invitation limit reached; try again later",
        ),
        _ => (
            StatusCode::BAD_GATEWAY,
            "OPENAI_REFERRAL_UPSTREAM_ERROR",
            "invitation service is unavailable",
        ),
    };
    Error::ProxyFailure(status, reason, msg)
}

pub(super) fn referral_client(source: &Source) -> crate::accounts::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .default_headers(headers(source)?);
    if let Some(proxy) = &source.proxy {
        builder = builder.proxy(proxy.route.clone());
    }
    builder.build().map_err(|_| {
        Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "OPENAI_REFERRAL_CLIENT_ERROR",
            "failed to build referral client",
        )
    })
}

pub(super) async fn query(
    client: &reqwest::Client,
    source: &Source,
) -> crate::accounts::Result<Value> {
    let program = program(source);
    let response = client
        .get(format!("{URL}/eligibility"))
        .query(&[("program_id", program), ("entrypoint", "persistent")])
        .send()
        .await
        .map_err(|_| {
            Error::ProxyFailure(
                StatusCode::BAD_GATEWAY,
                "OPENAI_REFERRAL_QUERY_FAILED",
                "failed to query invitation eligibility",
            )
        })?;
    if !response.status().is_success() {
        return Err(status_error(response.status()));
    }
    let raw: Value = oauth_response::read_json(response, 1 << 20)
        .await
        .map_err(|_| INVALID)?;
    if !raw.is_object() {
        return Err(INVALID);
    }
    let result: Eligibility = serde_json::from_value(raw).map_err(|_| INVALID)?;
    let value = result.snapshot(program);
    if echoes_credential(&value, source) {
        return Err(INVALID);
    }
    Ok(value)
}

pub(super) async fn send(
    client: &reqwest::Client,
    program: &str,
    email: &str,
) -> crate::accounts::Result<()> {
    let response = client
        .post(URL)
        .json(&json!({"program_id":program,"entrypoint":"persistent","emails":[email]}))
        .send()
        .await
        .map_err(|_| UNKNOWN)?;
    if !response.status().is_success() {
        return Err(status_error(response.status()));
    }
    let raw: Value = oauth_response::read_json(response, 1 << 20)
        .await
        .map_err(|_| UNKNOWN)?;
    match raw["invites"].as_array().map(Vec::as_slice) {
        Some([invite]) if !invite.is_null() => Ok(()),
        _ => Err(UNKNOWN),
    }
}

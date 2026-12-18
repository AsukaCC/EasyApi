use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
struct Organization {
    id: Option<String>,
    is_default: Option<bool>,
}

#[derive(Default, Deserialize)]
struct AuthClaims {
    chatgpt_account_id: Option<String>,
    chatgpt_user_id: Option<String>,
    chatgpt_plan_type: Option<String>,
    organizations: Option<Vec<Option<Organization>>>,
    user_id: Option<serde_json::Value>,
    poid: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub(super) struct Claims {
    email: Option<String>,
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Option<AuthClaims>,
}

pub(super) fn decode<T: serde::de::DeserializeOwned>(token: &str) -> Option<T> {
    let mut parts = token.split('.');
    parts.next()?;
    let payload = parts.next()?;
    parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let bytes = [URL_SAFE_NO_PAD, URL_SAFE, STANDARD_NO_PAD, STANDARD]
        .iter()
        .find_map(|encoding| encoding.decode(payload).ok())?;
    serde_json::from_slice(&bytes).ok()
}

impl Claims {
    pub(super) fn session_fields(
        mut self,
        sub: Option<String>,
    ) -> [(&'static str, Option<String>); 5] {
        let auth = self.auth.get_or_insert_with(AuthClaims::default);
        if auth
            .chatgpt_user_id
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            auth.chatgpt_user_id = claim_text(auth.user_id.take()).or(sub);
        }
        let organization = claim_text(auth.poid.take());
        self.fields_with_organization(organization)
    }

    pub(super) fn fields(self) -> [(&'static str, Option<String>); 5] {
        self.fields_with_organization(None)
    }

    fn fields_with_organization(
        self,
        preferred: Option<String>,
    ) -> [(&'static str, Option<String>); 5] {
        let auth = self.auth.unwrap_or_default();
        let organizations = auth.organizations.unwrap_or_default();
        let organization = organizations
            .iter()
            .flatten()
            .find(|org| org.is_default == Some(true))
            .and_then(|org| org.id.as_deref())
            .filter(|id| !id.is_empty())
            .or_else(|| organizations.first()?.as_ref()?.id.as_deref());
        [
            ("email", self.email),
            ("plan_type", auth.chatgpt_plan_type),
            ("chatgpt_account_id", auth.chatgpt_account_id),
            ("chatgpt_user_id", auth.chatgpt_user_id),
            (
                "organization_id",
                preferred.or_else(|| organization.map(str::to_owned)),
            ),
        ]
    }
}

fn claim_text(value: Option<serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s),
        _ => None,
    }
}

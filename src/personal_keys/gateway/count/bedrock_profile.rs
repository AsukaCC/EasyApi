//! Resolve application inference profiles before reserving a Messages charge.
use super::{Dispatch, Error, Result, Route};
use crate::personal_keys::gateway::{error_events::Provider, messages};
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

fn valid_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-:.".contains(&b))
}

fn profile_id(arn: &str) -> Option<&str> {
    let mut parts = arn.splitn(6, ':');
    if parts.next()? != "arn"
        || !matches!(parts.next()?, "aws" | "aws-us-gov" | "aws-cn")
        || parts.next()? != "bedrock"
    {
        return None;
    }
    let region = parts.next()?;
    let account = parts.next()?;
    if region.is_empty()
        || !region
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        || account.len() != 12
        || !account.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    parts
        .next()?
        .strip_prefix("application-inference-profile/")
        .filter(|id| valid_id(id))
}

pub(super) fn needs_lookup(route: &Route) -> bool {
    route.is_bedrock()
        && !messages::priced_v1(messages::bedrock_meter_name(&route.model))
        && (valid_id(&route.model) || profile_id(&route.model).is_some())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    inference_profile_id: String,
    inference_profile_arn: String,
    status: String,
    #[serde(rename = "type")]
    profile_type: String,
    models: Vec<Model>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    model_arn: String,
}

impl Profile {
    fn meter(&self, requested: &str, region: &str) -> Option<&'static str> {
        let arn = &self.inference_profile_arn;
        if self.status != "ACTIVE"
            || self.profile_type != "APPLICATION"
            || profile_id(arn)? != self.inference_profile_id
            || !(requested == arn
                || requested == self.inference_profile_id && arn.split(':').nth(3) == Some(region))
        {
            return None;
        }
        let mut meter = None;
        for model in &self.models {
            let (prefix, name) = model.model_arn.split_once("::foundation-model/")?;
            if !name.starts_with("anthropic.claude-")
                || name.contains('/')
                || prefix.split(':').nth(1) != arn.split(':').nth(1)
            {
                return None;
            }
            let native = crate::accounts::model_names::bedrock_claude_id(&model.model_arn)?;
            let native = messages::catalog_price_id(
                crate::accounts::model_names::without_bedrock_revision(native),
            )?;
            if meter.is_some_and(|prior| prior != native) {
                return None;
            }
            meter = Some(native);
        }
        meter
    }
}

#[derive(PartialEq, Eq)]
struct Key {
    account: String,
    credentials: Vec<u8>,
    proxy: Option<Vec<u8>>,
    profile: String,
}
impl Key {
    fn new(route: &Route) -> Self {
        Self {
            account: route.account_id.clone(),
            credentials: route.credential_tag.clone(),
            proxy: route.proxy.as_ref().map(|p| p.tag.clone()),
            profile: route.model.clone(),
        }
    }
}
#[derive(Default)]
pub(super) struct Profiles(Mutex<VecDeque<(Key, Instant, &'static str)>>);
impl Profiles {
    pub(super) fn get(&self, route: &Route) -> Option<&'static str> {
        let key = Key::new(route);
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(k, at, _)| *k == key && at.elapsed() < Duration::from_secs(300))
            .map(|(_, _, model)| *model)
    }

    pub(super) async fn fetch(&self, dispatch: &Dispatch, route: &Route) -> Result<()> {
        let unavailable = || {
            Error::new(
                503,
                "billing_service_error",
                "Unable to resolve Bedrock inference profile",
            )
        };
        let client = dispatch.anthropic_client(route).await?;
        let mut response = route
            .profile_request(&client)
            .ok_or_else(unavailable)?
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| unavailable())?;
        if !response.status().is_success() {
            return Err(unavailable());
        }
        let (bytes, complete) =
            Provider::read_body(&mut response, 64 * 1024, Duration::from_secs(10)).await;
        if !complete {
            return Err(unavailable());
        }
        let profile: Profile = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        let region = route
            .destination
            .url
            .host_str()
            .and_then(|host| host.strip_prefix("bedrock-runtime."))
            .and_then(|host| host.split_once('.'))
            .map(|(region, _)| region)
            .ok_or_else(unavailable)?;
        let meter = profile
            .meter(&route.model, region)
            .ok_or_else(unavailable)?;
        let key = Key::new(route);
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(k, _, _)| *k != key);
        cache.truncate(127);
        cache.push_front((key, Instant::now(), meter));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ARN: &str =
        "arn:aws:bedrock:us-east-1:000000000000:application-inference-profile/example12345";
    #[test]
    fn profile_identity_and_every_backing_model_must_agree() {
        let foundation = "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-opus-4-6-v1";
        let mut profile = Profile {
            inference_profile_arn: ARN.into(),
            inference_profile_id: "example12345".into(),
            status: "ACTIVE".into(),
            profile_type: "APPLICATION".into(),
            models: vec![
                Model {
                    model_arn: foundation.into(),
                },
                Model {
                    model_arn: foundation.replace("us-east-1", "us-west-2"),
                },
            ],
        };
        assert_eq!(
            profile.meter("example12345", "us-east-1"),
            Some("claude-opus-4-6")
        );
        assert_eq!(profile.meter(ARN, "us-east-1"), Some("claude-opus-4-6"));
        assert_eq!(
            profile.meter(&ARN.replace("000000000000", "111111111111"), "us-east-1"),
            None
        );
        profile.models[1].model_arn = foundation.replace("opus-4-6", "sonnet-4-6");
        assert_eq!(profile.meter(ARN, "us-east-1"), None);
        profile.models.clear();
        assert_eq!(profile.meter(ARN, "us-east-1"), None);
    }
}

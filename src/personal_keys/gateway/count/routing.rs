use super::*;

pub(in crate::personal_keys::gateway) struct Route {
    group: String,
    platform: String,
    forwarding: std::collections::BTreeMap<String, String>,
}

const SYSTEM_ONE_ONLY: &str = "TypeSafe models are only available through POST /v1/systemone";

fn check_text_platform(
    platform: &str,
    attempt: Option<&mut super::super::error_events::Attempt>,
) -> Result<()> {
    if platform == "typesafe" {
        if let Some(attempt) = attempt {
            attempt.http_platform = Some(platform.into());
        }
        return Err(Error::new(404, "not_found_error", SYSTEM_ONE_ONLY));
    }
    Ok(())
}

impl Route {
    pub(in crate::personal_keys::gateway) fn for_key(
        row: &usage::Record,
        endpoint: &str,
    ) -> Result<Option<Self>> {
        let (Some(group), Some(platform)) = (&row.group_id, &row.group_platform) else {
            return Ok(None);
        };
        let multiple = super::super::model_list::multiple_bindings(row.ordered_groups.as_deref())?;
        let protocol_forwarding = matches!(endpoint, "chat_completions" | "responses")
            .then(|| row.forwarding_rules())
            .transpose()?;
        if protocol_forwarding
            .as_ref()
            .is_none_or(|rules| rules.is_empty())
            && !multiple
            && !matches!(platform.as_str(), "typesafe")
            && !(endpoint == "messages" && platform == "antigravity")
            && !(endpoint == "count_tokens" && compatible(platform, endpoint).is_some())
        {
            return Ok(None);
        }
        Ok(Some(Self {
            group: group.clone(),
            platform: platform.clone(),
            forwarding: match protocol_forwarding {
                Some(rules) => rules,
                None => row.forwarding_rules()?,
            },
        }))
    }

    pub(in crate::personal_keys::gateway) async fn resolve(
        &self,
        _g: &Gateway,
        _db: &mut sqlx::SqliteConnection,
        model: &str,
        endpoint: &str,
        attempt: Option<&mut super::super::error_events::Attempt>,
    ) -> Result<Option<Target>> {
        let forward = crate::groups::forwarded_model(&self.forwarding, model).unwrap_or(model);
        let platform = self.platform.as_str();
        check_text_platform(platform, attempt)?;
        let platform = compatible(platform, endpoint);
        let name = forward.to_owned();
        Ok(platform.map(|platform| Target {
            platform,
            model: if platform == "antigravity"
                || matches!(endpoint, "chat_completions" | "responses")
            {
                name
            } else {
                crate::accounts::model_names::without_long_context_suffix(&name).to_owned()
            },
            group: self.group.clone(),
            forwarded: forward != model,
            exact_owner: false,
        }))
    }
}
#[derive(PartialEq)]
pub(in crate::personal_keys::gateway) struct Target {
    pub platform: &'static str,
    pub model: String,
    pub group: String,
    pub forwarded: bool,
    pub exact_owner: bool,
}
fn compatible(platform: &str, endpoint: &str) -> Option<&'static str> {
    if platform == "antigravity" && matches!(endpoint, "messages" | "count_tokens") {
        return Some("antigravity");
    }
    [
        "openai",
        "grok",
        "deepseek",
        "kimi",
        "minimax",
        "zhipu",
        "opencode_go",
    ]
    .into_iter()
    .find(|&p| p == platform)
}

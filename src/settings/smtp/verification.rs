use crate::Store;
use regex::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

pub(in crate::settings) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

#[derive(Deserialize)]
struct Template {
    subject: String,
    html: String,
    #[serde(rename = "updated_at")]
    _updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(in crate::settings) static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{[ \t\n\r\x0c]*([a-zA-Z][a-zA-Z0-9_]*)[ \t\n\r\x0c]*\}\}")
        .expect("placeholder expression")
});

pub(crate) async fn expiry_message(
    store: &Store,
    chinese: bool,
    variables: &[(&str, &str)],
) -> anyhow::Result<(String, String)> {
    let (locale, subject, html) = if chinese {
        (
            "zh",
            "[{{site_name}}] 订阅将在 {{days_remaining}} 天后到期",
            include_str!("expiry_zh.html"),
        )
    } else {
        (
            "en",
            "[{{site_name}}] Subscription expires in {{days_remaining}} day(s)",
            include_str!("expiry_en.html"),
        )
    };
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value FROM notification_email_templates WHERE name=?")
            .bind(format!(
                "notification_email_template:subscription.expiry_reminder:{locale}"
            ))
            .fetch_optional(&store.0)
            .await?;
    let stored = raw
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(serde_json::from_str::<Template>)
        .transpose()?;
    let (subject, html) = stored
        .as_ref()
        .map_or((subject, html), |t| (t.subject.as_str(), t.html.as_str()));
    anyhow::ensure!(
        !subject.trim().is_empty()
            && subject.trim().chars().count() <= 200
            && !html.trim().is_empty()
            && html.len() <= 30_000,
        "invalid expiry template"
    );
    let expand = |s: &str, html: bool| -> anyhow::Result<String> {
        let mut result = String::new();
        let mut pos = 0;
        for caps in PLACEHOLDER.captures_iter(s) {
            let m = caps.get(0).expect("entire match");
            let (_, value) = variables
                .iter()
                .find(|(name, _)| *name == &caps[1])
                .ok_or_else(|| anyhow::anyhow!("unknown expiry template variable"))?;
            result.push_str(&s[pos..m.start()]);
            if html {
                result.push_str(&escape(value))
            } else {
                result.push_str(value)
            }
            pos = m.end();
        }
        result.push_str(&s[pos..]);
        Ok(if html {
            result
        } else {
            result.replace(['\r', '\n'], "")
        })
    };
    Ok((expand(subject, false)?, expand(html, true)?))
}

#[derive(Clone, Copy)]
pub(super) enum MailTemplate<'a> {
    Verification(&'a str),
    Reset(&'a str),
    Quota(&'a super::quota::Fields),
}

fn interpolate(
    pattern: &str,
    html: bool,
    site: &str,
    recipient: &str,
    template: MailTemplate<'_>,
) -> Option<String> {
    let name = recipient
        .split_once('@')
        .map_or(recipient, |(name, _)| name);
    let mut result = String::with_capacity(pattern.len());
    let mut start = 0;
    for captures in PLACEHOLDER.captures_iter(pattern) {
        let matched = captures.get(0)?;
        let value = match &captures[1] {
            "recipient_name" => name,
            "recipient_email" => recipient,
            "site_name" => site,
            "verification_code" => match template {
                MailTemplate::Verification(code) => code,
                _ => return None,
            },
            "reset_url" => match template {
                MailTemplate::Reset(url) => url,
                _ => return None,
            },
            "expires_in_minutes" => match template {
                MailTemplate::Verification(_) => "15",
                MailTemplate::Reset(_) => "30",
                MailTemplate::Quota(_) => return None,
            },
            key => match template {
                MailTemplate::Quota(fields) => fields.get(key)?,
                _ => return None,
            },
        };
        result.push_str(&pattern[start..matched.start()]);
        if html {
            result.push_str(&escape(value));
        } else {
            result.push_str(value);
        }
        start = matched.end();
    }
    result.push_str(&pattern[start..]);
    Some(if html {
        result
    } else {
        result.replace(['\r', '\n'], "")
    })
}

pub(super) fn render(
    raw: Option<&str>,
    chinese: bool,
    site: &str,
    recipient: &str,
    template: MailTemplate<'_>,
) -> (String, String) {
    let site = match site.trim() {
        "" => "EasySub2api",
        site => site,
    };
    let official = match (template, chinese) {
        (MailTemplate::Quota(_), true) => (
            "[{{site_name}}] 账号限额告警 - {{account_name}}",
            include_str!("quota_zh.html"),
        ),
        (MailTemplate::Quota(_), false) => (
            "[{{site_name}}] Account quota alert - {{account_name}}",
            include_str!("quota_en.html"),
        ),
        (MailTemplate::Reset(_), true) => (
            "[{{site_name}}] 密码重置请求",
            include_str!("reset_zh.html"),
        ),
        (MailTemplate::Reset(_), false) => (
            "[{{site_name}}] Password reset request",
            include_str!("reset_en.html"),
        ),
        (MailTemplate::Verification(_), true) => {
            ("[{{site_name}}] 邮箱验证码", include_str!("verify_zh.html"))
        }
        (MailTemplate::Verification(_), false) => (
            "[{{site_name}}] Email verification code",
            include_str!("verify_en.html"),
        ),
    };
    let stored;
    let selected = if let Some(raw) = raw.filter(|raw| !raw.trim().is_empty()) {
        stored = serde_json::from_str::<Template>(raw).ok();
        stored
            .as_ref()
            .filter(|t| {
                !t.subject.trim().is_empty()
                    && t.subject.trim().chars().count() <= 200
                    && !t.html.trim().is_empty()
                    && t.html.len() <= 30_000
            })
            .map(|t| (t.subject.as_str(), t.html.as_str()))
    } else {
        Some(official)
    };
    selected
        .and_then(|(subject, html)| {
            Some((
                interpolate(subject, false, site, recipient, template)?,
                interpolate(html, true, site, recipient, template)?,
            ))
        })
        .unwrap_or_else(|| legacy(site, template))
}

pub(super) fn legacy(site: &str, template: MailTemplate<'_>) -> (String, String) {
    let code = match template {
        MailTemplate::Quota(_) => {
            return (
                interpolate(
                    "[{{site_name}}] 账号限额告警 / Account Quota Alert - {{account_name}}",
                    false,
                    site,
                    "",
                    template,
                )
                .expect("built-in quota subject"),
                interpolate(include_str!("quota_legacy.html"), true, site, "", template)
                    .expect("built-in quota body"),
            );
        }
        MailTemplate::Verification(code) => code,
        MailTemplate::Reset(url) => {
            return (
                format!("[{}] 密码重置请求", site.replace(['\r', '\n'], "")),
                include_str!("reset_legacy.html")
                    .replace("{{reset_url}}", &escape(url))
                    .replace("{{site_name}}", &escape(site)),
            );
        }
    };
    (
        format!(
            "[{}] Email Verification Code",
            site.replace(['\r', '\n'], "")
        ),
        include_str!("verify_legacy.html")
            .replace("{{verification_code}}", code)
            .replace("{{site_name}}", &escape(site)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_renders_values_once_and_escapes_html() {
        let raw = serde_json::json!({"subject":"{{site_name}}\r\n {{ recipient_name }}",
            "html":"{{site_name}} {{recipient_email}} {{verification_code}} {{expires_in_minutes}}"}).to_string();
        let (subject, html) = render(
            Some(&raw),
            false,
            "X<&{{verification_code}}",
            "a@example.test",
            MailTemplate::Verification("123456"),
        );
        assert_eq!(subject, "X<&{{verification_code}} a");
        assert_eq!(
            html,
            "X&lt;&amp;{{verification_code}} a@example.test 123456 15"
        );
    }

    #[test]
    fn damaged_override_uses_legacy_mail_and_missing_override_uses_official() {
        for raw in [
            "invalid json",
            r#"{"subject":"test","html":"{{bogus}}"}"#,
            r#"{"subject":"test","html":"ok","updated_at":"yesterday"}"#,
        ] {
            let (subject, body) = render(
                Some(raw),
                true,
                "Site",
                "a@example.test",
                MailTemplate::Verification("123456"),
            );
            assert_eq!(subject, "[Site] Email Verification Code");
            assert!(body.contains("This code will expire") && body.contains(">123456<"));
        }
        let (subject, _) = render(
            Some("  "),
            true,
            "Site",
            "a@example.test",
            MailTemplate::Verification("123456"),
        );
        assert_eq!(subject, "[Site] 邮箱验证码");
    }
}

use super::Error;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

fn ordinary(email: &str) -> bool {
    crate::user_directory::bindable(&email.trim().to_lowercase())
}

fn mask(email: &str) -> String {
    if let Some((local, domain)) = email.split_once('@')
        && !domain.is_empty()
    {
        let mut chars = local.chars();
        if let Some(first) = chars.next() {
            let last = chars.next_back().map(String::from).unwrap_or_default();
            return format!("{first}***{last}@{domain}");
        }
    }
    mask_opaque(email)
}

pub(super) fn mask_opaque(value: &str) -> String {
    let chars: Vec<_> = value.chars().collect();
    let (prefix, suffix) = match chars.len() {
        0 => return String::new(),
        1..=4 => (1, 0),
        5..=8 => (2, 1),
        _ => (3, 3),
    };
    format!(
        "{}***{}",
        chars[..prefix].iter().collect::<String>(),
        chars[chars.len() - suffix..].iter().collect::<String>()
    )
}

#[derive(sqlx::FromRow)]
struct Record {
    provider_key: String,
    subject: String,
    display_email: String,
    verified_at: Option<String>,
    sort_time: Option<String>,
}

fn timestamp(s: &str) -> Result<DateTime<Utc>, Error> {
    DateTime::parse_from_rfc3339(s)
        .map(|v| v.to_utc())
        .map_err(|_| Error::Unavailable)
}

pub(super) async fn add(
    db: &mut SqliteConnection,
    id: &str,
    email: &str,
    profile: &mut Value,
) -> Result<(), Error> {
    let records: Vec<Record> = sqlx::query_as(
        "SELECT provider_key,subject,display_email,verified_at,sort_time FROM profile_email_identities p WHERE user_id=?1
         AND (login_identity=0 OR EXISTS(SELECT 1 FROM email_login_identities l WHERE l.identity_id=p.identity_id AND l.user_id=p.user_id))
         UNION ALL SELECT 'email',subject,'',verified_at,verified_at FROM email_login_identities l WHERE user_id=?1
         AND NOT EXISTS(SELECT 1 FROM profile_email_identities p WHERE p.identity_id=l.identity_id AND p.user_id=l.user_id)")
        .bind(id).fetch_all(db).await?;
    let count = records.len();
    let mut dated = Vec::with_capacity(count);
    for r in records {
        dated.push((r.sort_time.as_deref().map(timestamp).transpose()?, r));
    }
    dated.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.provider_key.cmp(&y.provider_key)));
    let primary = dated.first().map(|(_, r)| r);
    let bound = primary.is_some() || ordinary(email);
    let mut summary = json!({"provider":"email","bound":bound,"bound_count":count.max(usize::from(bound)),"can_bind":false,"can_unbind":false,"note_key":"profile.authBindings.notes.emailManagedFromProfile","note":"Primary account email is managed from the profile form."});
    if bound {
        let mut display = email.trim();
        let mut provider = "email";
        if let Some(r) = primary {
            provider = &r.provider_key;
            let candidate = if r.display_email.is_empty() {
                &r.subject
            } else {
                &r.display_email
            };
            display = if ordinary(candidate) {
                candidate
            } else if ordinary(email) {
                email.trim()
            } else {
                provider
            };
            if let Some(raw) = &r.verified_at {
                summary["verified_at"] = timestamp(raw)?
                    .to_rfc3339_opts(SecondsFormat::AutoSi, true)
                    .into();
            }
        }
        summary["display_name"] = display.into();
        summary["subject_hint"] = mask(display).into();
        summary["provider_key"] = provider.into();
    }
    profile["email_bound"] = bound.into();
    for field in ["identities", "auth_bindings", "identity_bindings"] {
        profile[field]["email"] = summary.clone();
    }
    Ok(())
}

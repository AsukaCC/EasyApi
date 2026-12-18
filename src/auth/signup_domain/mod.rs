use super::signup_email::SignupEmailError;
use sqlx::SqliteConnection;
use std::{collections::HashSet, net::IpAddr, sync::LazyLock};

static RULES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("rules.txt").lines().collect());

fn quota_domain(domain: &str) -> &str {
    if domain.starts_with('.') || domain.contains("..") || domain.parse::<IpAddr>().is_ok() {
        return domain;
    }
    // Visit suffixes longest first. An exception includes its first label in
    // the registrable domain; for a normal or wildcard rule add one label.
    let mut parent = domain;
    let mut suffix = domain;
    loop {
        if RULES.contains(format!("!{suffix}").as_str()) {
            return suffix;
        }
        let tail = suffix.split_once('.').map(|(_, tail)| tail);
        if tail.is_none()
            || RULES.contains(suffix)
            || tail.is_some_and(|tail| RULES.contains(format!("*.{tail}").as_str()))
        {
            return parent;
        }
        parent = suffix;
        suffix = tail.expect("non-final suffix");
    }
}

fn allowed(domain: &str, rule: &str) -> bool {
    match rule.strip_prefix("*.") {
        Some(base) => {
            domain == base
                || domain
                    .strip_suffix(base)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        }
        None => rule.strip_prefix('@') == Some(domain),
    }
}

pub(super) async fn check(
    db: &mut SqliteConnection,
    address: &str,
) -> Result<(), SignupEmailError> {
    check_suffix(db, address, true).await
}

pub(super) async fn check_suffix(
    db: &mut SqliteConnection,
    address: &str,
    allow_registration_quota: bool,
) -> Result<(), SignupEmailError> {
    let policy = crate::settings::registration_policy(db, false)
        .await
        .map_err(|_| SignupEmailError::Unavailable)?;
    let list = policy.registration_email_suffix_whitelist;
    if list.is_empty() {
        return Ok(());
    }
    let domain = address
        .split_once('@')
        .filter(|(local, domain)| !local.is_empty() && !domain.contains('@'))
        .map(|(_, domain)| domain.trim_end_matches('.'))
        .unwrap_or("");
    if list.iter().any(|rule| allowed(domain, rule)) {
        return Ok(());
    }
    if domain.is_empty()
        || !allow_registration_quota
        || !policy.registration_email_domain_quota_enabled
    {
        return Err(SignupEmailError::Suffix(list));
    }
    let base = quota_domain(domain);
    // Compare suffixes literally so SQL wildcard characters in a stored or
    // submitted address cannot match an unrelated domain.
    let taken:bool=sqlx::query_scalar(
        "WITH domains(host) AS (
            SELECT substr(addr,instr(addr,'@')+1) FROM (
                SELECT rtrim(lower(trim(email)),'.') AS addr FROM users WHERE deleted_at IS NULL
            ) WHERE instr(addr,'@')>0
         ) SELECT EXISTS(SELECT 1 FROM domains WHERE host=?1 OR substr(host,-length(?1)-1)='.'||?1)"
    ).bind(base).fetch_one(db).await?;
    if taken {
        return Err(SignupEmailError::DomainLimit);
    }
    Ok(())
}

use super::Row;
use crate::accounts::openai_claims::{Claims, decode};

pub(super) fn enrich(row: &mut Row) -> bool {
    if !row.platform.trim().eq_ignore_ascii_case("openai")
        || !row.kind.eq_ignore_ascii_case("oauth")
    {
        return false;
    }
    let Some(claims) = row
        .credentials
        .get("id_token")
        .and_then(|v| v.as_str())
        .and_then(decode::<Claims>)
    else {
        return false;
    };
    let mut changed = false;
    for (field, value) in claims.fields() {
        if let Some(value) = value.filter(|s| !s.is_empty())
            && row
                .credentials
                .get(field)
                .and_then(|v| v.as_str())
                .is_none_or(str::is_empty)
        {
            row.credentials.insert(field.into(), value.into());
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde_json::json;

    #[test]
    fn expired_backup_claims_fill_gaps_and_preserve_existing_values() {
        let claims = json!({"exp":1,"email":"from-token@example.test","https://api.openai.com/auth":{
            "chatgpt_account_id":"fixture-account","chatgpt_user_id":"fixture-user","chatgpt_plan_type":"team",
            "organizations":[{"id":"first"},{"id":"default","is_default":true}]}});
        let token = format!(
            "fixture.{}.fixture",
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let mut row: Row =
            serde_json::from_value(json!({"name":"fixture","platform":"openai","type":"oauth",
            "credentials":{"id_token":token,"email":"saved@example.test","plan_type":""}}))
            .unwrap();
        assert!(enrich(&mut row));
        assert_eq!(row.credentials["email"], "saved@example.test");
        assert_eq!(row.credentials["plan_type"], "team");
        assert_eq!(row.credentials["chatgpt_account_id"], "fixture-account");
        assert_eq!(row.credentials["chatgpt_user_id"], "fixture-user");
        assert_eq!(row.credentials["organization_id"], "default");
        assert!(!enrich(&mut row));
    }
}

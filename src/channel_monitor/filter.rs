use super::{
    Error,
    window::{Coverage, Window},
};
use serde_json::{Value, json};
use sqlx::{Arguments, sqlite::SqliteArguments};

pub(super) const DISPLAY_MODEL: &str = r#"CASE WHEN trim(m.model)='' THEN '__other__'
             WHEN coalesce(json_array_length(p.value,'$.models'),0)=0 OR trim(m.model) IN
                  (SELECT value FROM json_each(p.value,'$.models')) THEN trim(m.model)
             ELSE '__other__' END"#;
pub(super) const PLATFORM_GROUP: &str = r#"
    AND p.value->>'enabled' AND p.value->>'platform'=m.platform
    AND (json_array_length(?5)=0 OR m.platform IN (SELECT value FROM json_each(?5)))
    AND (json_array_length(?4,'$.group_ids')=0 OR m.group_id IN (SELECT value FROM json_each(?4,'$.group_ids')))
    AND (json_array_length(?6)=0 OR m.group_id IN (SELECT value FROM json_each(?6)))"#;

pub(super) fn scope() -> String {
    format!(
        "CROSS JOIN json_each(?4,'$.platforms') p
        WHERE m.bucket_seconds=?1 AND m.bucket_us>=?2 AND m.bucket_us<?3 {PLATFORM_GROUP}
        AND (json_array_length(?7)=0 OR {DISPLAY_MODEL} IN (SELECT value FROM json_each(?7)))"
    )
}

pub(super) fn bindings(
    w: &Window,
    coverage: &Coverage,
    cfg: &Value,
) -> Result<SqliteArguments<'static>, Error> {
    let mut args = SqliteArguments::default();
    for n in [w.resolution, coverage.start, coverage.end] {
        args.add(n).map_err(|_| Error::Storage)?;
    }
    for v in [
        cfg.to_string(),
        json!(w.platforms).to_string(),
        json!(w.groups).to_string(),
        json!(w.models).to_string(),
    ] {
        args.add(v).map_err(|_| Error::Storage)?;
    }
    Ok(args)
}

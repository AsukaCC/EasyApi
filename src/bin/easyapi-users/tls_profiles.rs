use super::receipt_table::ReceiptTable;

pub(super) const TABLE: ReceiptTable = ReceiptTable {
    name: "tls_fingerprint_profiles",
    frame: "tls-profile",
    schema_error: "unexpected TLS profile schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("name", "name", "varchar", false),
        ("description", "description", "text", true),
        ("enable_grease", "enable_grease", "bool", false),
        ("cipher_suites", "cipher_suites", "jsonb", true),
        ("curves", "curves", "jsonb", true),
        ("point_formats", "point_formats", "jsonb", true),
        (
            "signature_algorithms",
            "signature_algorithms",
            "jsonb",
            true,
        ),
        ("alpn_protocols", "alpn_protocols", "jsonb", true),
        ("supported_versions", "supported_versions", "jsonb", true),
        ("key_share_groups", "key_share_groups", "jsonb", true),
        ("psk_modes", "psk_modes", "jsonb", true),
        ("extensions", "extensions", "jsonb", true),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};

// Count saved selections, including dormant settings. Only aggregate numbers leave PostgreSQL.
#[derive(serde::Serialize, sqlx::FromRow)]
pub(super) struct ReferenceCounts {
    accounts_with_selection_field: i64,
    matched: i64,
    missing: i64,
    random: i64,
    unset: i64,
    invalid_type: i64,
}

pub(super) async fn account_references(
    pg: &mut sqlx::PgConnection,
) -> anyhow::Result<ReferenceCounts> {
    Ok(sqlx::query_as(
        "WITH selections AS (
            SELECT jsonb_typeof(extra->'tls_fingerprint_profile_id') AS kind,
                regexp_replace(extra->>'tls_fingerprint_profile_id', '^[[:space:]]+|[[:space:]]+$', '', 'g') AS selected
            FROM public.accounts WHERE deleted_at IS NULL AND jsonb_typeof(extra)='object'
              AND extra ? 'tls_fingerprint_profile_id'
        )
        SELECT count(*) AS accounts_with_selection_field,
            count(*) FILTER (WHERE p.id IS NOT NULL) AS matched,
            count(*) FILTER (WHERE kind='string' AND selected NOT IN ('','random') AND p.id IS NULL) AS missing,
            count(*) FILTER (WHERE kind='string' AND selected='random') AS random,
            count(*) FILTER (WHERE kind='null' OR kind='string' AND selected='') AS unset,
            count(*) FILTER (WHERE kind NOT IN ('null','string')) AS invalid_type
        FROM selections LEFT JOIN public.tls_fingerprint_profiles p ON kind='string' AND selected=p.id::text"
    ).fetch_one(pg).await?)
}

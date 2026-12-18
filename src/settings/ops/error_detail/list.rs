use super::{
    filter::{Filter, View},
    *,
};
use crate::auth::scoped::ScopedPermission::OpsErrorsRead;
use crate::usage_history::ListParams;
use axum::{Extension, extract::RawQuery};

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/ops/errors",
            get(list).layer(Extension(View::Legacy)),
        )
        .route(
            "/api/v1/admin/ops/request-errors",
            get(list).layer(Extension(View::Request)),
        )
        .route(
            "/api/v1/admin/ops/upstream-errors",
            get(list).layer(Extension(View::Provider)),
        )
        .route(
            "/api/v1/admin/ops/request-errors/{id}/upstream-errors",
            get(correlated),
        )
}

fn page(items: Vec<Value>, total: i64, page: i64, size: i64) -> Response {
    ok(json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total/size)+i64::from(total%size!=0)).max(1)})).into_response()
}

async fn listing(
    db: &mut sqlx::SqliteConnection,
    params: &ListParams<'_>,
    view: View,
    link: Option<(&'static str, String)>,
) -> Result<Response, Error> {
    let filter = match Filter::parse(params, view, link) {
        Ok(f) => f,
        Err(msg) => return Ok(bad(msg)),
    };
    let missing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_error_manifest m WHERE m.source_rows>0
        AND NOT EXISTS(SELECT 1 FROM ops_error_detail_manifest d WHERE d.source_id=m.source_id))",
    )
    .fetch_one(&mut *db)
    .await?;
    if missing {
        return Ok(incomplete());
    }
    let total = filter
        .query(true, false)
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let detailed = view == View::Correlated
        && matches!(
            params
                .raw("include_detail")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
    let records = filter
        .query(false, detailed)
        .build_query_as::<Row>()
        .fetch_all(db)
        .await?;
    let items = records
        .into_iter()
        .map(|row| row.output(detailed))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(page(items, total, filter.page, filter.size))
}

async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    Extension(view): Extension<View>,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(r) = authorize(&store, &credential, &mut tx, OpsErrorsRead, false).await? {
        return Ok(r);
    }
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let result = listing(&mut tx, &params, view, None).await?;
    tx.commit().await?;
    Ok(result)
}

async fn correlated(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw_id): Path<String>,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(r) = authorize(&store, &credential, &mut tx, OpsErrorsRead, false).await? {
        return Ok(r);
    }
    let Some(id) = super::super::parse_id(&raw_id) else {
        return Ok(bad("Invalid error id"));
    };
    let Some(record) = load(&mut tx, &id).await? else {
        return absent(&mut tx, &id).await;
    };
    let link = [
        ("request_id", "e.record->>'$.request_id'="),
        ("client_request_id", "e.record->>'$.client_request_id'="),
    ]
    .into_iter()
    .find_map(|(key, expr)| {
        Some((expr, record[key].as_str()?.trim().to_owned())).filter(|(_, v)| !v.is_empty())
    });
    let result = if link.is_some() {
        listing(
            &mut tx,
            &ListParams::parse(raw.as_deref().unwrap_or("")),
            View::Correlated,
            link,
        )
        .await?
    } else {
        page(vec![], 0, 1, 10)
    };
    tx.commit().await?;
    Ok(result)
}

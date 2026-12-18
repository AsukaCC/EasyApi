use super::stage::{MAX_ROW, Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{PgConnection, SqliteConnection};
use zeroize::Zeroizing;

#[derive(PartialEq, serde::Deserialize, sqlx::FromRow)]
struct Route {
    id: String,
    group_id: String,
    public_model: String,
    match_type: String,
    target_platform: String,
    upstream_model: String,
    endpoint: String,
    priority: i32,
    enabled: bool,
    notes: Option<String>,
    created_at_us: i64,
    updated_at_us: i64,
    deleted_at: Option<i64>,
}

impl Stage {
    pub(super) async fn collect_routes(&mut self, db: &mut PgConnection) -> Result<i64> {
        let shape:bool=sqlx::query_scalar("SELECT count(*)=13 FROM information_schema.columns WHERE table_schema='public' AND table_name='composite_model_routes' AND ((column_name IN ('id','group_id') AND data_type='uuid') OR (column_name IN ('public_model','match_type','target_platform','upstream_model','endpoint') AND data_type='character varying') OR (column_name='priority' AND data_type='integer') OR (column_name='enabled' AND data_type='boolean') OR (column_name='notes' AND data_type='text') OR (column_name IN ('created_at','updated_at','deleted_at') AND data_type='timestamp with time zone'))").fetch_one(&mut *db).await.context("cannot inspect composite route types")?;
        ensure!(shape, "unsupported composite route schema");
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.composite_model_routes")
            .fetch_one(&mut *db)
            .await?;
        let mut rows=sqlx::query_scalar::<_,Option<String>>("SELECT CASE WHEN octet_length(to_jsonb(r)::text)<=$1 THEN to_jsonb(r)::text END FROM (SELECT id,group_id,public_model,match_type,target_platform,upstream_model,endpoint,priority,enabled,notes,(extract(epoch FROM created_at)*1000000)::bigint AS created_at_us,(extract(epoch FROM updated_at)*1000000)::bigint AS updated_at_us,(extract(epoch FROM deleted_at)*1000000)::bigint AS deleted_at FROM public.composite_model_routes) r ORDER BY id").bind(MAX_ROW as i64).fetch(db);
        let mut n = 0;
        while let Some(row) = rows
            .try_next()
            .await
            .context("cannot read source composite route")?
        {
            let raw = Zeroizing::new(row.context("composite route exceeds size bound")?);
            self.write_frame(&format!("composite-route:{n}"), raw.as_bytes())?;
            n += 1;
        }
        ensure!(n == count, "source composite route count mismatch");
        self.route_count = Some(n);
        Ok(n)
    }
    pub(super) async fn copy_routes(&mut self, db: &mut SqliteConnection) -> Result<()> {
        let n = self
            .route_count
            .context("missing source composite route snapshot")?;
        for i in 0..n {
            let raw = self.read_frame(&format!("composite-route:{i}"))?;
            let r: Route = serde_json::from_slice(&raw).context("invalid composite route")?;
            sqlx::query("INSERT INTO composite_model_routes(id,group_id,public_model,match_type,target_platform,upstream_model,endpoint,priority,enabled,notes,created_at_us,updated_at_us,deleted_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(&r.id).bind(&r.group_id).bind(&r.public_model).bind(&r.match_type).bind(&r.target_platform).bind(&r.upstream_model).bind(&r.endpoint).bind(r.priority).bind(r.enabled).bind(&r.notes).bind(r.created_at_us).bind(r.updated_at_us).bind(r.deleted_at).execute(&mut *db).await.context("cannot project composite route")?;
            let copy: Route = sqlx::query_as("SELECT * FROM composite_model_routes WHERE id=?")
                .bind(&r.id)
                .fetch_one(&mut *db)
                .await?;
            ensure!(copy == r, "composite route reconciliation failed");
        }
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM composite_model_routes")
            .fetch_one(&mut *db)
            .await?;
        ensure!(n == total, "candidate composite route count mismatch");
        sqlx::query("INSERT INTO legacy_composite_route_manifest(singleton,source_id,source_rows) VALUES(1,?,?)").bind(&self.source).bind(n).execute(db).await?;
        Ok(())
    }
}

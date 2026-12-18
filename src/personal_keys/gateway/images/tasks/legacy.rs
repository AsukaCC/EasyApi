use super::{crypto, domain};
use crate::{Store, legacy_image_task::LegacyImageTask};
use anyhow::{Context, Result, ensure};
use sqlx::SqliteConnection;

impl Store {
    /// Restore a source record to a private candidate. An empty payload_key
    /// denotes a candidate-owned SQLite envelope, never a source object to delete.
    pub async fn import_legacy_image_task(
        &self,
        db: &mut SqliteConnection,
        row: &LegacyImageTask,
        expiry_ms: i64,
        body: Option<&[u8]>,
        in_queue: bool,
    ) -> Result<bool> {
        row.validate(&row.id)?;
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM personal_keys WHERE id=? AND user_id=?)",
        )
        .bind(&row.api_key_id)
        .bind(&row.user_id)
        .fetch_one(&mut *db)
        .await?;
        ensure!(
            owned,
            "historical image task ownership differs from imported keys"
        );
        let schedulable = row.status == "queued"
            && row.attempt == 0
            && in_queue
            && body.is_some()
            && !row.endpoint.is_empty()
            && !row.platform.is_empty()
            && row.cancel_requested_at.is_none();
        let seal = |field, bytes: &[u8]| {
            crypto::seal_bytes(
                &self.1,
                &domain(&row.user_id, &row.api_key_id, &row.id, field),
                bytes,
            )
            .ok()
            .context("cannot protect historical image task")
        };
        let result = if row.status == "completed" {
            row.result.as_ref()
        } else {
            row.error.as_ref()
        };
        let response = result
            .map(|v| seal("response", &serde_json::to_vec(v)?))
            .transpose()?;
        sqlx::query("INSERT INTO image_tasks(id,user_id,key_id,platform,endpoint,legacy_endpoint_absent,content_type,payload_key,status,attempt,due,http_status,response,created_at,completed_at,expires_at,legacy_expiry_ms,cancel_requested_at)
            VALUES(?,?,?,?,?,?,?,'',?,?,?,?,?,?,?,?,?,?)")
            .bind(&row.id).bind(&row.user_id).bind(&row.api_key_id).bind(&row.platform)
            .bind(if row.endpoint.is_empty(){"generations"}else{&row.endpoint}).bind(row.endpoint.is_empty())
            .bind(&row.content_type).bind(&row.status).bind(row.attempt).bind(if schedulable{0}else{i64::MAX})
            .bind(row.http_status.filter(|c|*c!=0)).bind(response).bind(row.created_at).bind(row.completed_at)
            .bind(row.expires_at).bind(expiry_ms).bind(row.cancel_requested_at).execute(&mut *db).await
            .context("conflicting historical image task")?;
        if let Some(body) = body {
            sqlx::query("INSERT INTO legacy_image_requests(task_id,envelope) VALUES(?,?)")
                .bind(&row.id)
                .bind(seal("request", body)?)
                .execute(&mut *db)
                .await?;
        }
        // Round-trip encrypted fields before the enclosing candidate transaction commits.
        let (stored,request):(Option<Vec<u8>>,Option<Vec<u8>>)=sqlx::query_as("SELECT t.response,r.envelope FROM image_tasks t LEFT JOIN legacy_image_requests r ON t.id=r.task_id WHERE t.id=? AND t.user_id=? AND t.key_id=? AND t.status=? AND t.retention_ms=?")
            .bind(&row.id).bind(&row.user_id).bind(&row.api_key_id).bind(&row.status).bind(expiry_ms).fetch_one(db).await?;
        let open = |field, blob: Vec<u8>| {
            crypto::open_bytes(
                &self.1,
                &domain(&row.user_id, &row.api_key_id, &row.id, field),
                &blob,
            )
            .map(zeroize::Zeroizing::new)
            .ok()
            .context("cannot verify historical image task")
        };
        let decoded = stored.map(|b| open("response", b)).transpose()?;
        let actual: Option<serde_json::Value> = decoded
            .as_ref()
            .map(|b| serde_json::from_slice(b))
            .transpose()?;
        ensure!(
            actual.as_ref() == result
                && request
                    .map(|b| open("request", b))
                    .transpose()?
                    .as_ref()
                    .map(|b| b.as_slice())
                    == body,
            "historical image task readback differs"
        );
        Ok(schedulable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn queued_and_inflight_images_keep_distinct_dispatch_and_retention() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open(&tmp.path().join("db")).await.unwrap();
        let mut db = store.0.acquire().await.unwrap();
        let user = "10000000-0000-4000-8000-000000000001";
        let key = "10000000-0000-4000-8000-000000000002";
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'owner@example.test','fixture','user')")
            .bind(user).execute(&mut *db).await.unwrap();
        sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES(?,?,'fixture',zeroblob(32),zeroblob(48),'{}','fixture','fixture')")
            .bind(key).bind(user).execute(&mut *db).await.unwrap();
        let mut task: LegacyImageTask = serde_json::from_value(serde_json::json!({
            "id":"imgtask_00000000000000000000000000000001","user_id":user,"api_key_id":key,
            "status":"queued","platform":"openai","endpoint":"edits","created_at":100,"expires_at":200
        })).unwrap();
        let body = b"synthetic image request";
        let expiry = 300123;
        assert!(
            store
                .import_legacy_image_task(&mut db, &task, expiry, Some(body), true)
                .await
                .unwrap()
        );
        let (due,public_end,effective,blob):(i64,i64,i64,Vec<u8>)=sqlx::query_as("SELECT due,expires_at,retention_ms,envelope FROM image_tasks JOIN legacy_image_requests ON id=task_id WHERE id=?")
            .bind(&task.id).fetch_one(&mut *db).await.unwrap();
        assert_eq!((due, public_end, effective), (0, 200, expiry));
        assert!(!blob.windows(body.len()).any(|s| s == body));
        task.id = "imgtask_00000000000000000000000000000002".into();
        task.status = "processing".into();
        task.attempt = 1;
        assert!(
            !store
                .import_legacy_image_task(&mut db, &task, expiry, Some(body), true)
                .await
                .unwrap()
        );
        let due: i64 = sqlx::query_scalar("SELECT due FROM image_tasks WHERE id=?")
            .bind(&task.id)
            .fetch_one(&mut *db)
            .await
            .unwrap();
        assert_eq!(due, i64::MAX);
        task.id = "imgtask_00000000000000000000000000000003".into();
        task.user_id = "10000000-0000-4000-8000-000000000003".into();
        assert!(
            store
                .import_legacy_image_task(&mut db, &task, expiry, None, false)
                .await
                .is_err()
        );
        sqlx::query("DELETE FROM image_tasks")
            .execute(&mut *db)
            .await
            .unwrap();
        let retained: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_image_requests")
            .fetch_one(&mut *db)
            .await
            .unwrap();
        assert_eq!(retained, 0);
    }
}

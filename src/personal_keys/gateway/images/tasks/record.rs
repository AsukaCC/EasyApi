use super::*;

#[derive(sqlx::FromRow)]
pub(super) struct Task {
    pub id: String,
    pub user_id: String,
    pub key_id: String,
    pub platform: String,
    pub endpoint: String,
    pub content_type: String,
    pub peer: Option<String>,
    pub payload_key: String,
    pub detached: bool,
    pub legacy_endpoint_absent: bool,
    pub cancel_requested_at: Option<i64>,
    pub status: String,
    pub generation: i64,
    pub attempt: i32,
    pub lease: Option<String>,
    pub http_status: Option<u16>,
    pub response: Option<Vec<u8>>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub expires_at: i64,
}

pub(super) struct Payload<'a> {
    pub key: &'a str,
    pub content_type: &'a str,
    pub peer: Option<IpAddr>,
    pub detached: bool,
}

pub(super) async fn insert(
    g: &Gateway,
    owner: &Owner,
    id: &str,
    platform: &str,
    endpoint: &str,
    payload: &Payload<'_>,
) -> Result<(i64, i64)> {
    sqlx::query_as(
        "INSERT INTO image_tasks(id,user_id,key_id,platform,endpoint,content_type,peer,payload_key,detached)
         VALUES(?,?,?,?,?,?,?,?,?) RETURNING created_at,expires_at")
        .bind(id).bind(&owner.user).bind(&owner.key).bind(platform).bind(endpoint)
        .bind(payload.content_type).bind(payload.peer.map(|ip|ip.to_string())).bind(payload.key).bind(payload.detached)
        .fetch_one(&g.store.0).await.map_err(|_|offline())
}

impl Task {
    pub(super) async fn cancel(&self, g: &Gateway) -> Result<Self> {
        sqlx::query_as(
            "UPDATE image_tasks SET status='canceled',lease=NULL,http_status=409,completed_at=unixepoch(),cancel_requested_at=unixepoch(),legacy_expiry_ms=CAST(unixepoch('subsec')*1000 AS INTEGER)+86400000
             WHERE id=? AND generation=? AND status IN ('queued','processing') RETURNING *")
            .bind(&self.id).bind(self.generation).fetch_optional(&g.store.0).await.map_err(|_|offline())?.ok_or_else(not_retryable)
    }
    pub(super) async fn delete(&self, g: &Gateway) -> Result<()> {
        let affected =
            sqlx::query("DELETE FROM image_tasks WHERE id=? AND generation=? AND status=?")
                .bind(&self.id)
                .bind(self.generation)
                .bind(&self.status)
                .execute(&g.store.0)
                .await
                .map_err(|_| offline())?
                .rows_affected();
        if affected == 0 {
            return Err(not_retryable());
        }
        Ok(())
    }
    pub(super) async fn retry(&self, g: &Gateway, payload: &Payload<'_>) -> Result<Option<Self>> {
        sqlx::query_as(
            "UPDATE image_tasks SET status='queued',generation=generation+1,attempt=0,due=0,lease=NULL,
             completed_at=NULL,http_status=NULL,response=NULL,cancel_requested_at=NULL,legacy_expiry_ms=NULL,expires_at=unixepoch()+86400,
             payload_key=?,content_type=?,detached=?,peer=?
             WHERE id=? AND generation=? AND status IN ('failed','canceled') AND retention_ms>CAST(unixepoch('subsec')*1000 AS INTEGER) RETURNING *")
            .bind(payload.key).bind(payload.content_type).bind(payload.detached).bind(payload.peer.map(|ip|ip.to_string()))
            .bind(&self.id).bind(self.generation).fetch_optional(&g.store.0).await.map_err(|_|offline())
    }

    pub(super) async fn owned(g: &Gateway, owner: &Owner, id: &str) -> Result<Self> {
        sqlx::query_as("SELECT * FROM image_tasks WHERE id=? AND user_id=? AND key_id=? AND retention_ms>CAST(unixepoch('subsec')*1000 AS INTEGER)")
            .bind(id).bind(&owner.user).bind(&owner.key).fetch_optional(&g.store.0).await.map_err(|_| offline())?.ok_or_else(missing)
    }
    pub(super) fn active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "processing")
    }
    pub(super) fn public(&self, g: &Gateway) -> Result<Value> {
        let status = if self.detached && self.status == "queued" {
            "processing"
        } else {
            &self.status
        };
        let mut doc = json!({"id":self.id,"task_id":self.id,"object":"image.generation.task","status":status,
            "created_at":self.created_at,"expires_at":self.expires_at});
        if !self.platform.is_empty() {
            doc["platform"] = self.platform.clone().into();
        }
        if !self.legacy_endpoint_absent {
            doc["endpoint"] = self.endpoint.clone().into();
        }
        if let Some(time) = self.cancel_requested_at {
            doc["cancel_requested_at"] = time.into();
        }
        if self.attempt > 0 && !self.detached {
            doc["attempt"] = self.attempt.into();
        }
        if let Some(code) = self.http_status {
            doc["http_status"] = code.into();
        }
        if let Some(time) = self.completed_at {
            doc["completed_at"] = time.into();
        }
        if self.status == "canceled" {
            if self.cancel_requested_at.is_none() {
                doc["cancel_requested_at"] = doc["completed_at"].clone();
            }
            doc["error"] =
                json!({"type":"canceled","message":"image generation task was canceled"});
        }
        if let Some(blob) = &self.response {
            let bytes = self.open(g, "response", blob)?;
            let result: Value = serde_json::from_slice(&bytes).map_err(|_| offline())?;
            if self.status == "completed" {
                if let Some(url) = result["data"][0]["url"]
                    .as_str()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                {
                    doc["image_url"] = url.into();
                }
                doc["result"] = result;
            } else {
                doc["error"] = result;
            }
        }
        Ok(doc)
    }
    pub(super) fn open(&self, g: &Gateway, field: &str, blob: &[u8]) -> Result<Vec<u8>> {
        crypto::open_bytes(
            &g.store.1,
            &domain(&self.user_id, &self.key_id, &self.id, field),
            blob,
        )
        .map_err(|_| offline())
    }
    pub(super) fn seal_result(&self, g: &Gateway, result: &Value) -> Result<Vec<u8>> {
        crypto::seal_bytes(
            &g.store.1,
            &domain(&self.user_id, &self.key_id, &self.id, "response"),
            &serde_json::to_vec(result)?,
        )
        .map_err(|_| offline())
    }
    pub(super) async fn body(&self, g: &Gateway, storage: Option<&Artifacts>) -> Result<Bytes> {
        if self.payload_key.is_empty() {
            let blob: Vec<u8> =
                sqlx::query_scalar("SELECT envelope FROM legacy_image_requests WHERE task_id=?")
                    .bind(&self.id)
                    .fetch_optional(&g.store.0)
                    .await
                    .map_err(|_| offline())?
                    .ok_or_else(offline)?;
            return Ok(self.open(g, "request", &blob)?.into());
        }
        if let Some(bytes) = g.image_tasks.cached(&self.payload_key) {
            return Ok(bytes);
        }
        let limit = g
            .store
            .8
            .max_body_size
            .unwrap_or(256 << 20)
            .saturating_add(40);
        let blob = storage
            .ok_or_else(offline)?
            .get(&self.payload_key, limit)
            .await
            .map_err(|_| offline())?;
        Ok(self.open(g, "request", &blob)?.into())
    }
}
pub(super) fn domain(user: &str, key: &str, id: &str, field: &str) -> Vec<u8> {
    format!("EasyApi/image-task/v1\0{user}\0{key}\0{id}\0{field}").into_bytes()
}

//! Fixed upstream Redis record used by the offline candidate importer.
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub struct LegacyImageTask {
    pub id: String,
    pub user_id: String,
    pub api_key_id: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub payload_key: String,
    #[serde(default)]
    pub attempt: i32,
    pub cancel_requested_at: Option<i64>,
    pub status: String,
    pub http_status: Option<u16>,
    pub result: Option<Value>,
    pub error: Option<Value>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub expires_at: i64,
}

pub fn valid_id(id: &str) -> bool {
    id.strip_prefix("imgtask_").is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

impl LegacyImageTask {
    pub fn object_id(&self) -> Result<Option<&str>> {
        if self.payload_key.is_empty() {
            return Ok(None);
        }
        let id = self
            .payload_key
            .strip_prefix("image-tasks/")
            .and_then(|s| s.strip_suffix("/request"));
        ensure!(
            id.is_some_and(valid_id),
            "invalid legacy image request object key"
        );
        Ok(id)
    }

    pub fn validate(&self, id: &str) -> Result<()> {
        ensure!(
            self.id == id && valid_id(id),
            "invalid legacy image identity"
        );
        for owner in [&self.user_id, &self.api_key_id] {
            ensure!(
                uuid::Uuid::parse_str(owner).is_ok_and(|u| !u.is_nil() && u.to_string() == *owner),
                "invalid legacy image owner"
            );
        }
        ensure!(
            matches!(
                self.status.as_str(),
                "queued" | "processing" | "completed" | "failed" | "canceled"
            ) && matches!(self.endpoint.as_str(), "" | "generations" | "edits")
                && matches!(self.platform.as_str(), "" | "openai" | "grok")
                && self.attempt >= 0
                && self.created_at > 0
                && self.expires_at >= self.created_at,
            "invalid legacy image task fields"
        );
        self.object_id()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_key_is_independent_of_task_id_and_confined_to_request_namespace() {
        let mut row: LegacyImageTask = serde_json::from_value(serde_json::json!({
            "id":"imgtask_00000000000000000000000000000001",
            "user_id":"10000000-0000-4000-8000-000000000001",
            "api_key_id":"10000000-0000-4000-8000-000000000002",
            "status":"queued","created_at":1,"expires_at":2,
            "payload_key":"image-tasks/imgtask_00000000000000000000000000000002/request"}))
        .unwrap();
        row.validate(&row.id).unwrap();
        assert_ne!(row.object_id().unwrap(), Some(row.id.as_str()));
        row.payload_key = "image-tasks/../../request".into();
        assert!(row.validate(&row.id).is_err());
    }
}

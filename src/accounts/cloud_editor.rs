use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CloudEditor {
    Vertex,
    Bedrock,
}

impl CloudEditor {
    pub fn for_account(platform: &str, kind: &str) -> Option<Self> {
        match (platform, kind) {
            ("anthropic" | "gemini", "service_account") => Some(Self::Vertex),
            ("anthropic", "bedrock") => Some(Self::Bedrock),
            _ => None,
        }
    }

    // Only expose the shapes used by the original service-account editor.
    // Old credentials may contain additional, private children on unrecognized shapes.
    pub fn field(self, key: &str, value: &Value) -> Option<bool> {
        Some(match key {
            "auth_mode" => value.is_string(),
            "project_id" | "client_email" | "tier_id" | "location" | "vertex_location"
                if self == Self::Vertex =>
            {
                value.is_string()
            }
            "vertex_model_locations" if self == Self::Vertex => super::dto::model_map(value),
            "aws_region" | "aws_access_key_id" | "aws_force_global" if self == Self::Bedrock => {
                value.is_string()
            }
            "pool_mode" if self == Self::Bedrock => value.is_boolean(),
            "pool_mode_retry_count" if self == Self::Bedrock => {
                value.is_number() || value.is_string()
            }
            "pool_mode_retry_status_codes" if self == Self::Bedrock => value
                .as_array()
                .is_some_and(|v| v.iter().all(|entry| entry.is_number() || entry.is_string())),
            _ => return None,
        })
    }
}

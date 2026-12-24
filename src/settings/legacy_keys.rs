//! Keys for offline import and reconciliation. These settings are not live
//! controls. The last two groups match the CHECK constraints in 0279 and 0280.
impl crate::Store {
    pub fn openai_scheduler_weight_keys() -> [&'static str; 10] {
        [
            "openai_advanced_scheduler_weight_priority",
            "openai_advanced_scheduler_weight_load",
            "openai_advanced_scheduler_weight_queue",
            "openai_advanced_scheduler_weight_error_rate",
            "openai_advanced_scheduler_weight_ttft",
            "openai_advanced_scheduler_weight_reset",
            "openai_advanced_scheduler_weight_quota_headroom",
            "openai_advanced_scheduler_weight_upstream_cost",
            "openai_advanced_scheduler_weight_previous_response",
            "openai_advanced_scheduler_weight_session_sticky",
        ]
    }
    pub const MODEL_FALLBACK_KEYS: [&'static str; 3] = [
        "enable_model_fallback",
        "fallback_model_anthropic",
        "fallback_model_openai",
    ];
    pub const ANTHROPIC_GATEWAY_KEYS: [&'static str; 6] = [
        Self::ANTHROPIC_CACHE_TTL_SETTING,
        "min_claude_code_version",
        "max_claude_code_version",
        "claude_code_client_version",
        "claude_code_client_version_synced",
        "claude_code_version_auto_sync_enabled",
    ];
    pub const LOGIN_AGREEMENT_KEYS: [&'static str; 4] = [
        "login_agreement_enabled",
        "login_agreement_mode",
        "login_agreement_updated_at",
        "login_agreement_documents",
    ];
    pub const MODEL_PLAZA_KEYS: [&'static str; 4] = [
        "model_plaza_enabled",
        "model_plaza_user_visible",
        "model_plaza_require_auth",
        "model_plaza_description",
    ];
}

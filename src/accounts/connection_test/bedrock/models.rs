// Alias table from the pinned backend/internal/domain/constants.go.
pub(super) fn legacy_alias(name: &str) -> &str {
    match name {
        "claude-fable-5-2" => "anthropic.claude-fable-5-2",
        "claude-mythos-5-2" => "anthropic.claude-mythos-5-2",
        "claude-fable-5-1" => "anthropic.claude-fable-5-1",
        "claude-fable-5" => "anthropic.claude-fable-5",
        "claude-opus-5" => "us.anthropic.claude-opus-5-v1",
        "claude-opus-4-8" => "us.anthropic.claude-opus-4-8-v1",
        "claude-opus-4-7" => "us.anthropic.claude-opus-4-7-v1",
        "claude-opus-4-6-thinking" | "claude-opus-4-6" => "us.anthropic.claude-opus-4-6-v1",
        "claude-opus-4-5-thinking" | "claude-opus-4-5-20251101" => {
            "us.anthropic.claude-opus-4-5-20251101-v1:0"
        }
        "claude-opus-4-1" => "us.anthropic.claude-opus-4-1-20250805-v1:0",
        "claude-opus-4-20250514" => "us.anthropic.claude-opus-4-20250514-v1:0",
        "claude-sonnet-5" => "us.anthropic.claude-sonnet-5-v1",
        "claude-sonnet-4-6-thinking" | "claude-sonnet-4-6" => "us.anthropic.claude-sonnet-4-6",
        "claude-sonnet-4-5" | "claude-sonnet-4-5-thinking" | "claude-sonnet-4-5-20250929" => {
            "us.anthropic.claude-sonnet-4-5-20250929-v1:0"
        }
        "claude-sonnet-4-20250514" => "us.anthropic.claude-sonnet-4-20250514-v1:0",
        "claude-haiku-4-5" | "claude-haiku-4-5-20251001" => {
            "us.anthropic.claude-haiku-4-5-20251001-v1:0"
        }
        _ => name,
    }
}

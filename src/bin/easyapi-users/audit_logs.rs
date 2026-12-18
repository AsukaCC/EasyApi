use super::receipt_table::ReceiptTable;

pub(super) const AUDIT_LOGS: ReceiptTable = ReceiptTable {
    name: "audit_logs",
    frame: "audit-log",
    schema_error: "unexpected management audit schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("created_at", "created_us", "timestamptz", false),
        ("actor_user_id", "actor_user_id", "uuid", true),
        ("actor_email", "actor_email", "varchar", false),
        ("actor_role", "actor_role", "varchar", false),
        ("auth_method", "auth_method", "varchar", false),
        ("credential_masked", "credential_masked", "varchar", false),
        ("action", "action", "varchar", false),
        ("method", "method", "varchar", false),
        ("path", "path", "varchar", false),
        ("request_id", "request_id", "varchar", false),
        ("client_ip", "client_ip", "varchar", false),
        ("user_agent", "user_agent", "varchar", false),
        ("request_body", "request_body", "text", false),
        ("status_code", "status_code", "int4", false),
        ("latency_ms", "latency_ms", "int8", false),
        ("extra", "extra", "jsonb", false),
    ],
};

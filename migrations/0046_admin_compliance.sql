-- Intentionally empty after install, candidate build or upgrade. Never infer consent from role.
CREATE TABLE admin_compliance_receipts (
    admin_user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version TEXT NOT NULL,
    document_zh TEXT NOT NULL,
    document_en TEXT NOT NULL,
    accepted_at_us INTEGER NOT NULL CHECK(accepted_at_us BETWEEN 1 AND 253402300799999999),
    ip_address TEXT,
    user_agent TEXT
) STRICT;

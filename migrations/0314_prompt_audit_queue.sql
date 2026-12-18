ALTER TABLE prompt_audit_jobs ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_audit_jobs ADD COLUMN claim_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_audit_jobs ADD COLUMN next_attempt_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_audit_jobs ADD COLUMN lease_at INTEGER;
ALTER TABLE prompt_audit_jobs ADD COLUMN last_error_code TEXT NOT NULL DEFAULT '';
CREATE INDEX prompt_audit_due ON prompt_audit_jobs(next_attempt_at,id) WHERE status IN ('queued','retry');
CREATE INDEX prompt_audit_leases ON prompt_audit_jobs(lease_at,id) WHERE status='processing';
CREATE TABLE prompt_audit_payloads (
    job_id TEXT PRIMARY KEY NOT NULL REFERENCES prompt_audit_jobs(id) ON DELETE CASCADE,
    ciphertext BLOB NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX prompt_audit_payload_expiry ON prompt_audit_payloads(expires_at);

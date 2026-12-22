-- Remove scanner credentials and expiring queue bodies when the worker retires.
DROP TABLE prompt_audit_payloads;
DROP TABLE prompt_audit_config;

-- Preserve historical event IDs and their original job relationships for reconciliation.
DROP INDEX prompt_audit_due;
DROP INDEX prompt_audit_leases;
DROP INDEX prompt_audit_jobs_status_time;
DROP INDEX prompt_audit_events_page;
DROP INDEX prompt_audit_events_group;
DROP INDEX prompt_audit_events_hash;
DROP INDEX prompt_audit_events_job;
ALTER TABLE prompt_audit_jobs RENAME TO archived_prompt_audit_jobs;
ALTER TABLE prompt_audit_job_origins RENAME TO archived_prompt_audit_job_origins;
ALTER TABLE prompt_audit_events RENAME TO archived_prompt_audit_events;

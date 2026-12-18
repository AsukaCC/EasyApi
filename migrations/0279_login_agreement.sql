CREATE TABLE login_agreement_settings (
    name TEXT PRIMARY KEY CHECK (name IN (
        'login_agreement_enabled', 'login_agreement_mode',
        'login_agreement_updated_at', 'login_agreement_documents'
    )),
    value TEXT NOT NULL
) STRICT;

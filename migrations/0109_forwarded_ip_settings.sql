CREATE TABLE forwarded_ip_settings (
    name TEXT PRIMARY KEY CHECK (name IN ('api_key_acl_trust_forwarded_ip', 'forwarded_client_ip_headers')),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TRIGGER create_native_forwarded_ip_settings AFTER INSERT ON installation
WHEN NEW.native_dispatch=1 BEGIN
    INSERT INTO forwarded_ip_settings VALUES ('api_key_acl_trust_forwarded_ip','true'),
                                             ('forwarded_client_ip_headers','[]');
END;

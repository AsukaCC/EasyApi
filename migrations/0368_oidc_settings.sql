-- Public login-button settings remain in panel_settings.
CREATE TABLE oidc_connect_settings (
    name TEXT PRIMARY KEY,
    envelope BLOB NOT NULL CHECK(length(envelope) >= 40)
) STRICT, WITHOUT ROWID;

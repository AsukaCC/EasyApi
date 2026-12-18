ALTER TABLE panel_settings ADD COLUMN oidc_connect_enabled INTEGER
    CHECK (oidc_connect_enabled IN (0, 1));
ALTER TABLE panel_settings ADD COLUMN oidc_connect_provider_name TEXT;

CREATE TABLE registration_settings (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TRIGGER create_native_registration_settings AFTER INSERT ON installation
WHEN NEW.native_dispatch=1 BEGIN
    INSERT INTO registration_settings(name,value) VALUES ('registration_enabled','true');
END;

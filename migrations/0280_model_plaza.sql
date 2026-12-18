CREATE TABLE model_plaza_settings (
    name TEXT PRIMARY KEY CHECK(name IN (
        'model_plaza_enabled','model_plaza_user_visible','model_plaza_require_auth','model_plaza_description'
    )),
    value TEXT NOT NULL
) STRICT;

ALTER TABLE auth_sessions ADD COLUMN refresh_enabled INTEGER NOT NULL DEFAULT 1 CHECK(refresh_enabled IN (0,1));

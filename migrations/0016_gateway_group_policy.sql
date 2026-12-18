ALTER TABLE panel_settings ADD COLUMN allow_ungrouped_key_scheduling INTEGER NOT NULL DEFAULT 0 CHECK(allow_ungrouped_key_scheduling IN (0,1));

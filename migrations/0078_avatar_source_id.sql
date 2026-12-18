ALTER TABLE user_avatars ADD COLUMN source_id TEXT;
CREATE UNIQUE INDEX user_avatars_source_id ON user_avatars(source_id) WHERE source_id IS NOT NULL;

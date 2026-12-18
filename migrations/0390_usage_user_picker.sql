-- Both archived and current users participate in the usage filter. Walk owners
-- in display order so the picker can stop at its thirtieth distinct match.
CREATE INDEX users_usage_picker_order ON users(email,id);

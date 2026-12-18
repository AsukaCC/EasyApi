-- A candidate local part for ASCII addresses. Rust checks the full inbox identity
-- and handles Unicode folding for the small set without an ASCII probe.
ALTER TABLE users ADD COLUMN signup_email_probe TEXT GENERATED ALWAYS AS (
    CASE WHEN length(email)=length(CAST(email AS BLOB)) THEN
        lower(replace(trim(substr(email,1,instr(replace(email,'+','@'),'@')-1),
            char(9,10,11,12,13,32)),'.',''))
    END
) VIRTUAL;
CREATE INDEX users_signup_email_probe ON users(signup_email_probe) WHERE deleted_at IS NULL;

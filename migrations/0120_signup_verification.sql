CREATE TABLE signup_verification_codes (
    address_key BLOB PRIMARY KEY CHECK(length(address_key)=32),
    code_mac BLOB NOT NULL CHECK(length(code_mac)=32),
    issued_us INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5)
) STRICT, WITHOUT ROWID;
CREATE INDEX signup_verification_issued ON signup_verification_codes(issued_us);

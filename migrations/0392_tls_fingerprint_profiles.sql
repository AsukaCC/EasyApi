CREATE TABLE tls_fingerprint_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE CHECK(length(name) BETWEEN 1 AND 100),
    description TEXT,
    enable_grease INTEGER NOT NULL DEFAULT 0 CHECK(enable_grease IN (0,1)),
    cipher_suites TEXT,
    curves TEXT,
    point_formats TEXT,
    signature_algorithms TEXT,
    alpn_protocols TEXT,
    supported_versions TEXT,
    key_share_groups TEXT,
    psk_modes TEXT,
    extensions TEXT,
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL
) STRICT;

CREATE VIEW tls_fingerprint_profile_documents AS
SELECT id, name, created_us, updated_us, json_object(
    'name',name,'description',description,'enable_grease',json(iif(enable_grease,'true','false')),
    'cipher_suites',json(coalesce(nullif(cipher_suites,'null'),'[]')),
    'curves',json(coalesce(nullif(curves,'null'),'[]')),
    'point_formats',json(coalesce(nullif(point_formats,'null'),'[]')),
    'signature_algorithms',json(coalesce(nullif(signature_algorithms,'null'),'[]')),
    'alpn_protocols',json(coalesce(nullif(alpn_protocols,'null'),'[]')),
    'supported_versions',json(coalesce(nullif(supported_versions,'null'),'[]')),
    'key_share_groups',json(coalesce(nullif(key_share_groups,'null'),'[]')),
    'psk_modes',json(coalesce(nullif(psk_modes,'null'),'[]')),
    'extensions',json(coalesce(nullif(extensions,'null'),'[]'))
) AS document FROM tls_fingerprint_profiles;

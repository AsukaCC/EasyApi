-- Historic v47 events can only have come from the administrator endpoint.
ALTER TABLE payment_order_archives ADD COLUMN actor_kind TEXT NOT NULL DEFAULT 'admin' CHECK(actor_kind IN ('admin','user'));
ALTER TABLE payment_order_archives DROP COLUMN operator;
ALTER TABLE payment_order_archives ADD COLUMN operator TEXT GENERATED ALWAYS AS (CASE actor_kind WHEN 'admin' THEN 'admin' ELSE 'user:' || actor_id END) VIRTUAL;

-- No row on upgrade: the old source's access policy cannot be inferred from its UI settings.
CREATE TABLE legacy_payment_access_policy (
  singleton INTEGER PRIMARY KEY REFERENCES legacy_payment_config(singleton) CHECK(singleton=1),
  source_id TEXT NOT NULL, admin_only INTEGER NOT NULL CHECK(admin_only IN (0,1))
) STRICT;

-- An absent manifest is distinct from a reconciled empty set of refund providers.
CREATE TABLE refund_provider_manifest (
  singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
  providers INTEGER NOT NULL CHECK(providers>=0), direct INTEGER NOT NULL CHECK(direct BETWEEN 0 AND providers)
) STRICT;
CREATE TABLE refund_provider_directory (
  id TEXT PRIMARY KEY NOT NULL, allow_user_refund INTEGER NOT NULL CHECK(allow_user_refund IN (0,1)),
  singleton INTEGER NOT NULL DEFAULT 1 REFERENCES refund_provider_manifest(singleton) CHECK(singleton=1)
) STRICT;

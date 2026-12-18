CREATE TABLE active_stripe_channels (
    id TEXT PRIMARY KEY NOT NULL REFERENCES managed_payment_providers(id) ON DELETE CASCADE,
    channel TEXT NOT NULL CHECK(json_valid(channel)),
    publishable_key TEXT NOT NULL
) STRICT;

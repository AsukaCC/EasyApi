-- A NULL policy follows the deployed OpenAI defaults; retaining the revision
-- after reset prevents a stale editor from overwriting a newer configuration.
CREATE TABLE openai_gateway_policy (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    revision INTEGER NOT NULL CHECK (revision >= 0),
    policy TEXT CHECK (policy IS NULL OR json_valid(policy))
);
INSERT INTO openai_gateway_policy(singleton, revision, policy) VALUES (1, 0, NULL);

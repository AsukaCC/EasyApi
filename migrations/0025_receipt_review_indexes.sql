-- Read-only keyset pages. No changes to settled or outstanding receipts.
CREATE INDEX message_review_pending ON message_calls(created_us DESC,id DESC) WHERE state<>'settled';
CREATE INDEX message_review_state ON message_calls(state,created_us DESC,id DESC);

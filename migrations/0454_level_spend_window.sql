-- The original projection copied 720 elapsed hours. A 30-calendar-day
-- window can reach further back when the UTC offset changes. Only verified
-- archived history supplies missing observations. Existing postings retain
-- their identity and exact amounts. This does not post wallet transactions.
INSERT INTO usage_cost_events(id,user_id,at_us,actual_cost)
SELECT h.id,h.user_id,h.measured_us,h.actual_cost
FROM legacy_usage_history h
WHERE EXISTS (SELECT 1 FROM installation i JOIN legacy_usage_manifest m USING(singleton)
              WHERE i.singleton=1 AND i.native_dispatch=0)
  AND h.measured_us >= (unixepoch()-32*86400)*1000000
  AND CAST(h.actual_cost AS NUMERIC)>0
  AND NOT EXISTS (SELECT 1 FROM usage_cost_events e WHERE e.id=h.id);

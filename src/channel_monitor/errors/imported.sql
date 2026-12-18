SELECT e.created_us, e.platform, coalesce(e.group_id,'00000000-0000-0000-0000-000000000000') group_id,
    e.model,e.sample_kind kind,e.sample_status status,e.sample_upstream upstream,
    e.sample_category category,e.sample_message message,e.sample_tag tag
FROM monitor_imported_errors e
WHERE e.created_us>=?2 AND e.created_us<?3 AND e.sample_tag IS NOT NULL
    AND (e.sample_has_request=0 OR NOT EXISTS(SELECT 1 FROM monitor_imported_errors newer WHERE newer.request_tag=e.request_tag AND newer.sample_has_request=1
        AND (newer.created_us,newer.id)>(e.created_us,e.id)))

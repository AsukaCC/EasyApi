WITH mode AS (
    SELECT native_dispatch,
           native_dispatch OR EXISTS(SELECT 1 FROM ops_request_manifest r JOIN legacy_usage_manifest u USING(singleton,source_id)) AS errors_ready
    FROM installation WHERE singleton=1 AND (native_dispatch OR EXISTS(SELECT 1 FROM legacy_usage_manifest WHERE singleton=1))
)

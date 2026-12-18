WITH eligible AS (
    SELECT id, created_at, user_id, group_id,
        lower(coalesce(nullif(trim(platform),''),'unknown')) platform,
        coalesce(nullif(trim(requested_model),''),nullif(trim(model),''),'unknown') model,
        coalesce(nullif(request_id,''),'error:' || id::text) request_group,
        (nullif(request_id,'') IS NOT NULL)::int has_request,
        error_type,error_owner,error_source,coalesce(status_code,0) status_code,
        coalesce(upstream_status_code,0) upstream_status_code,
        lower(concat_ws(' ',error_type,error_source,error_message,upstream_error_message,upstream_error_detail,error_body)) diagnostic,
        (CASE WHEN jsonb_typeof(upstream_errors)='array' THEN jsonb_array_length(upstream_errors)>0 ELSE false END
            OR coalesce(error_owner='provider',false) OR upstream_status_code IS NOT NULL) affected,
        CASE WHEN jsonb_typeof(upstream_errors)='array' THEN jsonb_array_length(upstream_errors) ELSE 0 END attempts,
        left(coalesce(nullif(upstream_error_message,''),nullif(error_message,''),nullif(upstream_error_detail,''),
                      nullif(error_body,''),error_type,''),600) sample
    FROM public.ops_error_logs WHERE NOT is_count_tokens AND (status_code>=400 OR error_type='cyber_policy')
), classified AS (
    SELECT eligible.*, {category} category FROM eligible
), samples AS (
    SELECT id,created_at,user_id,group_id,platform,model,request_group,has_request,category,affected,attempts,
        lower(trim(error_type)) error_type, lower(trim(error_owner)) error_owner,
        status_code,upstream_status_code,lower(concat_ws(' ',error_type,error_source,sample)) diagnostic,
        CASE WHEN error_type ~ '^[a-zA-Z][a-zA-Z0-9_]{0,63}$' AND error_type !~* $1 THEN error_type ELSE '' END sample_kind,
        regexp_replace(trim(sample),'[[:space:]]+',' ','g') compact,
        sha256(convert_to(jsonb_build_array(coalesce(error_type,''),coalesce(error_source,''),
                    coalesce(error_owner,''),sample)::text,'UTF8')) sample_identity
    FROM classified
), masked AS (
    SELECT samples.*,
        regexp_replace(regexp_replace(compact,'(bearer[[:space:]]+)[^[:space:],"]+','\1****','gi'),
                        'sk-[^[:space:],"]+','sk-****','gi') masked_sample
    FROM samples
)
SELECT json_build_array(id,(extract(epoch FROM created_at)*1000000)::bigint,user_id,group_id,platform,model,category,
        affected::int,attempts,{detail_category},sample_kind,status_code,upstream_status_code,
        CASE WHEN masked_sample ~* $1 THEN '[redacted]' ELSE masked_sample END,has_request)::text,
       request_group,sample_identity
FROM masked ORDER BY created_at,id

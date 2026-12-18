-- Both families have independent primary keys. Keep their namespaces separate
-- through both aggregations, even when a source contains identical UUIDs.
WITH interval_rows AS (
    SELECT false AS stats, id, pricing_id, min_tokens, max_tokens, sort_order, tier_label,
           input_price, output_price, cache_write_price, cache_write_1h_price,
           cache_write_12h_price, cache_read_price, per_request_price
    FROM public.channel_pricing_intervals
    UNION ALL
    SELECT true, id, pricing_id, min_tokens, max_tokens, sort_order, tier_label,
           input_price, output_price, cache_write_price, cache_write_1h_price,
           cache_write_12h_price, cache_read_price, per_request_price
    FROM public.channel_account_stats_pricing_intervals
), tiers AS (
    SELECT stats, pricing_id, jsonb_agg(
        (to_jsonb(i) - ARRAY['stats','pricing_id','tier_label']) ||
        CASE WHEN tier_label <> '' THEN jsonb_build_object('tier_label',tier_label)
             ELSE '{}'::jsonb END ORDER BY sort_order,id
    ) AS intervals FROM interval_rows i GROUP BY stats,pricing_id
), price_rows AS (
    SELECT false AS stats, channel_id AS parent, id, platform, billing_mode, models,
           input_price, output_price, cache_write_price, cache_write_1h_price,
           cache_write_12h_price, cache_read_price, per_request_price, image_input_price,
           image_cache_read_price, image_output_price, reasoning_effort_multipliers,
           CASE WHEN NULLIF(time_pricing,'null'::jsonb) IS NOT NULL THEN jsonb_build_object(
               'timezone',COALESCE(time_pricing->>'timezone',''),'periods',COALESCE((
                   SELECT jsonb_agg(jsonb_build_object('start_time',p->'start_time',
                       'end_time',p->'end_time','multiplier',p->'multiplier') ORDER BY n)
                   FROM jsonb_array_elements(NULLIF(time_pricing->'periods','null'::jsonb))
                        WITH ORDINALITY AS period(p,n)
               ),'[]'::jsonb)
           ) END AS time_pricing
    FROM public.channel_model_pricing
    UNION ALL
    SELECT true, rule_id, id, platform, billing_mode, models,
           input_price, output_price, cache_write_price, cache_write_1h_price,
           cache_write_12h_price, cache_read_price, per_request_price, NULL,
           NULL, image_output_price, reasoning_effort_multipliers, NULL
    FROM public.channel_account_stats_model_pricing
), cards AS (
    SELECT p.stats,p.parent,jsonb_agg(
        (to_jsonb(p) - ARRAY['stats','parent']) ||
        jsonb_build_object('intervals',COALESCE(t.intervals,'[]'::jsonb))
        ORDER BY p.id
    ) AS pricing
    FROM price_rows p LEFT JOIN tiers t ON t.stats=p.stats AND t.pricing_id=p.id
    GROUP BY p.stats,p.parent
), rules AS (
    SELECT r.channel_id,jsonb_agg(jsonb_build_object(
        'id',r.id,'name',r.name,'group_ids',r.group_ids,'account_ids',r.account_ids,
        'pricing',COALESCE(pc.pricing,'[]'::jsonb)
    ) ORDER BY r.sort_order,r.id) AS entries
    FROM public.channel_account_stats_pricing_rules r
    LEFT JOIN cards pc ON pc.stats AND pc.parent=r.id GROUP BY r.channel_id
), bindings AS (
    SELECT channel_id,jsonb_agg(group_id ORDER BY group_id) AS group_ids
    FROM public.channel_groups GROUP BY channel_id
)
SELECT json_build_object(
    'id',c.id,'name',c.name,'description',COALESCE(c.description,''),'status',c.status,
    'created_us',(extract(epoch FROM c.created_at)*1000000)::bigint,
    'updated_us',(extract(epoch FROM c.updated_at)*1000000)::bigint,
    'group_ids',COALESCE(b.group_ids,'[]'::jsonb),
    'config',jsonb_build_object(
        'billing_model_source',c.billing_model_source,'features',c.features,
        'features_config',COALESCE(NULLIF(c.features_config,'null'::jsonb),'{}'::jsonb),
        'restrict_models',c.restrict_models,
        'model_mapping',COALESCE(NULLIF(c.model_mapping,'null'::jsonb),'{}'::jsonb),
        'model_pricing',COALESCE(pc.pricing,'[]'::jsonb),
        'apply_pricing_to_account_stats',c.apply_pricing_to_account_stats,
        'account_stats_pricing_rules',COALESCE(r.entries,'[]'::jsonb)
    )
)::text
FROM public.channels c
LEFT JOIN bindings b ON b.channel_id=c.id
LEFT JOIN rules r ON r.channel_id=c.id
LEFT JOIN cards pc ON NOT pc.stats AND pc.parent=c.id
ORDER BY c.id

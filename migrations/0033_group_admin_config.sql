-- NULL means the old candidate did not project the operator-only fields.
ALTER TABLE groups ADD COLUMN admin_config TEXT CHECK(admin_config IS NULL OR (json_valid(admin_config) AND json_type(admin_config)='object'));
UPDATE groups SET admin_config='{"force_openai_fast":false,"force_openai_ultrafast":false,"free_openai_fast":false,"profit_control_enabled":false,"profit_min_margin":0,"profit_safety_buffer":0,"model_pricing":null,"model_routing":{},"model_routing_enabled":false,"default_mapped_model":"","messages_dispatch_model_config":{},"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":false}}'
WHERE id='00000000-0000-7000-8000-000000000001' AND name='default' AND config='{}'
  AND NOT EXISTS (SELECT 1 FROM installation WHERE native_dispatch=0);

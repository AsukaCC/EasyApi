use easyapi::Store;
use sqlx::{SqlitePool, migrate::Migrator, sqlite::SqliteConnectOptions};
use std::fs;

#[tokio::test]
async fn installed_v1_upgrades_without_reset_or_silent_key_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v1.sqlite");
    let old = dir.path().join("old");
    fs::create_dir(&old).unwrap();
    fs::write(
        old.join("0001_identity.sql"),
        include_bytes!("../migrations/0001_identity.sql"),
    )
    .unwrap();
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    Migrator::new(old).await.unwrap().run(&db).await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('original','upgrade@example.test','unused','admin')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO installation(singleton) VALUES(1)")
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(
        sqlx::query_as::<_, (String, i64, i64)>(
            "SELECT id,token_version,(SELECT COUNT(*) FROM installation) FROM users"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        ("original".into(), 0, 1)
    );
    let key = path.with_added_extension("session-key");
    let saved = fs::read(&key).unwrap();
    fs::write(&key, [0; 32]).unwrap();
    assert!(Store::open(&path).await.is_err());
    fs::write(&key, saved).unwrap();
    drop(Store::open(&path).await.unwrap());
    fs::remove_file(&key).unwrap();
    assert!(Store::open(&path).await.is_err());
    assert!(!key.exists());
}

#[tokio::test]
async fn settings_migration_preserves_v3_sessions() {
    validate_session_upgrade(3).await;
}

#[tokio::test]
async fn factor_migration_does_not_elevate_v4_sessions() {
    validate_session_upgrade(4).await;
}

#[tokio::test]
async fn staging_migration_preserves_v5_identity_and_authorization() {
    validate_session_upgrade(5).await;
}

#[tokio::test]
async fn wallet_migration_backfills_native_users_only() {
    validate_session_upgrade(6).await;
}

#[tokio::test]
async fn group_staging_upgrade_preserves_wallets_without_granting_access() {
    validate_session_upgrade(7).await;
}

#[tokio::test]
async fn group_catalog_upgrade_does_not_publish_legacy_permissions() {
    validate_session_upgrade(8).await;
}

#[tokio::test]
async fn personal_keys_upgrade_preserves_groups_without_issuing_credentials() {
    validate_session_upgrade(9).await;
}

#[tokio::test]
async fn meter_upgrade_keeps_keys_and_existing_receipts() {
    validate_session_upgrade(10).await;
}

#[tokio::test]
async fn proxy_upgrade_leaves_panel_and_staged_users_separate() {
    validate_session_upgrade(11).await;
}

#[tokio::test]
async fn import_upgrade_keeps_existing_proxy_links_without_fabricating_credentials() {
    validate_session_upgrade(12).await;
}

#[tokio::test]
async fn identity_stage_upgrade_does_not_bind_or_activate_existing_users() {
    validate_session_upgrade(13).await;
}

#[tokio::test]
async fn legacy_key_upgrade_does_not_publish_keys() {
    validate_session_upgrade(14).await;
}

#[tokio::test]
async fn gateway_policy_upgrade_keeps_ungrouped_keys_restricted() {
    validate_session_upgrade(15).await;
}

#[tokio::test]
async fn forwarding_upgrade_preserves_unknown_routes_as_unknown() {
    validate_session_upgrade(16).await;
}

#[tokio::test]
async fn dispatch_upgrade_does_not_infer_missing_source_policy() {
    validate_session_upgrade(17).await;
}

#[tokio::test]
async fn debit_upgrade_does_not_invent_grants_from_an_opening_balance() {
    validate_session_upgrade(18).await;
}

#[tokio::test]
async fn paid_messages_upgrade_preserves_wallet_receipts_without_replaying_them() {
    validate_session_upgrade(19).await;
}

#[tokio::test]
async fn usage_history_upgrade_does_not_invent_requested_model_or_charge_again() {
    validate_session_upgrade(20).await;
}

#[tokio::test]
async fn archive_upgrade_never_certifies_history_from_old_cost_events() {
    validate_session_upgrade(21).await;
}

#[tokio::test]
async fn error_history_upgrade_leaves_visibility_off_and_no_invented_errors() {
    validate_session_upgrade(22).await;
}

#[tokio::test]
async fn error_archive_upgrade_keeps_existing_visibility_without_certifying_old_history() {
    validate_session_upgrade(23).await;
}

#[tokio::test]
async fn reconciliation_indexes_preserve_v24_receipts_and_archive_manifest() {
    validate_session_upgrade(24).await;
}

#[tokio::test]
async fn admin_usage_upgrade_does_not_certify_old_archive_or_infer_provider_metadata() {
    validate_session_upgrade(25).await;
}

#[tokio::test]
async fn cooldown_upgrade_preserves_existing_account_policy_without_inventing_timers() {
    validate_session_upgrade(26).await;
}

#[tokio::test]
async fn quota_upgrade_keeps_unreadable_envelopes_and_does_not_fabricate_observations() {
    validate_session_upgrade(27).await;
}

#[tokio::test]
async fn ws_upgrade_preserves_prior_tariff_and_sync_history() {
    validate_session_upgrade(28).await;
}

#[tokio::test]
async fn directory_upgrade_does_not_certify_a_prior_candidate_profile() {
    validate_session_upgrade(29).await;
}

#[tokio::test]
async fn restore_upgrade_does_not_invent_email_identities_or_ownership_evidence() {
    validate_session_upgrade(30).await;
}

#[tokio::test]
async fn detail_upgrade_does_not_certify_missing_legacy_rate_inputs() {
    validate_session_upgrade(31).await;
}

#[tokio::test]
async fn admin_group_upgrade_does_not_invent_legacy_operator_config() {
    validate_session_upgrade(32).await;
}

#[tokio::test]
async fn duplicate_upgrade_preserves_prior_links_without_fabricating_legacy_validity() {
    validate_session_upgrade(33).await;
}

#[tokio::test]
async fn delete_upgrade_does_not_invent_a_legacy_route_inventory() {
    validate_session_upgrade(34).await;
}

#[tokio::test]
async fn user_edit_upgrade_does_not_invent_prior_adjustments() {
    validate_session_upgrade(35).await;
}

#[tokio::test]
async fn level_management_upgrade_keeps_existing_sessions() {
    validate_session_upgrade(36).await;
}

#[tokio::test]
async fn wallet_history_upgrade_labels_prior_debits_without_replay_or_certification() {
    validate_session_upgrade(37).await;
}

#[tokio::test]
async fn point_change_upgrade_preserves_history_without_inventing_bucket_evidence() {
    validate_session_upgrade(38).await;
}

#[tokio::test]
async fn wallet_adjustment_upgrade_keeps_legacy_openings_read_only() {
    validate_session_upgrade(39).await;
}

#[tokio::test]
async fn grant_audit_upgrade_does_not_certify_existing_wallets() {
    validate_session_upgrade(40).await;
}

#[tokio::test]
async fn hold_upgrade_does_not_recreate_refunds_or_unfreeze_money() {
    validate_session_upgrade(41).await;
}

#[tokio::test]
async fn mixed_history_upgrade_rejects_existing_id_conflict_without_changing_either_record() {
    validate_session_upgrade(42).await;
}

#[tokio::test]
async fn v43_upgrade_does_not_certify_orders_or_change_wallet() {
    validate_session_upgrade(43).await;
}

#[tokio::test]
async fn v44_orders_do_not_imply_a_certified_payment_configuration() {
    validate_session_upgrade(44).await;
}

#[tokio::test]
async fn v45_existing_roles_do_not_imply_compliance_acknowledgement() {
    validate_session_upgrade(45).await;
}

#[tokio::test]
async fn v46_upgrade_keeps_original_order_and_does_not_fabricate_archive_events() {
    validate_session_upgrade(46).await;
}

#[tokio::test]
async fn v47_admin_archives_stay_hidden_without_fabricating_refund_providers() {
    validate_session_upgrade(47).await;
}

#[tokio::test]
async fn v48_order_history_does_not_imply_a_certified_stock_inventory() {
    validate_session_upgrade(48).await;
}

#[tokio::test]
async fn v49_stock_inventory_upgrade_does_not_cancel_or_release_existing_orders() {
    validate_session_upgrade(49).await;
}

#[tokio::test]
async fn v50_upgrade_does_not_certify_unimported_user_attributes() {
    validate_session_upgrade(50).await;
}

#[tokio::test]
async fn v51_upgrade_preserves_cost_without_certifying_account_platform() {
    validate_session_upgrade(51).await;
}

#[tokio::test]
async fn v52_upgrade_does_not_invent_creations_or_legacy_defaults() {
    validate_session_upgrade(52).await;
}

#[tokio::test]
async fn v53_upgrade_does_not_certify_legacy_creation_policy() {
    validate_session_upgrade(53).await;
}

#[tokio::test]
async fn v54_upgrade_preserves_known_policy_without_granting_existing_users() {
    validate_session_upgrade(54).await;
}

#[tokio::test]
async fn v55_upgrade_preserves_local_queue_without_certifying_a_pg_snapshot() {
    validate_session_upgrade(55).await;
}

#[tokio::test]
async fn v56_pending_card_quantity_is_not_an_issued_card() {
    validate_session_upgrade(56).await;
}

#[tokio::test]
async fn v57_upgrade_does_not_invent_confirmation_receipts() {
    validate_session_upgrade(57).await;
}

#[tokio::test]
async fn v58_upgrade_does_not_activate_or_certify_an_old_queue() {
    validate_session_upgrade(58).await;
}

#[tokio::test]
async fn v59_upgrade_does_not_infer_a_revoke_event_from_existing_history() {
    validate_session_upgrade(59).await;
}

#[tokio::test]
async fn v60_upgrade_does_not_certify_old_admin_weekly_requests() {
    validate_session_upgrade(60).await;
}

#[tokio::test]
async fn v61_upgrade_keeps_old_cards_and_does_not_certify_admin_issues() {
    validate_session_upgrade(61).await;
}

#[tokio::test]
async fn v62_upgrade_does_not_renew_or_certify_existing_terms() {
    validate_session_upgrade(62).await;
}

#[tokio::test]
async fn v63_upgrade_keeps_revocation_and_requires_batch_source_evidence() {
    validate_session_upgrade(63).await;
}

#[tokio::test]
async fn v64_upgrade_keeps_proxy_refs_and_starts_with_an_empty_event_queue() {
    validate_session_upgrade(64).await;
}

#[tokio::test]
async fn v65_upgrade_exposes_all_existing_proxies_and_aliases_until_explicitly_archived() {
    validate_session_upgrade(65).await;
}

#[tokio::test]
async fn v66_upgrade_preserves_active_and_archived_proxies_with_empty_receipts() {
    validate_session_upgrade(66).await;
}

#[tokio::test]
async fn v67_upgrade_preserves_proxy_links_receipts_and_observations() {
    validate_session_upgrade(67).await;
}

#[tokio::test]
async fn v68_upgrade_retains_proxy_bindings_without_inventing_an_origin_or_shadow() {
    validate_session_upgrade(68).await;
}

#[tokio::test]
async fn v70_upgrade_keeps_accounts_and_starts_with_empty_scheduled_tests() {
    validate_session_upgrade(70).await;
}

#[tokio::test]
async fn v71_upgrade_preserves_scheduling_data_and_its_weekly_observation() {
    validate_session_upgrade(71).await;
}

#[tokio::test]
async fn v74_upgrade_keeps_frontend_url_unspecified() {
    validate_session_upgrade(74).await;
}

#[tokio::test]
async fn v75_upgrade_keeps_site_balance_reminders_disabled() {
    validate_session_upgrade(75).await;
}

#[tokio::test]
async fn v76_upgrade_keeps_existing_users_without_avatars() {
    validate_session_upgrade(76).await;
}

#[tokio::test]
async fn v77_upgrade_discards_native_avatar_without_source_id() {
    validate_session_upgrade(77).await;
}

#[tokio::test]
async fn v78_upgrade_does_not_invent_email_profile_records() {
    validate_session_upgrade(78).await;
}

#[tokio::test]
async fn v79_upgrade_does_not_infer_identity_sources_from_usernames() {
    validate_session_upgrade(79).await;
}

#[tokio::test]
async fn v80_upgrade_preserves_missing_oidc_overrides() {
    validate_session_upgrade(80).await;
}

#[tokio::test]
async fn v81_upgrade_starts_with_no_announcements() {
    validate_session_upgrade(81).await;
}

#[tokio::test]
async fn v82_upgrade_starts_with_no_read_receipts() {
    validate_session_upgrade(82).await;
}

#[tokio::test]
async fn v83_upgrade_preserves_native_read_receipt_without_inventing_source_id() {
    validate_session_upgrade(83).await;
}

#[tokio::test]
async fn v84_upgrade_starts_without_an_explicit_panel_limit_override() {
    validate_session_upgrade(84).await;
}

#[tokio::test]
async fn v85_upgrade_does_not_invent_group_rollups() {
    validate_session_upgrade(85).await;
}

#[tokio::test]
async fn v86_upgrade_keeps_refunds_with_unknown_requester() {
    validate_session_upgrade(86).await;
}

#[tokio::test]
async fn v87_upgrade_keeps_order_events_after_operator_removal() {
    validate_session_upgrade(87).await;
}

async fn validate_session_upgrade(version: usize) {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("migrations");
    fs::create_dir(&old).unwrap();
    for name in [
        "0001_identity.sql",
        "0002_auth_sessions.sql",
        "0003_signing_key_anchor.sql",
        "0004_panel_settings.sql",
        "0005_totp.sql",
        "0006_legacy_user_stage.sql",
        "0007_wallet_balances.sql",
        "0008_legacy_group_stage.sql",
        "0009_live_groups.sql",
        "0010_personal_keys.sql",
        "0011_personal_key_meters.sql",
        "0012_upstream_proxies.sql",
        "0013_account_import.sql",
        "0014_legacy_identity_stage.sql",
        "0015_legacy_personal_keys.sql",
        "0016_gateway_group_policy.sql",
        "0017_group_model_forwarding.sql",
        "0018_dispatch_policy.sql",
        "0019_wallet_usage_debits.sql",
        "0020_metered_messages.sql",
        "0021_usage_history.sql",
        "0022_legacy_usage_history.sql",
        "0023_user_error_events.sql",
        "0024_legacy_error_manifest.sql",
        "0025_receipt_review_indexes.sql",
        "0026_admin_usage.sql",
        "0027_account_cooldowns.sql",
        "0028_account_quota.sql",
        "0029_responses_ws_receipts.sql",
        "0030_user_directory.sql",
        "0031_user_restore.sql",
        "0032_user_group_overrides.sql",
        "0033_group_admin_config.sql",
        "0034_group_duplicate.sql",
        "0035_group_routes.sql",
        "0036_user_admin_edits.sql",
        "0037_level_rule_management.sql",
        "0038_wallet_history.sql",
        "0039_point_changes.sql",
        "0040_admin_wallet.sql",
        "0041_legacy_grant_audit.sql",
        "0042_legacy_wallet_holds.sql",
        "0043_mixed_wallet_history.sql",
        "0044_payment_order_history.sql",
        "0045_payment_config.sql",
        "0046_admin_compliance.sql",
        "0047_payment_order_archive.sql",
        "0048_user_orders.sql",
        "0049_subscription_inventory.sql",
        "0050_order_cancellations.sql",
        "0051_user_attributes.sql",
        "0052_usage_account_platform.sql",
        "0053_admin_user_creation.sql",
        "0054_legacy_creation_defaults.sql",
        "0055_default_subscription_grants.sql",
        "0056_legacy_pending_manifest.sql",
        "0057_subscription_reset_cards.sql",
        "0058_reset_card_replays.sql",
        "0059_subscription_expiry_scan.sql",
        "0060_subscription_admin_events.sql",
        "0061_admin_weekly.sql",
        "0062_admin_issue.sql",
        "0063_admin_extend.sql",
        "0064_admin_bulk_action.sql",
        "0065_proxy_edit.sql",
        "0066_proxy_archive.sql",
        "0067_proxy_creation.sql",
        "0068_batch_proxies.sql",
        "0069_proxy_fallback.sql",
        "0070_pending_scheduler_change.sql",
        "0071_account_test_plans.sql",
        "0072_account_scheduling_fields.sql",
        "0073_personal_key_groups.sql",
        "0074_registration_email_blacklist.sql",
        "0075_frontend_url.sql",
        "0076_balance_notice_settings.sql",
        "0077_user_avatars.sql",
        "0078_avatar_source_id.sql",
        "0079_profile_email_identities.sql",
        "0080_profile_identity_sources.sql",
        "0081_public_oidc_settings.sql",
        "0082_announcements.sql",
        "0083_announcement_reads.sql",
        "0084_legacy_announcement_reads.sql",
        "0085_panel_rate_limit.sql",
        "0086_group_usage_rollups.sql",
        "0087_refund_requester.sql",
    ]
    .into_iter()
    .take(version)
    {
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("migrations")
                .join(name),
            old.join(name),
        )
        .unwrap();
    }
    let path = tmp.path().join(format!("v{version}.sqlite"));
    let pool = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    Migrator::new(old).await.unwrap().run(&pool).await.unwrap();
    if version == 23 {
        sqlx::query("UPDATE panel_settings SET allow_user_view_error_requests=1")
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused',?)",
    )
    .bind(if version == 45 { "admin" } else { "user" })
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires) VALUES('prior','u',0,zeroblob(32),unixepoch()+600)")
        .execute(&pool)
        .await
        .unwrap();
    if version >= 6 {
        sqlx::query("INSERT INTO legacy_user_stage(source_id,user_id,digest,envelope) VALUES('source','legacy',zeroblob(32),zeroblob(48))").execute(&pool).await.unwrap();
    }
    if version >= 8 {
        sqlx::query("INSERT INTO legacy_group_stage VALUES('source','hidden',zeroblob(48))")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO legacy_grant_stage VALUES('source','legacy','hidden',zeroblob(48))",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    if version == 7 || version == 18 {
        sqlx::query("UPDATE wallet_balances SET bonus_balance='1.25000000' WHERE user_id='u'")
            .execute(&pool)
            .await
            .unwrap();
    }
    if version == 10 {
        sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES('key','u','retained',zeroblob(32),zeroblob(64),'{}','original','original')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO key_create_receipts VALUES('u',zeroblob(32),zeroblob(32),'key',unixepoch()+3600)").execute(&pool).await.unwrap();
    }
    if version == 12 {
        sqlx::query("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,fallback_mode,expiry_warn_days) VALUES('p',zeroblob(32),'fixture','http','fixture.invalid',80,zeroblob(48),'active','none',0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id) VALUES('a','fixture','anthropic','apikey','p')").execute(&pool).await.unwrap();
    }
    if version == 14 {
        sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at,status,quota_used) VALUES('prior-key','u','kept',zeroblob(32),zeroblob(64),'{}','original','original','inactive','1.00000001')").execute(&pool).await.unwrap();
    }
    if version == 16 {
        sqlx::query("INSERT INTO groups(id,name) VALUES('old-candidate','legacy')")
            .execute(&pool)
            .await
            .unwrap();
    }
    if version == 17 {
        sqlx::query("INSERT INTO installation(singleton) VALUES(1)")
            .execute(&pool)
            .await
            .unwrap();
    }
    if version == 19 || version == 37 {
        sqlx::raw_sql("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('old','u','fixture','{}','then','then','then');
             INSERT INTO wallet_usage_debits VALUES('old',zeroblob(32),'u',zeroblob(32),'-1.00000000','0.00000000','-1.00000000','1.00000000','0.00000000','0.00000000','0.00000000',1)").execute(&pool).await.unwrap();
    }
    if version == 24 {
        sqlx::query(
            "INSERT INTO legacy_error_manifest VALUES(1,'fixture',0,0,0,0,0,0,0,NULL,NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    if version == 25 {
        sqlx::raw_sql("INSERT INTO legacy_usage_manifest VALUES(1,'old-source',1,1,1,'0','0','0'); INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc) VALUES('archived','u',1,'prior',1,0,0,'{}')").execute(&pool).await.unwrap();
    }
    if matches!(version, 20 | 24 | 25 | 28) {
        sqlx::raw_sql("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','fixture','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','fixture','anthropic','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES('old','u','k','a',zeroblob(32),zeroblob(32),1,'claude-haiku-4-5',100000000,10000,0,0,'UTC','0.0',1,'settled',2,1,0,'0.00000100','0.00000100');
        INSERT INTO usage_cost_events VALUES('old','u',2,'0.00000100')").execute(&pool).await.unwrap();
    }
    if version == 21 {
        sqlx::raw_sql("INSERT INTO installation(singleton) VALUES(1);INSERT INTO usage_cost_events VALUES('e','u',100,'0.0000000001');").execute(&pool).await.unwrap();
    }
    if matches!(version, 26 | 27) {
        sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','p','anthropic','apikey'); INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status,schedulable) VALUES('p',zeroblob(64),zeroblob(32),'b',0,1,1,10000,1,'inactive',0);").execute(&pool).await.unwrap();
    }
    if version == 33 {
        sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');INSERT INTO upstream_account_groups(account_id,group_id) SELECT 'a',id FROM groups;").execute(&pool).await.unwrap();
    }
    if matches!(version, 29 | 32 | 33 | 34) {
        sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
            .execute(&pool)
            .await
            .unwrap();
    }
    if version == 38 {
        sqlx::raw_sql("INSERT INTO legacy_wallet_history VALUES('original','u','debit','-0.00000001','','',0); INSERT INTO legacy_wallet_history_manifest VALUES(1,'source',1,'-0.00000001')").execute(&pool).await.unwrap();
    }
    if matches!(version, 39 | 40) {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);UPDATE wallet_balances SET bonus_balance='8.00000001' WHERE user_id='u'").execute(&pool).await.unwrap();
    }
    if version == 41 {
        sqlx::raw_sql(
            "UPDATE wallet_balances SET frozen_bonus_balance='0.00000007' WHERE user_id='u'",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    if version == 42 {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
            INSERT INTO legacy_wallet_history VALUES('prior','u','credit','2.00000000','','old',1);
            INSERT INTO admin_wallet_events VALUES('prior','u','actor','credit','1.00000000','1.00000000','0.00000000','0.00000000','1.00000000','0.00000000','0.00000000','ref','local',2);").execute(&pool).await.unwrap();
        assert!(Store::open(&path).await.is_err());
        let values:(String,String,i64)=sqlx::query_as("SELECT h.amount,a.amount,(SELECT max(version) FROM _sqlx_migrations) FROM legacy_wallet_history h JOIN admin_wallet_events a USING(id)").fetch_one(&pool).await.unwrap();
        assert_eq!(values, ("2.00000000".into(), "1.00000000".into(), 42));
        // The test fixture now supplies two distinct source identities.
        sqlx::query("UPDATE admin_wallet_events SET id='local'")
            .execute(&pool)
            .await
            .unwrap();
    }
    if version == 43 {
        sqlx::query(
            "UPDATE wallet_balances SET frozen_bonus_balance='1.00000007' WHERE user_id='u'",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    if version == 44 {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); UPDATE wallet_balances SET frozen_bonus_balance='0.00000007' WHERE user_id='u'; INSERT INTO legacy_payment_order_manifest VALUES (1,'prior-source',1,0,0,0); INSERT INTO payment_history_records VALUES('order','prior-order','u',123,NULL,'PAID','recharge','card','','','',X'00');").execute(&pool).await.unwrap();
    }
    if version >= 46 {
        sqlx::raw_sql("INSERT INTO payment_history_records VALUES('order','old','u',123,NULL,'CANCELLED','balance','card','','','',X'1234');").execute(&pool).await.unwrap();
    }
    if version == 49 {
        sqlx::raw_sql("UPDATE payment_history_records SET status='PENDING' WHERE id='old';
            INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
            INSERT INTO legacy_payment_order_manifest VALUES(1,'src',1,0,0,0);
            INSERT INTO legacy_plan_stock VALUES('plan',4,1);
            INSERT INTO legacy_order_inventory VALUES('old','order','plan','RESERVED',100,NULL,NULL);
            INSERT INTO legacy_stock_manifest VALUES(1,'src',1,1,1,0,0);").execute(&pool).await.unwrap();
    }
    if version == 47 {
        sqlx::query("INSERT INTO payment_order_archives(id,order_id,actor_id,source_id,deleted_at) VALUES('event','old','u','src','2026-01-01T00:00:00Z')").execute(&pool).await.unwrap();
    }
    if version == 51 {
        sqlx::query(r#"INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc) VALUES('old','u',0,'fixture',1,0,0,'{"actual_cost":0.0000000001}')"#).execute(&pool).await.unwrap();
    }
    if matches!(version, 52 | 53) {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); UPDATE wallet_balances SET recharge_balance='2.12345678' WHERE user_id='u';").execute(&pool).await.unwrap();
    }
    if version == 54 {
        sqlx::raw_sql(r#"INSERT INTO installation(singleton) VALUES(1); INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'old',0,'0','0','0'); INSERT INTO legacy_email_identity_manifest VALUES(1,'old',0); INSERT INTO legacy_user_creation_defaults VALUES(1,'old','pg','1.00000001','[{"group_id":"00000000-0000-4000-8000-000000000004","validity_days":5}]');"#).execute(&pool).await.unwrap();
    }
    if version == 55 {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); INSERT INTO groups(id,name) VALUES('queued','Prior'); INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,created_at_us,updated_at_us) VALUES('prior','u','queued','openai',7,'default_subscription','PENDING',123,456);").execute(&pool).await.unwrap();
    }
    if version == 56 {
        sqlx::query("INSERT INTO legacy_pending_manifest VALUES(1,'old',1,1,0,0,5)")
            .execute(&pool)
            .await
            .unwrap();
    }
    if matches!(version, 57 | 61) {
        sqlx::raw_sql("INSERT INTO groups(id,name) VALUES('g','plan'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('s','u','g',1,9); INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,consumed_us,consumed_by,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) VALUES('c','s','u','g','consumed',1,9,5,'u','manual','receipt','batch',0,1,5);").execute(&pool).await.unwrap();
    }
    if version == 58 {
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); INSERT INTO groups(id,name) VALUES('g','prior'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('old','u','g',1,2); INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,created_at_us,updated_at_us) VALUES('p','u','g','openai',7,'payment','PENDING',1,2);").execute(&pool).await.unwrap();
    }
    if matches!(version, 59 | 60 | 62 | 63) {
        sqlx::raw_sql("INSERT INTO groups(id,name) VALUES('existing','plan'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,deleted_at) VALUES('old','u','existing',1,2,3)").execute(&pool).await.unwrap();
    }
    if matches!(version, 64..=68) {
        sqlx::raw_sql("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,fallback_mode,expiry_warn_days) VALUES('p',randomblob(32),'sample','http','local.invalid',80,randomblob(64),'active','none',7);
            INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,fallback_mode,backup_proxy_id,expiry_warn_days) VALUES('q',randomblob(32),'backup','http','other.invalid',80,randomblob(64),'active','proxy','p',7);
            UPDATE upstream_proxies SET fallback_mode='proxy',backup_proxy_id='q' WHERE id='p';
            INSERT INTO upstream_proxy_refs(tag,proxy_id) VALUES(randomblob(32),'p');
            INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,deleted_at) VALUES('a','one','openai','apikey','q',NULL),('b','two','openai','apikey','p','archived');").execute(&pool).await.unwrap();
    }
    if version == 65 {
        sqlx::query("UPDATE upstream_proxies SET identity_tag=(SELECT identity_tag FROM upstream_proxies WHERE id='p') WHERE id='q'").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO upstream_proxy_refs SELECT tag,'q' FROM upstream_proxy_refs WHERE proxy_id='p'").execute(&pool).await.unwrap();
    }
    if version >= 66 {
        sqlx::query("UPDATE upstream_proxies SET deleted_at='archived' WHERE id='q'")
            .execute(&pool)
            .await
            .unwrap();
    }
    if matches!(version, 67 | 68) {
        sqlx::raw_sql(
            "INSERT INTO proxy_latency VALUES('p','{}','UTC');
            INSERT INTO proxy_create_receipts VALUES(zeroblob(32),zeroblob(32),NULL,10,100);",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    if version == 70 {
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,deleted_at) VALUES('history','old','openai','apikey','prior')").execute(&pool).await.unwrap();
    }
    if version == 71 {
        sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('prior-a','prior','anthropic','apikey');
            INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,auto_pause,status,schedulable,created_at,updated_at,rate_limited_at,rate_limit_reset_at,overload_until,fable_limit_until,quota_projection,temp_unschedulable_until)
            VALUES('prior-a',zeroblob(64),zeroblob(32),'prior',1,2,3,10000,42,1,'inactive',0,'created','updated',11,22,33,44,'{}',55);
            INSERT INTO account_weekly_observation VALUES('prior-a',42.5,12345678,98765432);").execute(&pool).await.unwrap();
    }
    if version == 77 {
        sqlx::query("INSERT INTO user_avatars(user_id,storage_provider,url) SELECT id,'remote_url','https://example.test/avatar' FROM users LIMIT 1")
            .execute(&pool).await.unwrap();
    }
    if version == 83 {
        sqlx::raw_sql("INSERT INTO announcements(id,title,content,created_at_us,updated_at_us) VALUES('note','Native','Test',1,2);
            INSERT INTO announcement_reads(user_id,announcement_id,read_at_us) VALUES('u','note',3);").execute(&pool).await.unwrap();
    }
    if version == 86 {
        sqlx::query("INSERT INTO legacy_payment_refunds VALUES ('refund','order','u',NULL,NULL,'ADMIN','FAILED','CNY',
            '1.23','0','0','0','0','0','0','0','0','0','0','0','0','0','0','0',NULL,NULL,1,2)")
            .execute(&pool).await.unwrap();
    }
    if version == 87 {
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('former','former@example.test','unused','user');
            INSERT INTO legacy_plan_stock VALUES('plan',3,1);
            INSERT INTO legacy_order_inventory VALUES('old','order','plan','RESERVED',1,NULL,NULL);
            INSERT INTO order_cancellations VALUES('cancel','old','src','former','admin','plan',2,'stamp');
            INSERT INTO legacy_wallet_holds VALUES('hold','u','subscription','old','held','4','0','4','0','0','0',1,1);
            INSERT INTO order_wallet_releases VALUES('release','old','hold','u','4','4','0','0','4','0','0',2);
            INSERT INTO payment_order_archives(id,order_id,actor_id,source_id,deleted_at) VALUES('archive','old','former','src','stamp');")
            .execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM user_level_assignments WHERE user_id='former'")
            .execute(&pool)
            .await
            .unwrap();
        let error = sqlx::query("DELETE FROM users WHERE id='former'")
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(
            error
                .as_database_error()
                .unwrap()
                .is_foreign_key_violation()
        );
    }
    drop(Store::open(&path).await.unwrap());
    if version == 87 {
        sqlx::query("DELETE FROM users WHERE id='former'")
            .execute(&pool)
            .await
            .unwrap();
        let events: (String, String, String, String) = sqlx::query_as(
            "SELECT a.actor_id,a.operator,c.actor_id,r.amount FROM payment_order_archives a
             JOIN order_cancellations c USING(order_id) JOIN order_wallet_releases r USING(order_id)
             WHERE a.id='archive' AND c.id='cancel' AND r.id='release' AND a.order_id='old'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            events,
            ("former".into(), "admin".into(), "former".into(), "4".into())
        );
        let state: (i64, i64) = sqlx::query_as("SELECT stock_frozen,(SELECT count(*) FROM visible_payment_orders WHERE id='old') FROM current_plan_stock WHERE id='plan'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(state, (0, 0));
        assert!(
            sqlx::query("PRAGMA foreign_key_check")
                .fetch_all(&pool)
                .await
                .unwrap()
                .is_empty()
        );
    }
    if version == 86 {
        let row: (String, Option<String>) = sqlx::query_as(
            "SELECT requested_principal_amount,requested_by FROM legacy_payment_refunds WHERE id='refund'",
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("1.23".into(), None));
    }
    if version == 85 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legacy_group_rollup_state")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 84 {
        assert!(
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT panel_rate_limit_settings FROM panel_settings WHERE singleton=1"
            )
            .fetch_one(&pool)
            .await
            .unwrap()
            .is_none()
        );
    }
    if version == 83 {
        let row:(i64,Option<String>,Option<i64>)=sqlx::query_as("SELECT read_at_us,source_id,source_created_at_us FROM announcement_reads WHERE user_id='u' AND announcement_id='note'").fetch_one(&pool).await.unwrap();
        assert_eq!(row, (3, None, None));
    }
    if version == 79 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM profile_identity_sources")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 82 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM announcement_reads")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 81 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM announcements")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 80 {
        let overrides: (Option<bool>, Option<String>) = sqlx::query_as(
            "SELECT oidc_connect_enabled,oidc_connect_provider_name FROM panel_settings WHERE singleton=1"
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(overrides, (None, None));
    }
    if version == 78 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM profile_email_identities")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 76 || version == 77 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM sqlite_schema WHERE name='user_avatars'"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            0
        );
    }
    if version == 75 {
        let values: (bool,String,String) = sqlx::query_as("SELECT balance_low_notify_enabled,balance_low_notify_threshold,balance_low_notify_recharge_url FROM panel_settings WHERE singleton=1")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(values, (false, "0.00000000".into(), String::new()));
    }
    if version == 74 {
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT frontend_url FROM panel_settings WHERE singleton=1"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            ""
        );
    }
    if version == 71 {
        let intact:bool=sqlx::query_scalar("SELECT count(*)=1 FROM upstream_account_data d JOIN account_weekly_observation w USING(account_id)
            WHERE account_id='prior-a' AND envelope=zeroblob(64) AND credential_tag=zeroblob(32) AND batch_id='prior' AND row_index=1
            AND concurrency=2 AND priority=3 AND rate_units=10000 AND expires_at=42 AND auto_pause AND status='inactive' AND NOT schedulable
            AND created_at='created' AND updated_at='updated' AND rate_limited_at=11 AND rate_limit_reset_at=22
            AND overload_until=33 AND fable_limit_until=44 AND quota_projection='{}' AND temp_unschedulable_until=55 AND load_factor IS NULL
            AND used_percent=42.5 AND observed_us=12345678 AND reset_us=98765432").fetch_one(&pool).await.unwrap();
        assert!(intact);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM pragma_foreign_key_check")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 70 {
        assert_eq!(sqlx::query_as::<_,(String,i64,i64)>("SELECT deleted_at,(SELECT count(*) FROM scheduled_test_plans),(SELECT count(*) FROM scheduled_test_results) FROM upstream_accounts WHERE id='history'").fetch_one(&pool).await.unwrap(),("prior".into(),0,0));
    }
    if matches!(version, 67 | 68) {
        assert_eq!(sqlx::query_as::<_,(i64,i64,String,i64)>("SELECT (SELECT count(*) FROM pragma_foreign_key_check),(SELECT count(*) FROM current_upstream_proxies),(SELECT timezone FROM proxy_latency WHERE proxy_id='p'),(SELECT retry_at FROM proxy_create_receipts)").fetch_one(&pool).await.unwrap(),(0,1,"UTC".into(),10));
    }
    if version == 68 {
        assert_eq!(sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_accounts WHERE proxy_fallback_origin_id IS NULL AND parent_account_id IS NULL AND quota_dimension='global'"
        ).fetch_one(&pool).await.unwrap(), 2);
    }
    if version == 66 {
        assert_eq!(sqlx::query_as::<_,(i64,i64,i64)>("SELECT (SELECT count(*) FROM current_upstream_proxies),(SELECT count(*) FROM proxy_create_receipts),(SELECT count(*) FROM proxy_latency)").fetch_one(&pool).await.unwrap(), (1,0,0));
    }
    if version == 65 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM current_upstream_proxies WHERE deleted_at IS NULL"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            2
        );
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM current_upstream_proxy_refs WHERE tag=(SELECT tag FROM upstream_proxy_refs LIMIT 1)").fetch_one(&pool).await.unwrap(), 2);
    }
    if matches!(version, 64..=68) {
        assert_eq!(
            sqlx::query_as::<_, (String, String)>(
                "SELECT id,backup_proxy_id FROM upstream_proxies ORDER BY id"
            )
            .fetch_all(&pool)
            .await
            .unwrap(),
            vec![("p".into(), "q".into()), ("q".into(), "p".into())]
        );
        assert_eq!(
            sqlx::query_as::<_, (String, String)>(
                "SELECT id,proxy_id FROM upstream_accounts ORDER BY id"
            )
            .fetch_all(&pool)
            .await
            .unwrap(),
            vec![("a".into(), "q".into()), ("b".into(), "p".into())]
        );
        assert_eq!(sqlx::query_as::<_,(String,i64)>("SELECT proxy_id,(SELECT count(*) FROM account_scheduler_events) FROM upstream_proxy_refs WHERE proxy_id='p'").fetch_one(&pool).await.unwrap(),("p".into(),0));
    }
    if version == 63 {
        assert_eq!(sqlx::query_as::<_,(i64,i64,i64,i64)>("SELECT deleted_at,expires_at_us,(SELECT count(*) FROM legacy_admin_bulk_action_manifest),(SELECT count(*) FROM admin_bulk_action_requests) FROM user_subscriptions WHERE id='old'").fetch_one(&pool).await.unwrap(),(3,2,0,0));
    }
    if version == 62 {
        assert_eq!(sqlx::query_as::<_,(i64,i64,i64,i64)>("SELECT deleted_at,expires_at_us,(SELECT count(*) FROM legacy_admin_extend_manifest),(SELECT count(*) FROM admin_extend_requests) FROM user_subscriptions WHERE id='old'").fetch_one(&pool).await.unwrap(),(3,2,0,0));
    }
    if version == 61 {
        assert_eq!(sqlx::query_as::<_,(String,i64,i64,i64)>("SELECT status,consumed_us,(SELECT count(*) FROM legacy_admin_issue_manifest),(SELECT count(*) FROM admin_issue_requests) FROM subscription_reset_cards WHERE id='c'").fetch_one(&pool).await.unwrap(),("consumed".into(),5,0,0));
    }
    if version == 60 {
        assert_eq!(sqlx::query_as::<_,(i64,i64,i64)>("SELECT deleted_at,(SELECT count(*) FROM legacy_admin_weekly_manifest),(SELECT count(*) FROM admin_weekly_requests) FROM user_subscriptions WHERE id='old'").fetch_one(&pool).await.unwrap(),(3,0,0));
    }
    if version == 59 {
        assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT deleted_at,(SELECT count(*) FROM subscription_admin_events) FROM user_subscriptions WHERE id='old'").fetch_one(&pool).await.unwrap(),(3,0));
    }
    if version == 58 {
        let r:(String,String,i64,i64,i64,i64)=sqlx::query_as("SELECT s.status,p.status,(SELECT count(*) FROM subscription_expiry_verified),(SELECT count(*) FROM subscription_expiry_queue),(SELECT count(*) FROM subscription_reset_cards),(SELECT count(*) FROM sqlite_schema WHERE type='index' AND name='subscription_expiry_active') FROM user_subscriptions s CROSS JOIN pending_subscriptions p").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("active".into(), "PENDING".into(), 0, 0, 0, 1));
    }
    if version == 57 {
        let row:(String,i64,i64,i64)=sqlx::query_as("SELECT status,consumed_us,(SELECT count(*) FROM reset_card_replays),(SELECT count(*) FROM legacy_reset_replay_manifest) FROM subscription_reset_cards").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("consumed".into(), 5, 0, 0));
    }
    if version == 56 {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT reset_card_count,(SELECT count(*) FROM subscription_reset_cards),(SELECT count(*) FROM legacy_reset_card_manifest) FROM legacy_pending_manifest").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (5, 0, 0));
    }
    if version == 55 {
        let row:(String,i64,i64,i64)=sqlx::query_as("SELECT status,updated_at_us,(SELECT count(*) FROM legacy_pending_manifest),(SELECT count(*) FROM default_subscription_jobs) FROM pending_subscriptions WHERE id='prior'").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("PENDING".into(), 456, 0, 0));
    }
    if version == 54 {
        let row:(String,i64,i64,i64,i64)=sqlx::query_as("SELECT default_balance,json_array_length(subscriptions),(SELECT count(*) FROM default_subscription_jobs),(SELECT count(*) FROM pending_subscriptions),(SELECT count(*) FROM user_subscriptions) FROM effective_user_creation_policy").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("1.00000001".into(), 1, 0, 0, 0));
    }
    if version == 53 {
        let rows:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_user_creation_defaults),(SELECT count(*) FROM effective_user_creation_balance)").fetch_one(&pool).await.unwrap();
        assert_eq!(rows, (0, 0));
    }
    if matches!(version, 52 | 53) {
        let row:(String,i64,i64,i64)=sqlx::query_as("SELECT recharge_balance,(SELECT count(*) FROM user_creation_policy),(SELECT count(*) FROM user_creation_audit),(SELECT count(*) FROM admin_wallet_events) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("2.12345678".into(), 0, 0, 0));
    }
    if version == 51 {
        let row: (String, Option<String>) = sqlx::query_as(
            "SELECT actual_cost,source_account_platform FROM legacy_usage_history WHERE id='old'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, ("0.0000000001".into(), None));
    }
    if version == 50 {
        let counts: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM user_attribute_definitions),(SELECT count(*) FROM user_attribute_values),(SELECT count(*) FROM legacy_attribute_manifest)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0, 0));
    }
    if version == 48 {
        let r:(String,String,i64,i64,i64)=sqlx::query_as("SELECT id,hex(envelope),(SELECT count(*) FROM legacy_stock_manifest),(SELECT count(*) FROM legacy_plan_stock),(SELECT count(*) FROM legacy_order_inventory) FROM visible_payment_orders").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("old".into(), "1234".into(), 0, 0, 0));
    }
    if version == 49 {
        let r:(String,String,i64,i64,i64,i64)=sqlx::query_as("SELECT status,hex(envelope),(SELECT count(*) FROM order_cancellations),(SELECT count(*) FROM order_wallet_releases),(SELECT stock_frozen FROM current_plan_stock WHERE id='plan'),(SELECT count(*) FROM current_order_inventory WHERE id='old' AND inventory_status='RESERVED') FROM payment_history_records WHERE kind='order' AND id='old'").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("PENDING".into(), "1234".into(), 0, 0, 1, 1));
    }
    if version == 47 {
        let r:(String,String,String,i64,i64)=sqlx::query_as("SELECT a.operator,a.actor_kind,hex(r.envelope),(SELECT count(*) FROM visible_payment_orders),(SELECT count(*) FROM refund_provider_manifest) FROM payment_order_archives a JOIN payment_history_records r ON r.id=a.order_id").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("admin".into(), "admin".into(), "1234".into(), 0, 0));
    }
    if version == 46 {
        let r:(String,String,i64)=sqlx::query_as("SELECT id,hex(envelope),(SELECT count(*) FROM payment_order_archives) FROM visible_payment_orders").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("old".into(), "1234".into(), 0));
    }
    if version == 45 {
        let r: (String, i64) = sqlx::query_as(
            "SELECT role,(SELECT count(*) FROM admin_compliance_receipts) FROM users WHERE id='u'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(r, ("admin".into(), 0));
    }
    if version == 44 {
        let r:(String,String,i64,i64,String)=sqlx::query_as("SELECT id,source_id,(SELECT count(*) FROM legacy_payment_config),(SELECT count(*) FROM payment_feature_flags),frozen_bonus_balance FROM payment_history_records,legacy_payment_order_manifest,wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(
            r,
            (
                "prior-order".into(),
                "prior-source".into(),
                0,
                0,
                "0.00000007".into()
            )
        );
    }
    if version == 43 {
        let r:(String,i64,i64)=sqlx::query_as("SELECT frozen_bonus_balance,(SELECT count(*) FROM payment_history_records),(SELECT count(*) FROM legacy_payment_order_manifest) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("1.00000007".into(), 0, 0));
    }
    if version == 42 {
        let r:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM restored_wallet_history),native_dispatch,(SELECT count(*) FROM legacy_wallet_history_manifest) FROM installation").fetch_one(&pool).await.unwrap();
        assert_eq!(r, (2, 0, 0));
    }
    if version == 41 {
        let r:(String,i64,i64,i64)=sqlx::query_as("SELECT frozen_bonus_balance,(SELECT count(*) FROM legacy_wallet_holds),(SELECT count(*) FROM legacy_payment_refunds),(SELECT count(*) FROM legacy_hold_manifest) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(r, ("0.00000007".into(), 0, 0, 0));
    }
    if version == 40 {
        let state:(String,i64,i64,i64)=sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM legacy_grant_openings),(SELECT count(*) FROM legacy_grant_manifest),(SELECT count(*) FROM wallet_recharge_policy) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(state, ("8.00000001".into(), 0, 0, 0));
    }
    if version == 39 {
        let state:(String,i64,i64,i64)=sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM admin_wallet_events),(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM wallet_recharge_policy) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(state, ("8.00000001".into(), 0, 0, 0));
    }
    if version == 38 {
        let counts:(i64,i64,i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_point_details),(SELECT count(*) FROM legacy_point_manifest),(SELECT count(*) FROM wallet_usage_debits),(SELECT records FROM legacy_wallet_history_manifest),(SELECT amount FROM legacy_wallet_history WHERE id='original')").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0, 0, 1, "-0.00000001".into()));
    }
    if version == 36 {
        let preserved:(bool,bool,i64,i64)=sqlx::query_as("SELECT r.created_at IS NULL AND r.updated_at IS NULL,t.created_at IS NULL AND t.updated_at IS NULL,(SELECT count(*) FROM legacy_level_ref_manifest),(SELECT count(*) FROM legacy_level_tier_refs) FROM user_level_rules r JOIN user_level_tiers t ON t.rule_id=r.id WHERE r.is_default=1 AND t.sort_order=0").fetch_one(&pool).await.unwrap();
        assert_eq!(preserved, (true, true, 0, 0));
    }
    if version == 35 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_admin_edit_events")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 37 {
        let row:(String,String,i64,i64,String)=sqlx::query_as("SELECT d.public_id,d.amount,d.created_at_us,(SELECT count(*) FROM legacy_wallet_history_manifest),w.recharge_balance FROM wallet_usage_debits d JOIN wallet_balances w USING(user_id)").fetch_one(&pool).await.unwrap();
        assert!(uuid::Uuid::parse_str(&row.0).is_ok());
        assert_eq!(
            (row.1.as_str(), row.2, row.3, row.4.as_str()),
            ("-1.00000000", 1, 0, "0.00000000")
        );
        drop(Store::open(&path).await.unwrap());
        assert_eq!(
            row.0,
            sqlx::query_scalar::<_, String>("SELECT public_id FROM wallet_usage_debits")
                .fetch_one(&pool)
                .await
                .unwrap()
        );
    }
    if version == 34 {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM groups WHERE deleted_at IS NULL),(SELECT count(*) FROM composite_model_routes),(SELECT count(*) FROM legacy_composite_route_manifest)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (1, 0, 0));
    }
    if version == 33 {
        let row:(String,i64,Option<i64>,Option<String>,i64)=sqlx::query_as("SELECT b.account_id,b.priority,g.default_validity_days,g.duplicate_operation_id,(SELECT count(*) FROM group_duplicate_receipts) FROM upstream_account_groups b JOIN groups g ON g.id=b.group_id").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("a".into(), 50, None, None, 0));
    }
    if version == 32 {
        assert!(
            sqlx::query_scalar::<_, bool>(
                "SELECT admin_config IS NULL FROM groups WHERE name='default'"
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        );
    }
    if version == 29 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_directory_profiles")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    if version == 28 {
        assert!(sqlx::query_scalar::<_,bool>("SELECT tariff='messages-v1' AND cache_read=0 AND kind='sync' AND endpoint='/v1/messages' AND actual_cost='0.00000100' AND (SELECT count(*) FROM wallet_usage_debits)=0 FROM native_usage_history WHERE id='old'").fetch_one(&pool).await.unwrap());
    }
    if version == 27 {
        assert!(sqlx::query_scalar::<_,bool>("SELECT quota_projection IS NULL AND envelope=zeroblob(64) AND NOT EXISTS(SELECT 1 FROM account_weekly_observation) FROM upstream_account_data WHERE account_id='p'").fetch_one(&pool).await.unwrap());
    }
    if version == 26 {
        assert!(sqlx::query_scalar::<_,bool>("SELECT status='inactive' AND schedulable=0 AND rate_limited_at IS NULL AND rate_limit_reset_at IS NULL AND overload_until IS NULL AND fable_limit_until IS NULL FROM upstream_account_data WHERE account_id='p'").fetch_one(&pool).await.unwrap());
    }
    if version == 25 {
        let old:(bool,bool,bool,i64,String)=sqlx::query_as("SELECT response_model IS NULL,upstream_request_id IS NULL,(SELECT admin_doc IS NULL FROM legacy_usage_history),(SELECT count(*) FROM legacy_admin_usage_manifest),(SELECT source_id FROM legacy_usage_manifest) FROM message_calls").fetch_one(&pool).await.unwrap();
        assert_eq!(old, (true, true, true, 0, "old-source".into()));
    }
    if version == 24 {
        let audit: (String,i64) = sqlx::query_as("SELECT source_id,(SELECT count(*) FROM sqlite_schema WHERE type='index' AND name IN ('message_review_pending','message_review_state')) FROM legacy_error_manifest").fetch_one(&pool).await.unwrap();
        assert_eq!(audit, ("fixture".into(), 2));
    }
    if version == 23 {
        assert_eq!(sqlx::query_as::<_,(bool,i64)>("SELECT allow_user_view_error_requests,(SELECT count(*) FROM legacy_error_manifest) FROM panel_settings").fetch_one(&pool).await.unwrap(),(true,0));
    }
    if version == 30 {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM email_login_identities),(SELECT count(*) FROM legacy_email_identity_manifest),(SELECT count(*) FROM user_restore_audit)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0, 0));
    }
    if version == 22 {
        let row:(bool,i64)=sqlx::query_as("SELECT allow_user_view_error_requests,(SELECT count(*) FROM user_error_events) FROM panel_settings WHERE singleton=1").fetch_one(&pool).await.unwrap();
        assert_eq!(row, (false, 0));
    }
    if version == 21 {
        let audit:(bool,i64,i64,String)=sqlx::query_as("SELECT native_dispatch,(SELECT count(*) FROM legacy_usage_history),(SELECT count(*) FROM legacy_usage_manifest),(SELECT actual_cost FROM usage_cost_events WHERE id='e') FROM installation").fetch_one(&pool).await.unwrap();
        assert_eq!(audit, (false, 0, 0, "0.0000000001".into()));
    }
    if matches!(version, 20 | 24 | 25) {
        let row:(String,Option<String>,Option<i64>,String,i64) = sqlx::query_as("SELECT state,requested_model,duration_ms,e.actual_cost,(SELECT count(*) FROM wallet_usage_debits) FROM message_calls JOIN usage_cost_events e USING(id)").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("settled".into(), None, None, "0.00000100".into(), 0));
    }
    if version == 19 {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM wallet_usage_debits),(SELECT count(*) FROM message_calls),(SELECT count(*) FROM usage_cost_events)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (1, 0, 0));
    }
    if version == 18 {
        let state: (String, i64, i64) = sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM wallet_usage_debits) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(state, ("1.25000000".into(), 0, 0));
    }
    if version == 17 {
        assert!(
            !sqlx::query_scalar::<_, bool>("SELECT native_dispatch FROM installation")
                .fetch_one(&pool)
                .await
                .unwrap()
        );
    }
    if version == 16 {
        let missing: bool = sqlx::query_scalar(
            "SELECT model_forwarding IS NULL FROM groups WHERE id='old-candidate'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(missing);
    }
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT allow_ungrouped_key_scheduling FROM panel_settings WHERE singleton=1"
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    );
    if version == 14 {
        let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_personal_key_stage),(SELECT count(last_used_at) FROM personal_keys)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0));
        let prior:(String,String,String,i64)=sqlx::query_as("SELECT user_id,status,quota_used,length(envelope) FROM personal_keys WHERE id='prior-key'").fetch_one(&pool).await.unwrap();
        assert_eq!(
            prior,
            ("u".into(), "inactive".into(), "1.00000001".into(), 64)
        );
    }
    if version == 13 {
        let counts: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM legacy_identity_stage),(SELECT count(*) FROM legacy_identity_channel_stage),(SELECT count(*) FROM users)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0, 1));
    }
    if version == 12 {
        let row:(String,i64,i64)=sqlx::query_as("SELECT proxy_id,(SELECT count(*) FROM upstream_account_data),(SELECT count(*) FROM account_import_receipts) FROM upstream_accounts").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("p".into(), 0, 0));
    }
    if version == 11 {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM upstream_proxy_refs)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0, 0));
    }
    if version == 31 {
        let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM user_group_overrides),(SELECT count(*) FROM legacy_group_override_manifest)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (0, 0));
    }
    if version == 10 {
        let row:(String,i64,String,bool,bool)=sqlx::query_as("SELECT k.name,length(k.envelope),k.quota_used,k.window_5h_us IS NULL,r.original_fields IS NULL FROM personal_keys k JOIN key_create_receipts r ON k.id=r.key_id WHERE k.user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(row, ("retained".into(), 64, "0".into(), true, true));
    }
    assert_eq!(
        sqlx::query_as::<_, (String, bool, bool)>(
            "SELECT sid,backend_mode_enabled,usage_guide_enabled FROM auth_sessions,panel_settings"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        ("prior".into(), false, false)
    );
    let policy:(bool,bool,i64)=sqlx::query_as("SELECT step_up_enabled,mfa_verified,step_up_until FROM panel_settings CROSS JOIN auth_sessions WHERE sid='prior'").fetch_one(&pool).await.unwrap();
    assert_eq!(policy, (false, false, 0));
    let switches: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('panel_settings') WHERE name IN ('totp_enabled','passkey_enabled')"
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(switches, 0);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM legacy_user_stage")
            .fetch_one(&pool)
            .await
            .unwrap(),
        i64::from(version >= 6)
    );
    assert_eq!(
        sqlx::query_as::<_, (String, Option<String>, String)>(
            "SELECT user_id,staged_id,recharge_balance FROM wallet_balances"
        )
        .fetch_all(&pool)
        .await
        .unwrap(),
        vec![(
            "u".into(),
            None,
            if matches!(version, 52 | 53) {
                "2.12345678"
            } else {
                "0.00000000"
            }
            .into()
        )]
    );
    if version == 7 {
        let after: (String,i64,i64,i64) = sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM legacy_group_stage),(SELECT count(*) FROM legacy_grant_stage),(SELECT count(*) FROM legacy_subscription_stage) FROM wallet_balances WHERE user_id='u'").fetch_one(&pool).await.unwrap();
        assert_eq!(after, ("1.25000000".into(), 0, 0, 0));
    }
    if version == 8 {
        let counts:(i64,i64,String,String)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_grant_stage),(SELECT count(*) FROM user_allowed_groups),(SELECT name FROM groups),(SELECT user_id FROM user_level_assignments)").fetch_one(&pool).await.unwrap();
        assert_eq!(counts, (1, 0, "default".into(), "u".into()));
    }
    if version == 9 {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM personal_keys")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn scheduling_threshold_upgrade_preserves_v222_accounts_and_starts_without_policy_rows() {
    let (_tmp, path, db) = previous_database(222).await;
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('fixture','prior account','openai','apikey')")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let (accounts,settings):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM upstream_accounts WHERE id='fixture'),(SELECT count(*) FROM scheduling_threshold_settings)")
        .fetch_one(&db).await.unwrap();
    assert_eq!((accounts, settings), (1, 0));
}

#[tokio::test]
async fn v429_upgrade_keeps_unsampled_account_settings_distinct_from_an_empty_snapshot() {
    let (_tmp, path, db) = previous_database(429).await;
    sqlx::raw_sql("INSERT INTO legacy_account_creation_manifest VALUES(1,'source',1);
        INSERT INTO legacy_account_creation_times VALUES('source-account',0);
        INSERT INTO legacy_account_kinds(account_id,platform,account_type) VALUES('source-account','grok','oauth');")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let records:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_account_kinds),
        (SELECT count(*) FROM legacy_account_export_manifest),(SELECT count(*) FROM legacy_account_export_settings)")
        .fetch_one(&db).await.unwrap();
    assert_eq!(records, (1, 0, 0));
}

#[tokio::test]
async fn existing_live_grants_keep_their_deadline_and_original_retention() {
    for version in [422, 423, 427, 428, 442] {
        let (_tmp, path, db) = previous_database(version).await;
        sqlx::raw_sql(
        "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
         INSERT INTO groups(id,name,platform) VALUES('g','live','openai');
         INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
         VALUES('k','u','old','{}','then','then','then');
         INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms)
         VALUES(zeroblob(32),'u','k','g',11999,180000);"
    ).execute(&db).await.unwrap();
        for _ in 0..2 {
            drop(Store::open(&path).await.unwrap());
            let row: (i64, i64, Option<i64>, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT expires_ms,lease_until_ms,heartbeat_ms,closed_ms,ended_mapping_until_ms FROM live_call_identities
             WHERE call_hash=zeroblob(32) AND user_id='u' AND key_id='k' AND group_id='g'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
            assert_eq!(row, (180000, 71000, None, None, None));
            let source: Option<String> = sqlx::query_scalar(
                "SELECT source_controller FROM live_call_identities WHERE call_hash=zeroblob(32)",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            assert_eq!(source, None);
        }
    }
}

#[tokio::test]
async fn imported_live_slots_require_an_account_origin_and_expire_independently() {
    let (_tmp, path, db) = previous_database(427).await;
    drop(Store::open(&path).await.unwrap());
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','old@example.test','unused','user');
        INSERT INTO groups(id,name,platform) VALUES('g','live','openai');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
        VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','fixture','openai','apikey');
        INSERT INTO legacy_account_creation_manifest(singleton,source_id,accounts) VALUES(1,'paired',1);
        INSERT INTO legacy_account_creation_times(account_id,created_us) VALUES('old',1000000);")
        .execute(&db).await.unwrap();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis();
    for deadline in [Some(now + 59000), Some(now + 59000), Some(now - 1), None] {
        sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,
            source_mapping_until_ms,source_account_id,source_lease_hash,source_lease_until_ms)
            VALUES(randomblob(32),'u','k','g',?,?,?,'old',?,?)")
            .bind(now-5000).bind(now+120000).bind(now+180000)
            .bind(deadline.map(|end| vec![u8::from(end>now);32])).bind(deadline)
            .execute(&db).await.unwrap();
    }
    let occupied = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT coalesce(sum(occupied),0) FROM live_bound_account_load WHERE account_id='a'",
        )
        .fetch_one(&db)
    };
    assert_eq!(occupied().await.unwrap(), 0);
    sqlx::query("INSERT INTO account_import_origins VALUES('paired','old','a',zeroblob(32),'{}')")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(occupied().await.unwrap(), 1);
    sqlx::query("UPDATE live_call_identities SET closed_ms=? WHERE source_lease_until_ms>?")
        .bind(now)
        .bind(now)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(occupied().await.unwrap(), 0);

    // A process can exit after marking a call closed but before releasing the
    // three Redis memberships. The target tracks each observed expiry independently.
    sqlx::query("INSERT INTO live_slot_inventory_source VALUES(1,'paired')")
        .execute(&db)
        .await
        .unwrap();
    for (dimension, principal, until) in [
        ("account", "old", now + 60_000),
        ("user", "u", now - 1),
        ("api_key", "k", now + 60_000),
    ] {
        sqlx::query("INSERT INTO live_imported_slots VALUES(?,?,zeroblob(32),?)")
            .bind(dimension)
            .bind(principal)
            .bind(until)
            .execute(&db)
            .await
            .unwrap();
    }
    let counts = || {
        sqlx::query_as::<_,(i64,i64)>("SELECT
        (SELECT count(DISTINCT slot) FROM live_concurrency_slots WHERE user_id='u' AND until_ms>?1),
        (SELECT count(DISTINCT slot) FROM live_key_concurrency_slots WHERE key_id='k' AND user_id='u' AND until_ms>?1)")
        .bind(now).fetch_one(&db)
    };
    assert_eq!(counts().await.unwrap(), (0, 1));
    assert_eq!(occupied().await.unwrap(), 1);
    sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,closed_ms)
        VALUES(zeroblob(32),'u','k','g',1,100,90)").execute(&db).await.unwrap();
    let store = Store::open(&path).await.unwrap();
    for _ in 0..2 {
        store.expire_live_records().await.unwrap();
        assert_eq!(counts().await.unwrap(), (0, 1));
        assert_eq!(occupied().await.unwrap(), 1);
        let remaining: (i64, i64, i64) = sqlx::query_as(
            "SELECT
            (SELECT count(*) FROM live_imported_slots),
            (SELECT count(*) FROM live_call_identities),
            (SELECT count(*) FROM live_slot_inventory_source)",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(remaining, (2, 4, 1));
    }
}

#[tokio::test]
async fn upgrading_v424_and_v425_keeps_ws_and_streaming_http_usage_distinct() {
    for version in [424, 425] {
        let (_tmp, path, db) = previous_database(version).await;
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','fixture','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','fixture','openai','apikey')")
        .execute(&db).await.unwrap();
        for (id, stream, compact) in [("ws", None, false), ("http", Some(true), true)] {
            sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,
            explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,
            state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,tariff,responses_http_stream,native_compaction_v2)
            VALUES(?,'u','k','a',randomblob(32),zeroblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,
            'settled',2,1,0,'0.00000100','0.00000100','responses-mini-v1',?,?)")
            .bind(id).bind(stream).bind(compact).execute(&db).await.unwrap();
        }
        drop(Store::open(&path).await.unwrap());
        let rows: Vec<(String,String,i64,bool,bool,Option<String>)> = sqlx::query_as(
        "SELECT id,kind,raw_kind,compaction,responses_ws_bridge,grok_compact FROM visible_native_usage_history ORDER BY id")
        .fetch_all(&db).await.unwrap();
        assert_eq!(
            rows,
            vec![
                ("http".into(), "stream".into(), 2, true, false, None),
                ("ws".into(), "ws_v2".into(), 3, false, false, None),
            ]
        );
        assert!(
            sqlx::query("UPDATE message_calls SET responses_ws_bridge=1 WHERE id='http'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn v426_manual_grok_credential_replacement_invalidates_old_ws_grants() {
    let (_tmp, path, db) = previous_database(426).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('g','fixture','grok','oauth');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
        VALUES('g',zeroblob(64),zeroblob(32),'fixture',0,1,1,10000,1)")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let grant = || {
        sqlx::query_scalar::<_,Vec<u8>>(
        "SELECT coalesce(grok_oauth_grant_tag,credential_tag) FROM upstream_account_data WHERE account_id='g'"
    ).fetch_one(&db)
    };
    let before = grant().await.unwrap();
    assert_eq!(before, vec![0; 32]);
    sqlx::query(
        "UPDATE upstream_account_data SET credential_tag=randomblob(32) WHERE account_id='g'",
    )
    .execute(&db)
    .await
    .unwrap();
    let replaced = grant().await.unwrap();
    assert_ne!(replaced, before);
    sqlx::query(
        "UPDATE upstream_account_data SET credential_tag=zeroblob(32) WHERE account_id='g'",
    )
    .execute(&db)
    .await
    .unwrap();
    let restored = grant().await.unwrap();
    assert_ne!(restored, before);
    assert_ne!(restored, replaced);
}

// Paid receipts originate in an installed database. Leave uninstalled and
// migrated database fixtures separate so provenance checks stay effective.
async fn previous_native_billing_database(
    version: usize,
) -> (tempfile::TempDir, std::path::PathBuf, SqlitePool) {
    let fixture = previous_database(version).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&fixture.2)
        .await
        .unwrap();
    fixture
}

async fn previous_database(
    version_number: usize,
) -> (tempfile::TempDir, std::path::PathBuf, SqlitePool) {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("migrations");
    fs::create_dir(&old).unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for file in fs::read_dir(source).unwrap() {
        let file = file.unwrap();
        let name = file.file_name();
        let version = name
            .to_str()
            .and_then(|s| s.split_once('_'))
            .and_then(|(v, _)| v.parse::<usize>().ok());
        if version.is_some_and(|v| v <= version_number) {
            fs::copy(file.path(), old.join(name)).unwrap();
        }
    }
    let path = tmp.path().join("previous.sqlite");
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    Migrator::new(old).await.unwrap().run(&db).await.unwrap();
    let latest: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(usize::try_from(latest).unwrap(), version_number);
    (tmp, path, db)
}

#[tokio::test]
async fn ops_settings_upgrade_preserves_percent_threshold_and_starts_without_overrides() {
    let (_tmp, path, db) = previous_database(223).await;
    sqlx::query(
        "INSERT INTO scheduling_threshold_settings VALUES('account_scheduling_thresholds',?)",
    )
    .bind(r#"{"openai":80}"#)
    .execute(&db)
    .await
    .unwrap();
    drop(Store::open(&path).await.unwrap());
    let (raw, count): (String, i64) = sqlx::query_as(
        "SELECT value,(SELECT count(*) FROM ops_settings) FROM scheduling_threshold_settings",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(raw, r#"{"openai":80}"#);
    assert_eq!(count, 0);
}

#[tokio::test]
async fn responses_http_upgrade_preserves_old_transports_and_debits() {
    check_receipt_upgrade(224).await;
}

#[tokio::test]
async fn native_compaction_upgrade_keeps_prior_http_calls_and_debits() {
    check_receipt_upgrade(226).await;
}

#[tokio::test]
async fn legacy_compact_upgrade_preserves_native_v2_history() {
    check_receipt_upgrade(227).await;
}

async fn check_receipt_upgrade(version: usize) {
    let (_tmp, path, db) = previous_database(version).await;
    sqlx::raw_sql("
        INSERT INTO users(id,email,password_hash,role) VALUES('u','upgrade@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
          VALUES('k','u','fixture','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type)
          VALUES('a','Messages','anthropic','apikey'),('o','Responses','openai','apikey');
    ").execute(&db).await.unwrap();
    for (id, account, model, tariff, stream) in [
        ("1", "a", "claude-haiku-4-5", "messages-v1", false),
        ("2", "a", "claude-haiku-4-5", "messages-v1", true),
        ("3", "o", "gpt-4.1-mini", "responses-mini-v1", false),
    ] {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,
            explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,
            state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,tariff,anthropic_stream)
            VALUES(?,'u','k',?,randomblob(32),zeroblob(32),1,?,100000000,10000,0,0,'UTC','0',1,
            'settled',2,1,0,'0.00000100','0.00000100',?,?)")
            .bind(id).bind(account).bind(model).bind(tariff).bind(stream).execute(&db).await.unwrap();
    }
    if version >= 226 {
        sqlx::query("UPDATE message_calls SET responses_http_stream=1 WHERE id='3'")
            .execute(&db)
            .await
            .unwrap();
    }
    if version == 227 {
        sqlx::query("UPDATE message_calls SET native_compaction_v2=1 WHERE id='3'")
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO wallet_usage_debits SELECT key_id,request_tag,user_id,payload_tag,
        '-0.00000100','0','-0.00000100','1','0.99999900','0','0',2,'00000000-0000-4000-8000-' || printf('%012d',id) FROM message_calls")
        .execute(&db).await.unwrap();
    let history = "SELECT id,kind,raw_kind,raw_stream,endpoint,actual_cost FROM native_usage_history ORDER BY id";
    type Usage = (String, String, i64, bool, String, String);
    let before = sqlx::query_as::<_, Usage>(history)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(
        before.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        [
            "sync",
            "stream",
            if version >= 226 { "stream" } else { "ws_v2" }
        ]
    );
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        assert_eq!(
            sqlx::query_as::<_, Usage>(history)
                .fetch_all(&db)
                .await
                .unwrap(),
            before
        );
        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*),count(responses_http_stream),sum(compaction),
            (SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            counts,
            (3, i64::from(version >= 226), i64::from(version == 227), 3)
        );
    }
}

#[tokio::test]
async fn forbidden_counter_upgrade_preserves_v225_runtime_and_starts_empty() {
    let (_tmp, path, db) = previous_database(225).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type)
          VALUES('prior','prior','openai','apikey');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,
          concurrency,priority,rate_units,auto_pause,status,schedulable,rate_limit_reset_at,temp_unschedulable_until)
          VALUES('prior',randomblob(64),randomblob(32),'fixture',0,2,1,10000,1,'error',0,321,432);")
        .execute(&db).await.unwrap();
    let snapshot = "SELECT envelope,credential_tag,status,schedulable,rate_limit_reset_at,temp_unschedulable_until
        FROM upstream_account_data WHERE account_id='prior'";
    type State = (Vec<u8>, Vec<u8>, String, bool, i64, i64);
    let before = sqlx::query_as::<_, State>(snapshot)
        .fetch_one(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        assert_eq!(
            sqlx::query_as::<_, State>(snapshot)
                .fetch_one(&db)
                .await
                .unwrap(),
            before
        );
        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM openai_forbidden_counts),
            (SELECT count(*) FROM message_calls),(SELECT count(*) FROM wallet_usage_debits)",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(counts, (0, 0, 0));
    }
}

#[tokio::test]
async fn opencode_usage_upgrade_starts_disabled_and_keeps_saved_values_on_reopen() {
    let (_tmp, path, db) = previous_database(228).await;
    drop(Store::open(&path).await.unwrap());
    let name = Store::OPENCODE_GO_USAGE_SETTINGS;
    let read = "SELECT value FROM opencode_go_usage_settings WHERE name=?";
    assert!(
        sqlx::query_scalar::<_, String>(read)
            .bind(name)
            .fetch_optional(&db)
            .await
            .unwrap()
            .is_none()
    );
    let value = r#"{"enabled":true,"interval_minutes":60,"debounce_minutes":10}"#;
    sqlx::query("INSERT INTO opencode_go_usage_settings(name,value) VALUES(?,?)")
        .bind(name)
        .bind(value)
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, String>(read)
            .bind(name)
            .fetch_one(&db)
            .await
            .unwrap(),
        value
    );
}

#[tokio::test]
async fn opencode_group_upgrade_keeps_unreadable_legacy_rows_pending() {
    let (_tmp, path, db) = previous_database(229).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type)
        VALUES('legacy','legacy','opencode_go','apikey');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
        VALUES('legacy',zeroblob(64),randomblob(32),'old',0,1,1,10000,1);")
        .execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        assert!(
            sqlx::query_scalar::<_, bool>(
                "SELECT opencode_usage_group IS NULL AND envelope=zeroblob(64)
            FROM upstream_account_data WHERE account_id='legacy'"
            )
            .fetch_one(&db)
            .await
            .unwrap()
        );
    }
}

#[tokio::test]
async fn opencode_scheduler_upgrade_preserves_the_group_and_only_marks_it_for_indexing() {
    let (_tmp, path, db) = previous_database(230).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('old','old','opencode_go','apikey');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,opencode_usage_group)
        VALUES('old',zeroblob(64),randomblob(32),'old',0,1,1,10000,1,hex(zeroblob(32)));").execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let state:(bool,bool,bool,bool)=sqlx::query_as("SELECT envelope=zeroblob(64),opencode_usage_group=hex(zeroblob(32)),
            EXISTS(SELECT 1 FROM opencode_usage_schedule WHERE account_id='old' AND dirty=1),
            NOT EXISTS(SELECT 1 FROM opencode_usage_leader) FROM upstream_account_data WHERE account_id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(state, (true, true, true, true));
    }
}

#[tokio::test]
async fn ollama_settings_upgrade_from_231_preserves_existing_opencode_settings() {
    let (_tmp, path, db) = previous_database(231).await;
    let other = r#"{"enabled":true,"interval_minutes":25}"#;
    sqlx::query("INSERT INTO opencode_go_usage_settings VALUES('opencode_go_usage_settings',?)")
        .bind(other)
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ollama_cloud_usage_settings")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let raw = r#"{ "enabled":false, "interval_minutes":60 }"#;
    sqlx::query("INSERT INTO ollama_cloud_usage_settings VALUES('ollama_cloud_usage_settings',?)")
        .bind(raw)
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    let saved:(String,String)=sqlx::query_as("SELECT (SELECT value FROM ollama_cloud_usage_settings),(SELECT value FROM opencode_go_usage_settings)").fetch_one(&db).await.unwrap();
    assert_eq!(saved, (raw.to_owned(), other.to_owned()));
}

#[tokio::test]
async fn ollama_group_upgrade_preserves_unreadable_rows_and_prior_settings_on_reopen() {
    let (_tmp, path, db) = previous_database(232).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('legacy','legacy','anthropic','apikey');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,opencode_usage_group)
        VALUES('legacy',zeroblob(64),randomblob(32),'legacy',0,1,1,10000,1,'');
        INSERT INTO ollama_cloud_usage_settings VALUES('ollama_cloud_usage_settings','{}');")
        .execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let row:(bool,bool,bool,String)=sqlx::query_as("SELECT ollama_usage_group IS NULL,opencode_usage_group='',envelope=zeroblob(64),(SELECT value FROM ollama_cloud_usage_settings) FROM upstream_account_data WHERE account_id='legacy'").fetch_one(&db).await.unwrap();
        assert_eq!(row, (true, true, true, "{}".into()));
    }
}

#[tokio::test]
async fn ollama_scheduler_upgrade_preserves_the_group_and_leaves_global_refresh_disabled() {
    let (_tmp, path, db) = previous_database(233).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('legacy','legacy','openai','apikey');
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,opencode_usage_group,ollama_usage_group,last_used_us)
        VALUES('legacy',zeroblob(64),randomblob(32),'legacy',0,1,1,10000,1,'',hex(zeroblob(32)),12345);")
        .execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let result:(bool,bool,bool,bool,bool)=sqlx::query_as("SELECT envelope=zeroblob(64) AND ollama_usage_group=hex(zeroblob(32)),last_used_us=12345,
            EXISTS(SELECT 1 FROM ollama_usage_schedule WHERE account_id='legacy' AND dirty=1),
            NOT EXISTS(SELECT 1 FROM ollama_usage_leader),NOT EXISTS(SELECT 1 FROM ollama_cloud_usage_settings)
            FROM upstream_account_data WHERE account_id='legacy'").fetch_one(&db).await.unwrap();
        assert_eq!(result, (true, true, true, true, true));
    }
}

#[tokio::test]
async fn ollama_archive_upgrade_keeps_old_bindings_and_starts_without_archived_sessions() {
    let (_tmp, path, db) = previous_database(234).await;
    sqlx::raw_sql("INSERT INTO legacy_account_creation_times VALUES('source-account',127);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('bound','old','openai','apikey');
        INSERT INTO account_import_origins VALUES('source','source-account','bound',zeroblob(32),'{}');")
        .execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let result:(i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_ollama_usage),
            t.created_us,b.account_id FROM legacy_account_creation_times t JOIN account_import_origins b
            ON t.account_id=b.source_account_id WHERE b.source_id='source'").fetch_one(&db).await.unwrap();
        assert_eq!(result, (0, 127, "bound".into()));
    }
}

#[tokio::test]
async fn deletion_archive_upgrade_preserves_known_source_ids_without_guessing_deletions() {
    let (_tmp, path, db) = previous_database(235).await;
    sqlx::raw_sql(
        "INSERT INTO legacy_account_creation_times VALUES('example',7);
        INSERT INTO legacy_account_scheduling VALUES('example','inactive',0,NULL);",
    )
    .execute(&db)
    .await
    .unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let state:(String,bool,i64)=sqlx::query_as("SELECT status,schedulable,
            (SELECT count(*) FROM legacy_account_deletions) FROM legacy_account_scheduling WHERE account_id='example'")
            .fetch_one(&db).await.unwrap();
        assert_eq!(state, ("inactive".into(), false, 0));
    }
}

#[tokio::test]
async fn versioned_price_upgrade_preserves_236_receipts_and_their_transports() {
    let (_tmp, path, db) = previous_database(236).await;
    sqlx::raw_sql(
        "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
         INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
             VALUES('k','u','old key','{}','then','then','then');
         INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');"
    ).execute(&db).await.unwrap();
    for (id, tariff, model, stream) in [
        ("messages", "messages-v1", "claude-haiku-4-5", None),
        ("ws", "responses-mini-v1", "gpt-4.1-mini", None),
        ("sync", "responses-mini-v1", "gpt-4.1-mini", Some(false)),
        ("stream", "responses-mini-v1", "gpt-4.1-mini", Some(true)),
    ] {
        sqlx::query(
            "INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,
             model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
             measured_us,input_tokens,output_tokens,base_cost,actual_cost,tariff,responses_http_stream)
             VALUES(?,'u','k','a',randomblob(32),randomblob(32),1,?,100000000,10000,0,0,'UTC','0',1,
             'settled',2,0,0,'0.00000000','0.00000000',?,?)"
        ).bind(id).bind(model).bind(tariff).bind(stream).execute(&db).await.unwrap();
    }
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT id,kind FROM native_usage_history WHERE price_version IS NULL AND billing_model IS NULL AND responses_service_tier IS NULL ORDER BY id"
        ).fetch_all(&db).await.unwrap();
        assert_eq!(
            rows,
            [
                ("messages".into(), "sync".into()),
                ("stream".into(), "stream".into()),
                ("sync".into(), "sync".into()),
                ("ws".into(), "ws_v2".into())
            ]
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
                .fetch_one(&db)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn service_tier_upgrade_keeps_admin_rules_and_receipt_tiers_independent() {
    for version in [237, 238] {
        let (_tmp, path, db) = previous_database(version).await;
        sqlx::query("UPDATE panel_settings SET openai_ttft_mode='semantic'")
            .execute(&db)
            .await
            .unwrap();
        let raw = r#"{"rules":[{"scope":"all","action":"filter","service_tier":"priority"}]}"#;
        if version == 238 {
            sqlx::query("UPDATE panel_settings SET openai_fast_policy_settings=?")
                .bind(raw)
                .execute(&db)
                .await
                .unwrap();
        }
        for _ in 0..2 {
            drop(Store::open(&path).await.unwrap());
            let row: (String,Option<String>)=sqlx::query_as("SELECT openai_ttft_mode,openai_fast_policy_settings FROM panel_settings WHERE singleton=1").fetch_one(&db).await.unwrap();
            assert_eq!(
                row,
                ("semantic".into(), (version == 238).then(|| raw.to_owned()))
            );
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM native_usage_history WHERE responses_service_tier IS NOT NULL").fetch_one(&db).await.unwrap(),0);
        }
    }
}

#[tokio::test]
async fn priority_pricing_upgrade_keeps_pre_discount_receipts_at_priority() {
    let (_tmp, path, db) = previous_database(239).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
          VALUES('k','u','old key','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');")
        .execute(&db).await.unwrap();
    let insert = |discounted| {
        let (flag, value) = if discounted {
            (",priority_at_standard", ",1")
        } else {
            ("", "")
        };
        format!("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,
            explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            tariff,responses_service_tier{flag}) VALUES (?,'u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',
            100000000,10000,0,0,'UTC','0.00000000',1,'sending','responses-mini-v1',?{value})")
    };
    sqlx::query(&insert(false))
        .bind("old")
        .bind("priority")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let row: (String, bool) = sqlx::query_as(
            "SELECT responses_service_tier,priority_at_standard FROM message_calls WHERE id='old'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(row, ("priority".into(), false));
        assert!(
            sqlx::query("UPDATE message_calls SET priority_at_standard=1 WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
    let discounted = insert(true);
    for tier in [None, Some("flex"), Some("ultrafast")] {
        assert!(
            sqlx::query(&discounted)
                .bind("invalid")
                .bind(tier)
                .execute(&db)
                .await
                .is_err()
        );
    }
    sqlx::query(&discounted)
        .bind("new")
        .bind("priority")
        .execute(&db)
        .await
        .unwrap();
}

#[tokio::test]
async fn cost_order_upgrade_defaults_off_without_touching_existing_fast_policy() {
    let (_dir, path, db) = previous_database(240).await;
    sqlx::query("UPDATE panel_settings SET openai_fast_policy_settings='{}'")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let settings:(Option<String>,Option<String>,String)=sqlx::query_as("SELECT openai_low_upstream_rate_priority_enabled,openai_advanced_scheduler_enabled,openai_fast_policy_settings FROM panel_settings WHERE singleton=1").fetch_one(&db).await.unwrap();
        assert_eq!(settings, (None, None, "{}".into()));
    }
}

#[tokio::test]
async fn probe_archive_upgrade_preserves_live_runner_settings_and_prior_bindings() {
    let (_dir, path, db) = previous_database(241).await;
    sqlx::raw_sql("UPDATE billing_probe_settings SET enabled=0,interval_minutes=53,last_scan_minute=23;
      INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('bound','old','openai','apikey');
      INSERT INTO account_import_origins VALUES('source','old-id','bound',zeroblob(32),'{}');")
       .execute(&db).await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let row:(bool,i64,i64,i64,String)=sqlx::query_as("SELECT enabled,interval_minutes,last_scan_minute,
          (SELECT count(*) FROM legacy_account_billing_probes),(SELECT account_id FROM account_import_origins)
          FROM billing_probe_settings WHERE singleton=1").fetch_one(&db).await.unwrap();
        assert_eq!(row, (false, 53, 23, 0, "bound".into()));
    }
}

#[tokio::test]
async fn client_restrictions_upgrade_preserves_probe_configuration_and_saved_empty_signals() {
    let (_dir, path, db) = previous_database(242).await;
    sqlx::query(
        "UPDATE billing_probe_settings SET enabled=0,interval_minutes=70 WHERE singleton=1",
    )
    .execute(&db)
    .await
    .unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM codex_client_settings")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("INSERT INTO codex_client_settings VALUES('codex_cli_only_engine_fingerprint_signals','[]')").execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(sqlx::query_as::<_,(bool,i64,String)>("SELECT enabled,interval_minutes,(SELECT value FROM codex_client_settings) FROM billing_probe_settings WHERE singleton=1").fetch_one(&db).await.unwrap(),(false,70,"[]".into()));
}

#[tokio::test]
async fn oauth_reference_rate_upgrade_preserves_absence_and_explicit_clear() {
    let (_dir, path, db) = previous_database(243).await;
    sqlx::query("UPDATE panel_settings SET openai_low_upstream_rate_priority_enabled='true'")
        .execute(&db)
        .await
        .unwrap();
    let read = || {
        sqlx::query_as::<_,(String,Option<String>)>("SELECT openai_low_upstream_rate_priority_enabled,openai_oauth_scheduling_rate_multiplier FROM panel_settings WHERE singleton=1").fetch_one(&db)
    };
    drop(Store::open(&path).await.unwrap());
    assert_eq!(read().await.unwrap(), ("true".into(), None));
    sqlx::query("UPDATE panel_settings SET openai_oauth_scheduling_rate_multiplier=''")
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(read().await.unwrap(), ("true".into(), Some(String::new())));
}

#[tokio::test]
async fn responses_catalog_upgrade_preserves_prior_prices_and_accepts_normalized_oauth_models() {
    let (_dir, path, db) = previous_database(244).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
          VALUES('k','u','old key','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','oauth');").execute(&db).await.unwrap();
    let insert = |id: &'static str,
                  model: &'static str,
                  billing: Option<&'static str>,
                  version: Option<&'static str>,
                  compact: Option<&'static str>| {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,responses_http_stream,
            billing_model,price_version,compact_suffix) VALUES (?,'u','k','a',randomblob(32),randomblob(32),1,?,100000000,10000,0,0,
            'UTC','0.00000000',1,'sending','responses-mini-v1',0,?,?,?)").bind(id).bind(model).bind(billing).bind(version).bind(compact)
    };
    insert(
        "old",
        "gpt-4.1-mini",
        Some("gpt-4.1-nano"),
        Some("gpt-4.1-nano-v1"),
        Some("/compact"),
    )
    .execute(&db)
    .await
    .unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let row: (String, String, String) = sqlx::query_as(
            "SELECT model,billing_model,price_version FROM message_calls WHERE id='old'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "gpt-4.1-mini".into(),
                "gpt-4.1-nano".into(),
                "gpt-4.1-nano-v1".into()
            )
        );
    }
    insert(
        "normal",
        "gpt-5.3-codex",
        Some("gpt-5.1-codex"),
        Some("gpt-5.1-codex-v1"),
        None,
    )
    .execute(&db)
    .await
    .unwrap();
    assert!(
        insert(
            "mismatched",
            "gpt-5.3-codex",
            None,
            Some("gpt-5.2-codex-v1"),
            None
        )
        .execute(&db)
        .await
        .is_err()
    );
    assert!(
        insert("missing", "gpt-5.3-codex", None, None, None)
            .execute(&db)
            .await
            .is_err()
    );
    assert!(sqlx::query("UPDATE message_calls SET price_version='gpt-5.3-codex-v1',billing_model=NULL WHERE id='normal'").execute(&db).await.is_err());
}

#[tokio::test]
async fn long_context_upgrade_adds_policy_versions_and_keeps_prior_catalog() {
    let (_dir, path, db) = previous_database(245).await;
    let catalog = || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT model,version FROM responses_text_price_models ORDER BY model,version",
        )
        .fetch_all(&db)
    };
    let before = catalog().await.unwrap();
    for _ in 0..2 {
        drop(Store::open(&path).await.unwrap());
        let after = catalog().await.unwrap();
        assert!(before.iter().all(|pair| after.contains(pair)));
        for model in [
            "gpt-5.6-sol",
            "gpt-5.6-terra",
            "gpt-5.6-luna",
            "gpt-6-sol",
            "gpt-6-luna",
        ] {
            for suffix in ["-v1", "-long-v1"] {
                let pair = (model.to_owned(), format!("{model}{suffix}"));
                assert!(!before.contains(&pair) && after.contains(&pair));
            }
        }
    }
}

#[tokio::test]
async fn ultrafast_upgrade_recovers_both_sides_of_the_price_cutoff_once() {
    let (_dir, path, db) = previous_native_billing_database(246).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
          VALUES('k','u','archived','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');")
        .execute(&db).await.unwrap();
    let insert = |id: &'static str,
                  at: i64,
                  version: &'static str,
                  cost: &'static str,
                  tier: &'static str| {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,
            model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_service_tier)
            VALUES(?,'u','k','a',randomblob(32),randomblob(32),1,'gpt-6.2-sol',100000000,10000,0,0,'UTC','0',?,'metered',
            ?,100,20,40,?,?,'responses-mini-v1',?,?)")
            .bind(id).bind(at).bind(at+2).bind(cost).bind(cost).bind(version).bind(tier)
    };
    let cutoff = "2027-03-01T08:00:00Z"
        .parse::<chrono::DateTime<chrono::Utc>>()
        .unwrap()
        .timestamp_micros();
    assert!(
        insert(
            "old",
            cutoff - 1,
            "gpt-6.2-sol-promo-v1",
            "0.00121200",
            "ultrafast"
        )
        .execute(&db)
        .await
        .is_err()
    );
    drop(Store::open(&path).await.unwrap());
    assert!(
        insert(
            "wrong",
            cutoff - 1,
            "gpt-6.2-sol-promo-v1",
            "0.00121200",
            "priority"
        )
        .execute(&db)
        .await
        .is_err()
    );
    insert(
        "before",
        cutoff - 1,
        "gpt-6.2-sol-promo-v1",
        "0.00121200",
        "ultrafast",
    )
    .execute(&db)
    .await
    .unwrap();
    insert("after", cutoff, "gpt-6.2-sol-v1", "0.00242400", "ultrafast")
        .execute(&db)
        .await
        .unwrap();
    let store = Store::open(&path).await.unwrap();
    let tag = store.billing_request_tag("client:before");
    sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,archive_created_us,archived_us) VALUES('k',?,zeroblob(32),'synthetic',1,2)")
        .bind(&tag).execute(&db).await.unwrap();
    easyapi::recover_message_charges(&store).await.unwrap();
    let held: (String, String, i64) = sqlx::query_as(
        "SELECT m.state,w.recharge_balance,(SELECT count(*) FROM wallet_usage_debits)
        FROM message_calls m JOIN wallet_balances w ON w.user_id=m.user_id WHERE m.id='before'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(held, ("metered".into(), "0.99757600".into(), 1));
    sqlx::query("DELETE FROM usage_billing_keys WHERE source='synthetic' AND request_tag=?")
        .bind(tag)
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        let (a, b) = tokio::join!(
            easyapi::recover_message_charges(&store),
            easyapi::recover_message_charges(&store)
        );
        a.unwrap();
        b.unwrap();
        let totals: (String, i64, i64) = sqlx::query_as(
            "SELECT recharge_balance,(SELECT count(*) FROM native_usage_history),
            (SELECT count(*) FROM wallet_usage_debits) FROM wallet_balances WHERE user_id='u'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        let keys: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM usage_billing_keys b JOIN message_calls m ON m.id=b.receipt_id
            JOIN wallet_usage_debits d ON d.key_id=m.key_id AND d.request_tag=m.request_tag
            WHERE b.key_id=d.key_id AND b.fingerprint=d.fingerprint AND b.live_us=d.created_at_us",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(keys, 2);
        assert_eq!(totals, ("0.99636400".into(), 2, 2));
    }
}

#[tokio::test]
async fn cache_write_upgrade_recovers_old_receipts_with_zero_write_counters() {
    let (_dir, path, db) = previous_native_billing_database(247).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,
            model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_service_tier)
            VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'gpt-6.2-sol',100000000,10000,0,0,'UTC','0',1,'metered',
            2,100,20,40,'0.00121200','0.00121200','responses-mini-v1','gpt-6.2-sol-promo-v1','ultrafast');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(i64,i64,i64,i64,i64,String)=sqlx::query_as("SELECT responses_write,responses_write_30m,responses_write_12h,
            cache_create,cache_read,(SELECT recharge_balance FROM wallet_balances WHERE user_id='u') FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(row, (0, 0, 0, 0, 40, "0.99878800".into()));
        assert!(
            sqlx::query("UPDATE message_calls SET responses_write=1 WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn group_quote_upgrade_keeps_catalog_receipts_and_recovers_them_once() {
    let (_dir, path, db) = previous_native_billing_database(248).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,
            model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff)
            VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,'metered',
            2,100,20,40,'0.00007600','0.00007600','responses-mini-v1');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(Option<String>,String,i64)=sqlx::query_as("SELECT group_text_quote,(SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(row, (None, "0.99992400".into(), 1));
    }
}

#[tokio::test]
async fn reasoning_upgrade_keeps_the_0249_group_snapshot_and_charge() {
    let (_dir, path, db) = previous_native_billing_database(249).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');").execute(&db).await.unwrap();
    let rates = serde_json::json!({"input":"0.001","output":"0","read":"0","short_write":"0","long_write":"0","unknown_write":"0"});
    let snapshot =
        serde_json::json!({"long_context":false,"standard":rates,"effective":rates}).to_string();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,
        model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
        measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,group_text_quote,requested_reasoning_effort,reasoning_effort)
        VALUES('old','u','k','a','00000000-0000-7000-8000-000000000001',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,'metered',
        2,100,20,40,'0.10000000','0.10000000','responses-mini-v1',?,'max','xhigh')").bind(&snapshot).execute(&db).await.unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(String,String,String,String,i64)=sqlx::query_as("SELECT requested_reasoning_effort,reasoning_effort,mode,group_text_quote,(SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(
            row,
            (
                "max".into(),
                "xhigh".into(),
                "token".into(),
                snapshot.clone(),
                1
            )
        );
        let balance: String =
            sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id='u'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(balance, "0.90000000");
        assert!(
            sqlx::query("UPDATE message_calls SET reasoning_effort='ultra' WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn channel_upgrade_preserves_existing_groups_without_assigning_a_channel() {
    let (_dir, path, db) = previous_database(250).await;
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name) VALUES(?,'before channels')")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        let _store = Store::open(&path).await.unwrap();
        let row:(String,i64,i64)=sqlx::query_as("SELECT name,(SELECT count(*) FROM model_channels),(SELECT count(*) FROM model_channel_groups) FROM groups WHERE id=?")
            .bind(&id).fetch_one(&db).await.unwrap();
        assert_eq!(row, ("before channels".into(), 0, 0));
    }
}

#[tokio::test]
async fn channel_billing_upgrade_leaves_preexisting_receipts_on_their_admitted_price() {
    let (_dir, path, db) = previous_database(251).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff)
            VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let _store = Store::open(&path).await.unwrap();
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM message_calls WHERE id='old' AND channel_id IS NULL AND account_stats_source IS NULL AND account_stats_cost IS NULL").fetch_one(&db).await.unwrap();
        assert_eq!(count, 1);
        assert!(
            sqlx::query("UPDATE message_calls SET channel_id='retroactive' WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn upgrading_252_keeps_channel_receipts_on_their_frozen_fallback() {
    let (_dir, path, db) = previous_database(252).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,channel_id,account_stats_source)
            VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','former','customer');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let _store = Store::open(&path).await.unwrap();
        let row: (String, Option<String>) = sqlx::query_as(
            "SELECT account_stats_source,account_stats_quote FROM message_calls WHERE id='old'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(row, ("customer".into(), None));
        assert!(
            sqlx::query("UPDATE message_calls SET account_stats_quote='{}' WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn upgrading_253_leaves_unmapped_receipts_without_an_intermediate_model() {
    let (_dir, path, db) = previous_database(253).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,channel_id,account_stats_source)
            VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','former','customer');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let _store = Store::open(&path).await.unwrap();
        let row: (String, Option<String>) = sqlx::query_as(
            "SELECT account_stats_source,channel_mapped_model FROM message_calls WHERE id='old'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(row, ("customer".into(), None));
        assert!(
            sqlx::query(
                "UPDATE message_calls SET channel_mapped_model='retroactive' WHERE id='old'"
            )
            .execute(&db)
            .await
            .is_err()
        );
    }
}

#[tokio::test]
async fn upgrading_254_keeps_old_haiku_catalog_charges_and_recovery_idempotent() {
    let (_dir, path, db) = previous_native_billing_database(254).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,
            model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            measured_us,input_tokens,output_tokens,haiku_cache_version,haiku_create,haiku_1h,base_cost,actual_cost,tariff,channel_id,account_stats_source)
            VALUES('old','u','k','a','00000000-0000-7000-8000-000000000001',randomblob(32),randomblob(32),1,'claude-haiku-4-5',100000000,10000,0,0,'UTC','0',1,'metered',
            2,1,1,1,3,2,'0.00001125','0.00001125','messages-v1','former','catalog');").execute(&db).await.unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(Option<String>,String,String,i64) = sqlx::query_as("SELECT haiku_text_quote,mode,
            (SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits)
            FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(row, (None, "token".into(), "0.99998875".into(), 1));
        assert!(
            sqlx::query("UPDATE message_calls SET haiku_text_quote='{}' WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn upgrading_255_preserves_the_exact_channel_quote_and_debit() {
    let (_dir, path, db) = previous_native_billing_database(255).await;
    let snapshot = r#"{ "per_request":{"default":"0.017","tiers":[],"effort_multiplier":null}}"#;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,
            model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,
            measured_us,input_tokens,output_tokens,haiku_cache_version,base_cost,actual_cost,tariff,channel_id,account_stats_source,haiku_channel_quote)
            VALUES('old','u','k','a','00000000-0000-7000-8000-000000000001',randomblob(32),randomblob(32),1,'claude-haiku-4-5',
            100000000,10000,0,0,'UTC','0',1,'metered',2,1,1,1,'0.01700000','0.01700000','messages-v1','former','customer',?)")
        .bind(snapshot).execute(&db).await.unwrap();
    for _ in 0..2 {
        let store = Store::open(&path).await.unwrap();
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(String,String,String,i64) = sqlx::query_as("SELECT haiku_text_quote,mode,
            (SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits)
            FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(
            row,
            (
                snapshot.into(),
                "per_request".into(),
                "0.98300000".into(),
                1
            )
        );
        assert!(
            sqlx::query("UPDATE message_calls SET haiku_text_quote=NULL WHERE id='old'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn upgrading_256_freezes_an_ungrouped_haiku_price_and_recovers_once() {
    let (_dir, path, db) = previous_native_billing_database(256).await;
    let store = Store::open(&path).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');")
        .execute(&db).await.unwrap();
    let rates = serde_json::json!({"input":"0.02","output":"0","read":"0","short_write":"0","long_write":"0","unknown_write":"0"});
    let quote =
        serde_json::json!({"long_context":false,"effective":rates,"standard":rates}).to_string();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
        input_tokens,output_tokens,haiku_cache_version,base_cost,actual_cost,tariff,haiku_text_quote)
        VALUES('new','u','k','a',randomblob(32),randomblob(32),1,'claude-haiku-4-5',100000000,10000,0,0,'UTC','0',1,
        'metered',2,2,1,1,'0.04000000','0.04000000','messages-v1',?)").bind(&quote).execute(&db).await.unwrap();
    assert!(
        sqlx::query("UPDATE message_calls SET haiku_text_quote=NULL WHERE id='new'")
            .execute(&db)
            .await
            .is_err()
    );
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(String,String,i64)=sqlx::query_as("SELECT haiku_text_quote,(SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history WHERE id='new'").fetch_one(&db).await.unwrap();
        assert_eq!(row, (quote.clone(), "0.96000000".into(), 1));
    }
}

#[tokio::test]
async fn upgrading_257_preserves_ungrouped_responses_cost_and_immutable_catalog_snapshots() {
    let (_dir, path, db) = previous_native_billing_database(257).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','legacy','{}','then','then','then');
        INSERT INTO groups(id,name,platform) VALUES('g','plan','openai');
        INSERT INTO model_channels(id,name,description,status,config,created_us,updated_us) VALUES('c','channel','','active','{}',1,1);
        INSERT INTO model_channel_groups(group_id,channel_id) VALUES('g','c');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','legacy','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
            input_tokens,output_tokens,tariff,base_cost,actual_cost)
            VALUES('prior','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,
            'metered',2,5,0,'responses-mini-v1','0.00000200','0.00000200');")
        .execute(&db).await.unwrap();
    let store = Store::open(&path).await.unwrap();
    let flat = |input| {
        let rates = serde_json::json!({"input":input,"output":"0","read":"0","short_write":"0","long_write":"0","unknown_write":"0"});
        serde_json::json!({"long_context":false,"standard":rates,"effective":rates}).to_string()
    };
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,
        output_tokens,tariff,base_cost,actual_cost,group_id,channel_id,account_stats_source,responses_catalog_quote,responses_account_catalog_quote)
        VALUES('fresh','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',3,
        'metered',4,5,0,'responses-mini-v1','0.10000000','0.10000000','g','c','catalog',?,?)")
        .bind(flat("0.02")).bind(flat("0.04")).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,
        output_tokens,tariff,base_cost,actual_cost,responses_catalog_quote)
        VALUES('ungrouped','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',5,
        'metered',6,1,0,'responses-mini-v1','0.01000000','0.01000000',?)")
        .bind(flat("0.01")).execute(&db).await.unwrap();
    for column in ["responses_catalog_quote", "responses_account_catalog_quote"] {
        assert!(
            sqlx::query(&format!(
                "UPDATE message_calls SET {column}=NULL WHERE id='fresh'"
            ))
            .execute(&db)
            .await
            .is_err()
        );
    }
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
        let row:(String,String,i64)=sqlx::query_as("SELECT account_stats_cost,(SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history WHERE id='fresh'").fetch_one(&db).await.unwrap();
        assert_eq!(row, ("0.2".into(), "0.88999800".into(), 3));
    }
}

#[tokio::test]
async fn upgrading_258_preserves_old_meter_identity_and_locks_new_observations() {
    let (_dir, path, db) = previous_native_billing_database(258).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');")
        .execute(&db).await.unwrap();
    let insert = "INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,price_version)
        VALUES(?,'u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini-2025-04-14',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','gpt-4.1-mini-2025-04-14-v1')";
    for id in ["prior", "new"] {
        sqlx::query(insert).bind(id).execute(&db).await.unwrap();
    }
    sqlx::query("UPDATE message_calls SET state='metered',measured_us=2,input_tokens=5,output_tokens=0,
        response_model='gpt-4.1-mini-2025-04-14',base_cost='0.00000200',actual_cost='0.00000200' WHERE id='prior'")
        .execute(&db).await.unwrap();
    let store = Store::open(&path).await.unwrap();
    let before: (String, Option<bool>) = sqlx::query_as(
        "SELECT response_model,response_model_conflict FROM message_calls WHERE id='prior'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(before, ("gpt-4.1-mini-2025-04-14".into(), None));
    sqlx::query("UPDATE message_calls SET state='metered',measured_us=3,input_tokens=5,output_tokens=0,
        metered_response_model='gpt-4.1-mini-2025-04-14',response_model='provider-name',response_model_conflict=1,
        response_model_mismatch=1,base_cost='0.00000200',actual_cost='0.00000200' WHERE id='new'")
        .execute(&db).await.unwrap();
    for assignment in [
        "response_model=NULL",
        "response_model_conflict=0",
        "response_model_mismatch=0",
        "metered_response_model=NULL",
    ] {
        assert!(
            sqlx::query(&format!(
                "UPDATE message_calls SET {assignment} WHERE id='new'"
            ))
            .execute(&db)
            .await
            .is_err()
        );
    }
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
        let result:(String,bool,String,i64) = sqlx::query_as("SELECT response_model,response_model_conflict,
            (SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits)
            FROM native_usage_history WHERE id='new' AND state='settled'").fetch_one(&db).await.unwrap();
        assert_eq!(
            result,
            ("provider-name".into(), true, "0.99999600".into(), 2)
        );
    }
}

#[tokio::test]
async fn upgrading_259_recovers_existing_response_observations_at_the_original_quote() {
    let (_dir, path, db) = previous_native_billing_database(259).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');")
        .execute(&db).await.unwrap();
    let rates = serde_json::json!({"input":"0.02","output":"0","read":"0","short_write":"0","long_write":"0","unknown_write":"0"});
    let baseline =
        serde_json::json!({"long_context":false,"standard":rates,"effective":rates}).to_string();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
        input_tokens,output_tokens,tariff,base_cost,actual_cost,channel_id,account_stats_source,responses_catalog_quote,
        metered_response_model,response_model,response_model_conflict,response_model_mismatch)
        VALUES('prior','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0',1,
        'metered',2,5,0,'responses-mini-v1','0.10000000','0.10000000','removed-channel','customer',?,
        'gpt-4.1-mini','cheaper',0,1)").bind(&baseline).execute(&db).await.unwrap();
    let upgraded = Store::open(&path).await.unwrap();
    for _ in 0..2 {
        easyapi::recover_message_charges(&upgraded).await.unwrap();
        let receipt: (String, bool, String, String, i64) = sqlx::query_as(
            "SELECT response_model,response_price_quote IS NULL,
            account_stats_cost,(SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),
            (SELECT count(*) FROM wallet_usage_debits) FROM native_usage_history WHERE id='prior'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            receipt,
            ("cheaper".into(), true, "0.1".into(), "0.90000000".into(), 1)
        );
    }
}

#[tokio::test]
async fn upgrading_260_preserves_haiku_cache_breakdown_and_single_debit() {
    upgrade_wallet_cache_receipt(260).await;
}

#[tokio::test]
async fn upgrading_262_keeps_existing_receipts_on_the_wallet_after_a_group_change() {
    upgrade_wallet_cache_receipt(262).await;
}

#[tokio::test]
async fn upgrading_263_keeps_old_metered_prices_without_a_dynamic_rule() {
    upgrade_wallet_cache_receipt(263).await;
}

#[tokio::test]
async fn upgrading_264_keeps_the_endpoint_and_identity_of_a_wallet_receipt() {
    upgrade_wallet_cache_receipt(264).await;
}

async fn upgrade_wallet_cache_receipt(version: usize) {
    let (_dir, path, db) = previous_native_billing_database(version).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
            input_tokens,output_tokens,tariff,base_cost,actual_cost,haiku_cache_version,haiku_read,haiku_create,haiku_5m,haiku_1h)
        VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'claude-haiku-4-5',100000000,10000,
            0,0,'UTC','0',1,'metered',2,1,1,'messages-v1','0.00000935','0.00000935',1,1,2,1,1);")
        .execute(&db).await.unwrap();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE message_calls SET group_id=? WHERE id='old'")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET subscription_type='subscription' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    let store = Store::open(&path).await.unwrap();
    let unchanged: bool =
        sqlx::query_scalar("SELECT subscription_id IS NULL AND dynamic_rule IS NULL AND final_rate_e4 IS NULL AND chat_upstream IS NULL AND chat_platform IS NULL FROM message_calls WHERE id='old'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(unchanged);
    assert!(
        sqlx::query("UPDATE message_calls SET haiku_read=200001 WHERE id='old'")
            .execute(&db)
            .await
            .is_err()
    );
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
        let counts:(i64,i64,i64,i64,String,i64)=sqlx::query_as("SELECT cache_read,cache_create,haiku_5m,haiku_1h,
            (SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits)
            FROM native_usage_history WHERE id='old' AND billing_type=0 AND endpoint='/v1/messages' AND upstream_endpoint='/v1/messages' AND NOT EXISTS(SELECT 1 FROM subscription_usage_charges)").fetch_one(&db).await.unwrap();
        assert_eq!(counts, (1, 2, 1, 1, "0.99999065".into(), 1));
    }
}

#[tokio::test]
async fn upgrading_261_recovers_a_large_fable_receipt_with_its_original_quote() {
    let (_dir, path, db) = previous_native_billing_database(261).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='u';
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
            VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');")
        .execute(&db).await.unwrap();
    let rates = serde_json::json!({"input":"0","output":"0","read":"0.000001","short_write":"0",
        "long_write":"0","unknown_write":"0"});
    let quote =
        serde_json::json!({"long_context":false,"effective":rates,"standard":rates}).to_string();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
        input_tokens,output_tokens,tariff,base_cost,actual_cost,haiku_cache_version,haiku_read,haiku_create,haiku_5m,haiku_1h,haiku_text_quote)
        VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'claude-fable-5-1',100000000,10000,
            0,0,'UTC','0',1,'metered',2,1,1,'messages-v1','0.21000000','0.21000000',1,210000,5,2,3,?)")
        .bind(&quote).execute(&db).await.unwrap();
    let store = Store::open(&path).await.unwrap();
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
        let receipt:(i64,i64,i64,i64,String,String,i64) = sqlx::query_as(
            "SELECT cache_read,cache_create,haiku_5m,haiku_1h,haiku_text_quote,
            (SELECT recharge_balance FROM wallet_balances WHERE user_id='u'),(SELECT count(*) FROM wallet_usage_debits)
            FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
        assert_eq!(
            receipt,
            (210000, 5, 2, 3, quote.clone(), "0.79000000".into(), 1)
        );
    }
}

#[tokio::test]
async fn upgrade_preserves_receipts_without_a_chat_platform() {
    upgrade_wallet_cache_receipt(265).await;
}

#[tokio::test]
async fn upgrading_existing_chat_platforms_preserves_routing_identity() {
    for version in [266, 267, 268, 269, 270, 271] {
        let (_dir, path, db) = previous_database(version).await;
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,price_version,responses_http_stream,chat_upstream,chat_platform)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','deepseek-v4-pro-v1',0,'/v1/responses','deepseek')").execute(&db).await.unwrap();
        let _store = Store::open(&path).await.unwrap();
        let alternate: Option<String> =
            sqlx::query_scalar("SELECT responses_upstream FROM message_calls WHERE id='r'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert!(alternate.is_none());
        let row: (String, String, String) = sqlx::query_as(
            "SELECT state,chat_platform,chat_upstream FROM message_calls WHERE id='r'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            row,
            ("sending".into(), "deepseek".into(), "/v1/responses".into())
        );
        assert!(
            sqlx::query("UPDATE message_calls SET chat_platform='opencode_go' WHERE id='r'")
                .execute(&db)
                .await
                .is_err()
        );
        assert!(
            sqlx::query("UPDATE message_calls SET chat_upstream='/v1/messages' WHERE id='r'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn responses_platform_requires_a_matching_http_account_after_upgrade() {
    let (_dir, path, db) = previous_database(269).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey')").execute(&db).await.unwrap();
    let insert = "INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,price_version,responses_http_stream,chat_platform)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','deepseek-v4-pro-v1',?,?)";
    assert!(
        sqlx::query(insert)
            .bind(0)
            .bind("deepseek")
            .execute(&db)
            .await
            .is_err()
    );
    let _store = Store::open(&path).await.unwrap();
    assert!(
        sqlx::query(insert)
            .bind(0)
            .bind("kimi")
            .execute(&db)
            .await
            .is_err()
    );
    assert!(
        sqlx::query(insert)
            .bind(Option::<i64>::None)
            .bind("deepseek")
            .execute(&db)
            .await
            .is_err()
    );
    sqlx::query(insert)
        .bind(0)
        .bind("deepseek")
        .execute(&db)
        .await
        .unwrap();
    let endpoint: Option<String> =
        sqlx::query_scalar("SELECT chat_upstream FROM message_calls WHERE id='r'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(endpoint.is_none());
}

#[tokio::test]
async fn upgrading_271_preserves_responses_receipt_transport() {
    let (_tmp, path, db) = previous_database(271).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,price_version,responses_http_stream,chat_platform,responses_upstream)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'sending','responses-mini-v1','deepseek-v4-pro-v1',0,'deepseek','/v1/chat/completions')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_http_stream,chat_platform,chat_upstream,responses_write,chat_write_5m,chat_write_1h)
        VALUES('old-cache','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'metered',2,4,1,2,'0.00000001','0.00000001','responses-mini-v1','deepseek-v4-pro-v1',1,'deepseek','/v1/messages',3,1,2)").execute(&db).await.unwrap();
    let _store = Store::open(&path).await.unwrap();
    let cache:(i64,i64,i64,String)=sqlx::query_as("SELECT responses_write,chat_write_5m,chat_write_1h,chat_upstream FROM message_calls WHERE id='old-cache' AND responses_upstream IS NULL").fetch_one(&db).await.unwrap();
    assert_eq!(cache, (3, 1, 2, "/v1/messages".into()));
    assert!(
        sqlx::query("UPDATE message_calls SET chat_write_5m=2 WHERE id='old-cache'")
            .execute(&db)
            .await
            .is_err()
    );
    let row:(String,String,i64,i64)=sqlx::query_as("SELECT responses_upstream,chat_platform,chat_write_5m,chat_write_1h FROM message_calls WHERE id='r' AND chat_upstream IS NULL").fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        ("/v1/chat/completions".into(), "deepseek".into(), 0, 0)
    );
    assert!(
        sqlx::query("UPDATE message_calls SET responses_upstream='/v1/messages' WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn upgrading_272_preserves_all_native_cache_buckets_and_model_limits() {
    let (_tmp, path, db) = previous_database(272).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','anthropic','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,haiku_cache_version,haiku_read,haiku_create,haiku_5m,haiku_1h)
        VALUES('old','u','k','a',randomblob(32),randomblob(32),1,'claude-fable-5-2',100000000,10000,0,0,'UTC','0',1,'settled',2,1,1,'0','0',1,1048570,3,1,2)").execute(&db).await.unwrap();
    let _store = Store::open(&path).await.unwrap();
    let row:(i64,i64,i64,i64,String)=sqlx::query_as("SELECT cache_read,cache_create,haiku_5m,haiku_1h,endpoint FROM native_usage_history WHERE id='old'").fetch_one(&db).await.unwrap();
    assert_eq!(row, (1048570, 3, 1, 2, "/v1/messages".into()));
    for (model, limit) in [
        ("claude-fable-5-2", 1048576),
        ("claude-sonnet-4-6", 1000000),
        ("claude-haiku-4-5", 200000),
    ] {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,haiku_cache_version,haiku_read)
            VALUES(?,'u','k','a',randomblob(32),randomblob(32),1,?,100000000,10000,0,0,'UTC','0',1,'metered',2,0,0,'0','0',1,?)")
            .bind(model).bind(model).bind(limit).execute(&db).await.unwrap();
        assert!(
            sqlx::query("UPDATE message_calls SET haiku_read=? WHERE id=?")
                .bind(limit + 1)
                .bind(model)
                .execute(&db)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn provider_messages_upgrade_keeps_existing_messages_egress_identity() {
    let (_dir, path, db) = previous_database(273).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_http_stream,chat_platform,responses_upstream,responses_write,chat_write_5m,chat_write_1h)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'settled',2,4,1,2,'0.00000001','0.00000001','responses-mini-v1','deepseek-v4-pro-v1',0,'deepseek','/v1/messages',3,1,2)").execute(&db).await.unwrap();
    let _store = Store::open(&path).await.unwrap();
    let row:(bool,String,String,i64,i64)=sqlx::query_as("SELECT provider_messages,endpoint,upstream_endpoint,chat_write_5m,chat_write_1h FROM native_usage_history WHERE id='r'").fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (false, "/v1/responses".into(), "/v1/messages".into(), 1, 2)
    );
    assert!(
        sqlx::query("UPDATE message_calls SET provider_messages=1 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn messages_chat_upgrade_preserves_native_provider_history() {
    let (_dir, path, db) = previous_database(274).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_http_stream,chat_platform,responses_upstream,responses_write,chat_write_5m,chat_write_1h,provider_messages)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'settled',2,4,1,2,'0.00000001','0.00000001','responses-mini-v1','deepseek-v4-pro-v1',1,'deepseek','/v1/messages',3,1,2,1)").execute(&db).await.unwrap();
    let history = "SELECT provider_messages,endpoint,upstream_endpoint,chat_write_5m,chat_write_1h,request_tag FROM native_usage_history WHERE id='r'";
    let before: (bool, String, String, i64, i64, Vec<u8>) =
        sqlx::query_as(history).fetch_one(&db).await.unwrap();
    let _store = Store::open(&path).await.unwrap();
    let after = sqlx::query_as(history).fetch_one(&db).await.unwrap();
    assert_eq!(before, after);
    assert!(
        sqlx::query("UPDATE message_calls SET provider_messages=0 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn messages_responses_upgrade_preserves_chat_egress_and_replay_tag() {
    check_provider_messages_upgrade(275, Some("/v1/chat/completions")).await;
}

#[tokio::test]
async fn openai_messages_upgrade_preserves_provider_responses_receipt() {
    check_provider_messages_upgrade(276, None).await;
}

#[tokio::test]
async fn grok_messages_upgrade_preserves_simple_billing_and_provider_ingress() {
    check_provider_messages_upgrade(404, None).await;
}

#[tokio::test]
async fn provider_text_upgrade_keeps_existing_provider_receipts() {
    for version in [405, 406] {
        check_provider_messages_upgrade(version, Some("/v1/messages")).await;
    }
}

#[tokio::test]
async fn websocket_image_upgrade_preserves_the_http_quote_and_request_identity() {
    let (_dir, path, db) = previous_database(407).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','openai','apikey');").execute(&db).await.unwrap();
    let quote = r#"{"model":"gpt-image-2","size":"1024x1024","quote":{"customer":{"tiers":[{"default":"0.01"},{"default":"0.02"},{"default":"0.04"}]}}}"#;
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
        rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,responses_http_stream,responses_image_quote)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'gpt-4.1-mini',100000000,10000,0,0,'UTC','0.01000000',1,'sending','responses-mini-v1',0,?)")
        .bind(quote).execute(&db).await.unwrap();
    let sql = "SELECT responses_image_quote,request_tag,estimate,responses_http_stream FROM message_calls WHERE id='r'";
    let before: (String, Vec<u8>, String, i64) = sqlx::query_as(sql).fetch_one(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(before, sqlx::query_as(sql).fetch_one(&db).await.unwrap());
    assert!(
        sqlx::query("UPDATE message_calls SET responses_image_quote=NULL WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn vision_upgrades_keep_settled_input_buckets_and_receipt_identity() {
    for (version, platform, model, price, stream, chat, kind, images, cached) in [
        (
            408,
            "grok",
            "grok-4.6",
            Some("grok-high-cache-v1"),
            Some(1),
            Some("grok"),
            "stream",
            6,
            2,
        ),
        (
            409,
            "openai",
            "gpt-4.1-mini",
            None,
            None,
            None,
            "ws_v2",
            4,
            1,
        ),
    ] {
        let (_dir, path, db) = previous_database(version).await;
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        ").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old',?,'apikey')").bind(platform).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,
            account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,
            output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_http_stream,chat_platform,
            image_input_tokens,image_cached_tokens)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,?,100000000,10000,0,0,'UTC','0',1,
            'settled',2,7,1,3,'0.00000001','0.00000001','responses-mini-v1',?,?,?,?,?)").bind(model).bind(price).bind(stream).bind(chat).bind(images).bind(cached)
        .execute(&db).await.unwrap();
        let sql = "SELECT request_tag,actual_cost,effective_image_input,image_cached_tokens,kind FROM native_usage_history WHERE id='r'";
        let before: (Vec<u8>, String, i64, i64, String) =
            sqlx::query_as(sql).fetch_one(&db).await.unwrap();
        assert_eq!(
            (before.2, before.3, before.4.as_str()),
            (images, cached, kind)
        );
        drop(Store::open(&path).await.unwrap());
        assert_eq!(before, sqlx::query_as(sql).fetch_one(&db).await.unwrap());
        assert!(
            sqlx::query("UPDATE message_calls SET image_cached_tokens=0 WHERE id='r'")
                .execute(&db)
                .await
                .is_err()
        );
    }
}

async fn check_provider_messages_upgrade(version: usize, endpoint: Option<&str>) {
    let (_dir, path, db) = previous_database(version).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','old','deepseek','apikey');").execute(&db).await.unwrap();
    let (column, value) = if version >= 404 {
        (",messages_simple", ",1")
    } else {
        ("", "")
    };
    let sql = format!("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,cached_input,base_cost,actual_cost,tariff,price_version,responses_http_stream,chat_platform,responses_upstream,responses_write,chat_write_5m,chat_write_1h,provider_messages{column})
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'deepseek-v4-pro',100000000,10000,0,0,'UTC','0',1,'settled',2,4,1,2,'0.00000001','0.00000001','responses-mini-v1','deepseek-v4-pro-v1',1,'deepseek',?,3,0,0,1{value})");
    sqlx::query(&sql).bind(endpoint).execute(&db).await.unwrap();
    let history = "SELECT provider_messages,endpoint,upstream_endpoint,cache_read,cache_create,request_tag FROM native_usage_history WHERE id='r'";
    let before: (bool, String, String, i64, i64, Vec<u8>) =
        sqlx::query_as(history).fetch_one(&db).await.unwrap();
    assert_eq!(
        (before.1.as_str(), before.2.as_str(), before.3, before.4),
        ("/v1/messages", endpoint.unwrap_or("/v1/responses"), 2, 3)
    );
    let _store = Store::open(&path).await.unwrap();
    let after = sqlx::query_as(history).fetch_one(&db).await.unwrap();
    assert_eq!(before, after);
    if version >= 404 {
        assert!(
            sqlx::query_scalar::<_, bool>("SELECT messages_simple FROM message_calls WHERE id='r'")
                .fetch_one(&db)
                .await
                .unwrap()
        );
        assert!(
            sqlx::query("UPDATE message_calls SET messages_simple=0 WHERE id='r'")
                .execute(&db)
                .await
                .is_err()
        );
    }
    assert!(
        sqlx::query("UPDATE message_calls SET provider_messages=0 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn upgrading_398_restores_known_creation_times_and_preserves_local_edits() {
    let (_dir, _path, db) = previous_database(398).await;
    sqlx::raw_sql(
        "INSERT INTO legacy_account_creation_manifest VALUES(1,'source',2);
         INSERT INTO legacy_account_creation_times VALUES('before-epoch',-1),('epoch',0);
         INSERT INTO upstream_accounts(id,name,platform,account_type)
         VALUES('one','one','openai','apikey'),('two','two','openai','apikey'),('local','local','openai','apikey');
         INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,
           concurrency,priority,rate_units,auto_pause,created_at,updated_at)
         SELECT id,zeroblob(64),zeroblob(32),id,0,1,1,10000,1,'2025-01-01T00:00:00.123Z','2026-01-01T00:00:00.456Z'
         FROM upstream_accounts;
         INSERT INTO account_import_origins VALUES('source','before-epoch','one',zeroblob(32),'{}'),
           ('source','epoch','two',zeroblob(32),'{}');",
    ).execute(&db).await.unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT account_id,created_at,updated_at FROM upstream_account_data ORDER BY account_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    for ((id, created, updated), (expected_id, expected_creation)) in rows.into_iter().zip([
        ("local", "2025-01-01T00:00:00.123Z"),
        ("one", "1969-12-31T23:59:59.999999Z"),
        ("two", "1970-01-01T00:00:00.000000Z"),
    ]) {
        assert_eq!(id, expected_id);
        assert_eq!(created, expected_creation);
        assert_eq!(updated, "2026-01-01T00:00:00.456Z");
    }
}

#[tokio::test]
async fn upgrading_395_preserves_pending_account_and_group_notifications() {
    let (_dir, path, db) = previous_database(395).await;
    sqlx::raw_sql(
        "INSERT INTO group_scheduler_events(group_id,event_type,created_at)
        VALUES('example','group_changed',0),('example','group_changed',1);
        INSERT INTO account_scheduler_events(event_type,account_id,payload,dedup_key,created_at)
        VALUES('account_changed','example','null','account_changed:example',0)",
    )
    .execute(&db)
    .await
    .unwrap();
    let store = Store::open(&path).await.unwrap();
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT
        (SELECT count(*) FROM account_scheduler_events WHERE consumed=0 AND dedup_key='account_changed:example'),
        (SELECT count(*) FROM group_scheduler_events WHERE consumed=0 AND group_id='example')")
        .fetch_one(&db).await.unwrap(),(1,2));
    let worker = tokio::spawn(async move { store.run_scheduler_outbox().await });
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let count: i64 = sqlx::query_scalar("SELECT
                (SELECT count(*) FROM account_scheduler_events) + (SELECT count(*) FROM group_scheduler_events)")
                .fetch_one(&db).await.unwrap();
            if count == 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }).await.expect("retire pre-upgrade notifications");
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn v399_upgrade_keeps_existing_creation_receipts_final() {
    let (_dir, path, db) = previous_database(399).await;
    sqlx::query("INSERT INTO proxy_create_receipts VALUES(zeroblob(32),randomblob(32),X'0102',0,unixepoch()+600)")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let (response, jobs): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT sealed_response,(SELECT count(*) FROM account_create_privacy) FROM proxy_create_receipts",
    ).fetch_one(&db).await.unwrap();
    assert_eq!(response, [1, 2]);
    assert_eq!(jobs, 0);
}

#[tokio::test]
async fn v400_upgrade_keeps_historical_copy_inventory_unknown() {
    let (_dir, path, db) = previous_database(400).await;
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,'fixture',0)")
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM legacy_account_creation_manifest),
        (SELECT count(*) FROM legacy_account_duplicate_manifest),
        (SELECT count(*) FROM legacy_account_duplicates)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (1, 0, 0));
}

#[tokio::test]
async fn v401_upgrade_keeps_copy_inventory_without_inventing_receipts() {
    let (_dir, path, db) = previous_database(401).await;
    sqlx::query("INSERT INTO legacy_account_duplicate_manifest VALUES(1,'fixture',0)")
        .execute(&db)
        .await
        .unwrap();
    drop(Store::open(&path).await.unwrap());
    let got: (String,i64) = sqlx::query_as("SELECT source_id,(SELECT count(*) FROM legacy_account_duplicate_receipts) FROM legacy_account_duplicate_manifest")
        .fetch_one(&db).await.unwrap();
    assert_eq!(got, ("fixture".into(), 0));
}

#[tokio::test]
async fn v402_upgrade_preserves_the_billing_mode_of_pending_images() {
    let (_dir, path, db) = previous_database(402).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','images','openai','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,
            account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,price_version,
            responses_http_stream,image_endpoint,image_quote)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'gpt-image-1',100000000,10000,0,1,
            'UTC','0.25',1,'sending','responses-mini-v1','images-v2',0,'/v1/images/generations','{}')")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let row: (bool, String, i64) = sqlx::query_as(
        "SELECT media_simple,estimate,meter_windows FROM message_calls WHERE id='r'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(row, (false, "0.25".into(), 1));
    assert!(
        sqlx::query("UPDATE message_calls SET media_simple=1 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn v403_upgrade_keeps_the_original_messages_wallet_reservation() {
    let (_dir, path, db) = previous_database(403).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','u','old','{}','then','then','then');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','messages','anthropic','apikey');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,
            account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state)
        VALUES('r','u','k','a',randomblob(32),randomblob(32),1,'claude-haiku-4-5-20251001',100000000,10000,0,1,
            'UTC','0.25',1,'sending')")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let row: (bool, String, i64) = sqlx::query_as(
        "SELECT m.messages_simple,w.estimate,m.meter_windows FROM message_calls m
         JOIN pending_wallet_estimates w USING(user_id) WHERE m.id='r'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(row, (false, "0.25".into(), 1));
    assert!(
        sqlx::query("UPDATE message_calls SET messages_simple=1 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn v432_upgrade_preserves_pending_search_reservations_and_their_quota_policy() {
    let (_dir, path, db) = previous_database(432).await;
    sqlx::raw_sql(
        "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
         INSERT INTO groups(id,name,platform) VALUES('g','Search','openai');
         INSERT INTO personal_keys(id,user_id,name,policy,created_at,updated_at,deleted_at)
             VALUES('k','u','search','{}','then','then','then');
         INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','Search','openai','apikey');",
    )
    .execute(&db)
    .await
    .unwrap();
    for version in ["alpha-search-v1", "alpha-search-hosted-v1"] {
        sqlx::query(
            "INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,
             explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,
             created_us,state,tariff,price_version,responses_http_stream,group_text_quote)
             VALUES(?,'u','k','a','g',randomblob(32),randomblob(32),1,'search',100000000,10000,0,1,
             'UTC','0.01',1,'sending','responses-mini-v1',?,0,json_object('per_request',json_object()))",
        )
        .bind(version)
        .bind(version)
        .execute(&db)
        .await
        .unwrap();
    }
    drop(Store::open(&path).await.unwrap());
    let historical: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM message_calls WHERE state='sending' AND search_quota_platform IS NULL
         AND alpha_search_simple=0 AND meter_windows=1 AND estimate='0.01'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(historical, 2);
    let reserved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pending_wallet_estimates WHERE user_id='u' AND estimate='0.01'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(reserved, 2);
    assert!(
        sqlx::query("UPDATE message_calls SET search_quota_platform='grok'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn v433_search_bindings_start_empty_and_survive_reopening() {
    let (_dir, path, db) = previous_database(433).await;
    sqlx::raw_sql("INSERT INTO groups(id,name,platform) VALUES('g','Search','openai');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','Search','openai','apikey');")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let count = "SELECT count(*) FROM openai_search_sessions";
    assert_eq!(
        sqlx::query_scalar::<_, i64>(count)
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("INSERT INTO openai_search_sessions(group_id,session_tag,account_id,priority_until,expires_at)
        VALUES('g',zeroblob(32),'a',unixepoch()+1800,unixepoch()+3600)")
        .execute(&db).await.unwrap();
    db.close().await;
    drop(Store::open(&path).await.unwrap());
    let reopened = SqlitePool::connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    let account: String = sqlx::query_scalar("SELECT account_id FROM openai_search_sessions
        WHERE group_id='g' AND session_tag=zeroblob(32) AND priority_until>unixepoch() AND expires_at>=priority_until")
        .fetch_one(&reopened).await.unwrap();
    assert_eq!(account, "a");
}

#[tokio::test]
async fn v434_preserves_scheduler_mode_without_enabling_subscription_priority() {
    let (_dir, path, db) = previous_database(434).await;
    sqlx::query(
        "UPDATE panel_settings SET openai_advanced_scheduler_enabled='true' WHERE singleton=1",
    )
    .execute(&db)
    .await
    .unwrap();
    drop(Store::open(&path).await.unwrap());
    let saved: (String, Option<String>) = sqlx::query_as(
        "SELECT openai_advanced_scheduler_enabled,openai_advanced_scheduler_subscription_priority_enabled
         FROM panel_settings WHERE singleton=1",
    ).fetch_one(&db).await.unwrap();
    assert_eq!(saved, ("true".into(), None));
}

#[tokio::test]
async fn v435_preserves_advanced_settings_and_inherits_deployment_top_k() {
    let (_dir, path, db) = previous_database(435).await;
    sqlx::query("UPDATE panel_settings SET openai_advanced_scheduler_enabled='true',openai_advanced_scheduler_subscription_priority_enabled='false' WHERE singleton=1").execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let row: (String, String, Option<String>) = sqlx::query_as("SELECT openai_advanced_scheduler_enabled,openai_advanced_scheduler_subscription_priority_enabled,openai_advanced_scheduler_lb_top_k FROM panel_settings WHERE singleton=1").fetch_one(&db).await.unwrap();
    assert_eq!(row, ("true".into(), "false".into(), None));
}

#[tokio::test]
async fn v436_retains_top_k_and_leaves_scheduler_weights_inherited() {
    let (_dir, path, db) = previous_database(436).await;
    sqlx::query(
        "UPDATE panel_settings SET openai_advanced_scheduler_lb_top_k='11' WHERE singleton=1",
    )
    .execute(&db)
    .await
    .unwrap();
    drop(Store::open(&path).await.unwrap());
    let state:(String, Option<String>,i64) = sqlx::query_as("SELECT openai_advanced_scheduler_lb_top_k,
        openai_advanced_scheduler_sticky_weighted_enabled,(SELECT count(*) FROM openai_scheduler_weights)
        FROM panel_settings WHERE singleton=1").fetch_one(&db).await.unwrap();
    assert_eq!(state, ("11".into(), None, 0));
}

#[tokio::test]
async fn v437_preserves_weights_and_persists_account_selection_on_reopen() {
    let (_dir, path, db) = previous_database(437).await;
    sqlx::raw_sql("UPDATE panel_settings SET openai_advanced_scheduler_lb_top_k='3' WHERE singleton=1;
        INSERT INTO openai_scheduler_weights(name,value) VALUES('openai_advanced_scheduler_weight_upstream_cost','8');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','vectors','openai','apikey');")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let (top_k, weight, selections): (String, String, i64) = sqlx::query_as(
        "SELECT openai_advanced_scheduler_lb_top_k,
        (SELECT value FROM openai_scheduler_weights WHERE name='openai_advanced_scheduler_weight_upstream_cost'),
        (SELECT count(*) FROM openai_account_last_scheduled) FROM panel_settings WHERE singleton=1")
        .fetch_one(&db).await.unwrap();
    assert_eq!((top_k, weight, selections), ("3".into(), "8".into(), 0));
    let insert = "INSERT INTO openai_account_last_scheduled(account_id,selected_at) VALUES(?,1000)";
    assert!(
        sqlx::query(insert)
            .bind("missing")
            .execute(&db)
            .await
            .is_err()
    );
    sqlx::query(insert).bind("a").execute(&db).await.unwrap();
    db.close().await;
    drop(Store::open(&path).await.unwrap());
    let reopened = SqlitePool::connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    let saved: i64 = sqlx::query_scalar(
        "SELECT selected_at FROM openai_account_last_scheduled WHERE account_id='a'",
    )
    .fetch_one(&reopened)
    .await
    .unwrap();
    assert_eq!(saved, 1000);
}

#[tokio::test]
async fn v438_uses_only_matching_unexpired_source_selection_and_newer_local_activity() {
    let (_dir, path, db) = previous_database(438).await;
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','vector','openai','apikey');
        INSERT INTO legacy_account_creation_times VALUES('old',0);
        INSERT INTO legacy_account_creation_manifest VALUES(1,'paired',1);
        INSERT INTO account_import_origins VALUES('paired','old','a',zeroblob(32),'{}');
        INSERT INTO openai_account_last_scheduled VALUES('a',unixepoch()-1000);")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let local: i64 = sqlx::query_scalar(
        "SELECT selected_at FROM openai_account_last_scheduled WHERE account_id='a'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let effective = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT max(selected_at) FROM current_openai_last_scheduled WHERE account_id='a'",
        )
        .fetch_one(&db)
        .await
        .unwrap()
    };
    assert_eq!(effective().await, local);
    sqlx::query("INSERT INTO legacy_openai_last_scheduled VALUES('old',?,(unixepoch()+600)*1000)")
        .bind(local + 10)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(effective().await, local + 10);
    sqlx::query("UPDATE legacy_account_creation_manifest SET source_id='unrelated'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(effective().await, local);
    sqlx::raw_sql(
        "UPDATE legacy_account_creation_manifest SET source_id='paired';
        UPDATE openai_account_last_scheduled SET selected_at=selected_at+20;",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(effective().await, local + 20);
    sqlx::raw_sql(
        "UPDATE openai_account_last_scheduled SET selected_at=selected_at-20;
        UPDATE legacy_openai_last_scheduled SET expires_ms=(unixepoch()-1)*1000;",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(effective().await, local);
}

#[tokio::test]
async fn v439_chat_reservations_keep_their_original_billing_policy() {
    let (_dir, path, db) = previous_database(439).await;
    insert_openai_billing_fixture(&db).await;
    sqlx::query(
        "INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,
         explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,
         created_us,state,tariff,chat_upstream,responses_http_stream)
         VALUES('old-chat','u','k','a','g',randomblob(32),randomblob(32),1,'gpt-4.1-mini',
         100000000,10000,0,1,'UTC','0.01',1,'sending','responses-mini-v1','/v1/chat/completions',0)",
    ).execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let old: (bool, i64) = sqlx::query_as(
        "SELECT chat_simple,
        (SELECT count(*) FROM pending_wallet_estimates WHERE user_id='u' AND estimate='0.01')
        FROM message_calls WHERE id='old-chat'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(old, (false, 1));
    assert!(
        sqlx::query("UPDATE message_calls SET chat_simple=1 WHERE id='old-chat'")
            .execute(&db)
            .await
            .is_err()
    );
}

async fn insert_openai_billing_fixture(db: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
         INSERT INTO groups(id,name,platform) VALUES('g','Chat','openai');
         INSERT INTO personal_keys(id,user_id,name,policy,created_at,updated_at,deleted_at)
             VALUES('k','u','chat','{}','then','then','then');
         INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a','Chat','openai','apikey');",
    )
    .execute(db)
    .await
    .unwrap();
}

#[tokio::test]
async fn v440_responses_reservations_keep_their_original_billing_policy() {
    verify_legacy_responses_reservation(440, Some(false)).await;
}

#[tokio::test]
async fn v441_native_ws_reservations_keep_their_original_billing_policy() {
    verify_legacy_responses_reservation(441, None).await;
}

async fn verify_legacy_responses_reservation(version: usize, http_stream: Option<bool>) {
    let (_dir, path, db) = previous_database(version).await;
    insert_openai_billing_fixture(&db).await;
    sqlx::query(
        "INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,
         explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,
         created_us,state,tariff,responses_http_stream)
         VALUES('old-response','u','k','a','g',randomblob(32),randomblob(32),1,'gpt-4.1-mini',
         100000000,10000,0,1,'UTC','0.01',1,'sending','responses-mini-v1',?)",
    )
    .bind(http_stream)
    .execute(&db)
    .await
    .unwrap();
    drop(Store::open(&path).await.unwrap());
    let reservation: (bool, bool, String) = sqlx::query_as(
        "SELECT m.responses_simple,m.ws_simple,p.estimate FROM message_calls m
         JOIN pending_wallet_estimates p ON p.user_id=m.user_id WHERE m.id='old-response'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(reservation, (false, false, "0.01".to_owned()));
    assert!(
        sqlx::query(if http_stream.is_some() {
            "UPDATE message_calls SET responses_simple=1 WHERE id='old-response'"
        } else {
            "UPDATE message_calls SET ws_simple=1 WHERE id='old-response'"
        })
        .execute(&db)
        .await
        .is_err()
    );
}

#[tokio::test]
async fn v443_stock_reservations_are_not_consumed_by_upgrade() {
    let (_dir, path, db) = previous_database(443).await;
    sqlx::raw_sql("INSERT INTO legacy_plan_stock VALUES('plan',2,1);
        INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us)
        VALUES('plan','group','Plan','5',2,0,0);").execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let stock: (i64, i64, i64) = sqlx::query_as(
        "SELECT stock_quantity,stock_frozen,
        (SELECT count(*) FROM imported_subscription_stock_consumptions)
        FROM admin_payment_plan_catalog WHERE id='plan'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(stock, (2, 1, 0));
}

#[tokio::test]
async fn v444_imported_subscription_holds_keep_status_and_frozen_buckets() {
    let (_dir, path, db) = previous_database(444).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('old-user','member@example.test','unused','user');
        UPDATE wallet_balances SET recharge_balance='3.00000000',frozen_recharge_balance='2.00000000' WHERE user_id='old-user';
        INSERT INTO legacy_wallet_holds VALUES('old-hold','old-user','subscription_order','old-order','held','2.00000000','0.00000000','2.00000000','0.00000000','0.00000000','0.00000000',1,1);")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let row:(String,String,String,i64)=sqlx::query_as("SELECT h.status,w.recharge_balance,w.frozen_recharge_balance,
        (SELECT count(*) FROM imported_subscription_wallet_events) FROM current_order_wallet_holds h JOIN wallet_balances w USING(user_id) WHERE h.id='old-hold'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        ("held".into(), "3.00000000".into(), "2.00000000".into(), 0)
    );
}

#[tokio::test]
async fn v445_subscription_wallet_entries_keep_amounts_and_ownership() {
    let (_dir, path, db) = previous_database(445).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('member','member@example.test','unused','user');
        INSERT INTO payment_history_records(kind,id,parent,created_us,status,order_type,payment_type,email,name,trade_no,envelope)
        VALUES('order','one','member',1,'COMPLETED','subscription','wallet','','','',X'00'),
              ('order','two','member',1,'COMPLETED','subscription','alipay','','','',X'00');
        INSERT INTO legacy_order_inventory(id,inventory_status) VALUES('one','NONE'),('two','NONE');
        INSERT INTO legacy_wallet_holds VALUES
        ('first','member','subscription_order','one','held','3.00000000','0.00000000','3.00000000','0.00000000','0.00000000','0.00000000',1,1),
        ('second','member','subscription_order','two','released','2.00000000','0.00000000','2.00000000','0.00000000','0.00000000','0.00000000',1,1);
        INSERT INTO imported_subscription_wallet_events VALUES
        ('w1','one','first','capture','-3.00000000','-3.00000000','0.00000000','5.00000000','5.00000000','0.00000000','0.00000000',3),
        ('w2','two','second','debit','-2.00000000','-2.00000000','0.00000000','5.00000000','3.00000000','0.00000000','0.00000000',4);")
        .execute(&db).await.unwrap();
    let entries = || {
        sqlx::query_as::<_,(String,String,String,String,String,String,String,String,String,i64)>(
        "SELECT w.id,w.source_id,w.user_id,h.id,h.status,w.action,w.amount,w.recharge_before,w.recharge_after,w.created_at_us
        FROM subscription_wallet_events w JOIN current_order_wallet_holds h ON h.reference_id=w.source_id ORDER BY w.id"
    ).fetch_all(&db)
    };
    let before = entries().await.unwrap();
    assert_eq!(before.len(), 2);
    drop(Store::open(&path).await.unwrap());
    assert_eq!(entries().await.unwrap(), before);
    let releases: i64 =
        sqlx::query_scalar("SELECT count(*) FROM imported_subscription_stock_releases")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(releases, 0);
}

#[tokio::test]
async fn v446_archived_orders_stay_hidden_until_confirmed_payment() {
    let (_dir, path, db) = previous_database(446).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('old-user','member@example.test','unused','user');
        INSERT INTO payment_history_records(kind,id,parent,created_us,deleted_us,status,order_type,payment_type,email,name,trade_no,envelope)
        VALUES('order','old-cancel','old-user',1,42,'CANCELLED','subscription','wxpay','','','a',X'00'),
              ('order','old-failed','old-user',1,45,'FAILED','subscription','alipay','','','b',X'00'),
              ('order','local-archive','old-user',2,NULL,'CANCELLED','subscription','alipay','','','c',X'00');
        INSERT INTO payment_order_archives(id,order_id,actor_id,source_id,deleted_at)
        VALUES('archived','local-archive','old-user','src','2020-01-01T00:00:00Z');").execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let callbacks: Vec<(String, Option<i64>, bool)> = sqlx::query_as(
        "SELECT id,deleted_us,restore_import FROM reconcilable_payment_orders ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        callbacks,
        [
            ("local-archive".into(), None, true),
            ("old-cancel".into(), Some(42), true)
        ]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM current_payment_orders")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM payment_history_records WHERE kind='audit'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn v447_cancellation_releases_keep_their_receipt_and_history_after_upgrade() {
    let (_dir, path, db) = previous_database(447).await;
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','member@example.test','unused','user');
        INSERT INTO payment_history_records(kind,id,parent,created_us,status,order_type,payment_type,email,name,trade_no,envelope)
        VALUES('order','cancelled','u',1,'PENDING','subscription','','','','',X'00'),
              ('order','pending','u',1,'PENDING','subscription','','','','',X'00');
        INSERT INTO legacy_order_inventory(id,inventory_status) VALUES('cancelled','NONE'),('pending','NONE');
        INSERT INTO order_cancellations(id,order_id,source_id,actor_id,actor_kind,created_us,created_at)
        VALUES('cancel','cancelled','src','u','user',2,'then');
        INSERT INTO legacy_wallet_holds VALUES
        ('h','u','subscription_order','cancelled','held','4','0','4','0','0','0',1,1),
        ('h2','u','subscription_order','pending','held','4','0','4','0','0','0',1,1);
        INSERT INTO order_wallet_releases VALUES('r','cancelled','h','u','4','4','0','0','4','0','0',2);")
        .execute(&db).await.unwrap();
    let ledger = || {
        sqlx::query_as::<_,(String,String,String,String,String,i64)>(
        "SELECT id,user_id,action,amount,source_id,created_at_us FROM restored_wallet_history WHERE id='r'").fetch_one(&db)
    };
    let before = ledger().await.unwrap();
    drop(Store::open(&path).await.unwrap());
    assert_eq!(ledger().await.unwrap(), before);
    let origin: (String, String) =
        sqlx::query_as("SELECT reason,cancelled_order_id FROM order_wallet_releases WHERE id='r'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(origin, ("cancelled".into(), "cancelled".into()));
    assert!(
        sqlx::query("DELETE FROM order_cancellations WHERE id='cancel'")
            .execute(&db)
            .await
            .is_err()
    );
    let insert_expired = || {
        sqlx::query("INSERT INTO order_wallet_releases(id,order_id,hold_id,user_id,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us,reason)
        VALUES('r2','pending','h2','u','4','4','0','0','4','0','0',4,'expired')").execute(&db)
    };
    assert!(insert_expired().await.is_err());
    sqlx::query(
        "UPDATE payment_history_records SET status='EXPIRED' WHERE kind='order' AND id='pending'",
    )
    .execute(&db)
    .await
    .unwrap();
    insert_expired().await.unwrap();
    let status: String =
        sqlx::query_scalar("SELECT status FROM current_order_wallet_holds WHERE id='h2'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(status, "released");
    assert!(insert_expired().await.is_err());
}

#[tokio::test]
async fn live_closure_upgrade_preserves_unresolved_financial_inputs() {
    let (_tmp, _path, db) = previous_database(448).await;
    sqlx::query("INSERT INTO legacy_live_billing_inputs(source_id,call_hash,key_id,source_account_id,request_tag,receipt_state,envelope)
        VALUES('fixture',zeroblob(32),'key','account',zeroblob(32),'observed',zeroblob(64))")
        .execute(&db).await.unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    let state:(i64,i64,i64) = sqlx::query_as("SELECT
        (SELECT count(*) FROM legacy_live_billing_inputs WHERE source_id='fixture' AND receipt_state='observed' AND envelope=zeroblob(64)),
        (SELECT count(*) FROM live_unmapped_closures), (SELECT count(*) FROM live_call_identities)")
        .fetch_one(&db).await.unwrap();
    assert_eq!(state, (1, 0, 0));
}

#[tokio::test]
async fn v449_pending_voice_reservation_keeps_standard_billing() {
    let (_dir, path, db) = previous_database(449).await;
    insert_openai_billing_fixture(&db).await;
    sqlx::raw_sql("UPDATE groups SET platform='grok'; UPDATE upstream_accounts SET platform='grok';
        INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,model,
            rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,tariff,
            price_version,responses_http_stream,chat_platform,voice_quote)
        VALUES('old-voice','u','k','a','g',randomblob(32),randomblob(32),1,'tts',100000000,10000,0,1,
            'UTC','0.001',1,'sending','responses-mini-v1','grok-voice-v1',0,'grok',json_object('mode','tts','endpoint','/tts'))")
        .execute(&db).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let result: (bool, String) = sqlx::query_as(
        "SELECT m.voice_simple,p.estimate FROM message_calls m
        JOIN pending_wallet_estimates p USING(user_id) WHERE m.id='old-voice'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(result, (false, "0.001".into()));
    assert!(
        sqlx::query("UPDATE message_calls SET voice_simple=1 WHERE id='old-voice'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn v450_grok_search_reservations_retain_standard_mode() {
    let (_dir, path, db) = previous_database(450).await;
    insert_openai_billing_fixture(&db).await;
    sqlx::raw_sql(
        "UPDATE groups SET platform='grok'; UPDATE upstream_accounts SET platform='grok';",
    )
    .execute(&db)
    .await
    .unwrap();
    for kind in ["web", "x"] {
        let model = format!("grok-{kind}-search");
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,
            explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,
            state,tariff,price_version,responses_http_stream,chat_platform,group_text_quote,
            grok_search_price_per_1k,grok_search_endpoint)
            VALUES(?,'u','k','a','g',randomblob(32),randomblob(32),1,?,100000000,10000,1,1,'UTC','0.005',1,
            'sending','responses-mini-v1',?,0,'grok','{}','5',?)")
            .bind(kind).bind(&model).bind(format!("{model}-v1")).bind(format!("/v1/{kind}_search"))
            .execute(&db).await.unwrap();
    }
    drop(Store::open(&path).await.unwrap());
    let (standard, reserved): (i64, i64) = sqlx::query_as(
        "SELECT count(*),
        (SELECT count(*) FROM pending_wallet_estimates WHERE user_id='u' AND estimate='0.005')
        FROM message_calls WHERE grok_search_simple=0 AND meter_total=1 AND meter_windows=1",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!((standard, reserved), (2, 2));
    assert!(
        sqlx::query("UPDATE message_calls SET grok_search_simple=1,meter_total=0 WHERE id='web'")
            .execute(&db)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn v451_billing_lookup_preserves_both_keys_for_one_request() {
    let (_dir, path, db) = previous_database(451).await;
    for key in ["first", "second"] {
        sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,archive_created_us,archived_us)
            VALUES(?,zeroblob(32),randomblob(32),'source',1,1)").bind(key).execute(&db).await.unwrap();
    }
    drop(Store::open(&path).await.unwrap());
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT key_id FROM usage_billing_keys INDEXED BY usage_billing_request_tag
        WHERE request_tag=zeroblob(32) ORDER BY key_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(keys, ["first", "second"]);
}

#[tokio::test]
async fn v452_live_usage_lookup_preserves_duplicate_history() {
    let (_dir, _path, db) = previous_database(452).await;
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','fixture@example.test','unused','user')")
        .execute(&db).await.unwrap();
    let hash = "ac".repeat(32);
    for (id, request) in [("first", hash.as_str()), ("second", &hash), ("short", "ac")] {
        sqlx::query("INSERT INTO legacy_usage_history(id,user_id,key_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
            VALUES(?,'u',?,1,'fixture',5,0,0,json_object('request_id',?,'request_type','live'))")
            .bind(id).bind(id).bind(request).execute(&db).await.unwrap();
    }
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM legacy_live_request_usage WHERE request_id=? ORDER BY id",
    )
    .bind(hash)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(ids, ["first", "second"]);
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM legacy_live_request_usage),
        (SELECT count(*) FROM legacy_usage_history)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (2, 3));
}

#[tokio::test]
async fn v453_level_inputs_recover_missing_costs_from_verified_history() {
    let (_dir, _path, db) = previous_database(453).await;
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','fixture@example.test','unused','user')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    for (id, age, cost) in [
        ("edge", 721, "0.0000000001"),
        ("existing", 700, "1.0000000000"),
        ("old", 769, "1"),
        ("free", 721, "0"),
        ("credit", 721, "-1"),
    ] {
        sqlx::query("INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
            VALUES(?,'u',(unixepoch()-?*3600)*1000000,'fixture',1,0,0,?)")
            .bind(id).bind(age).bind(format!("{{\"actual_cost\":{cost}}}"))
            .execute(&db).await.unwrap();
    }
    sqlx::query("INSERT INTO usage_cost_events SELECT id,user_id,measured_us,'1' FROM legacy_usage_history WHERE id='existing'")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_usage_manifest SELECT 1,'fixture',count(*),min(measured_us),max(measured_us),'0','0','10000000001' FROM legacy_usage_history")
        .execute(&db).await.unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    let events: Vec<(String, String)> =
        sqlx::query_as("SELECT id,actual_cost FROM usage_cost_events ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        events,
        [
            ("edge".into(), "0.0000000001".into()),
            ("existing".into(), "1".into())
        ]
    );
}

#[tokio::test]
async fn v454_membership_times_distinguish_old_links_from_new_bindings() {
    let (_dir, _path, db) = previous_database(454).await;
    insert_openai_billing_fixture(&db).await;
    let insert =
        "INSERT INTO upstream_account_groups(account_id,group_id,priority) VALUES('a','g',3)";
    let read =
        "SELECT created_us FROM upstream_account_groups WHERE account_id='a' AND group_id='g'";
    sqlx::query(insert).execute(&db).await.unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>(read)
            .fetch_one(&db)
            .await
            .unwrap(),
        None
    );
    sqlx::query("DELETE FROM upstream_account_groups WHERE account_id='a' AND group_id='g'")
        .execute(&db)
        .await
        .unwrap();
    let start: i64 = sqlx::query_scalar("SELECT unixepoch()*1000000")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query(insert).execute(&db).await.unwrap();
    let stamp: i64 = sqlx::query_scalar(read).fetch_one(&db).await.unwrap();
    let end: i64 = sqlx::query_scalar("SELECT (unixepoch()+1)*1000000")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!((start..end).contains(&stamp));
    sqlx::query(
        "UPDATE upstream_account_groups SET priority=9 WHERE account_id='a' AND group_id='g'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(read)
            .fetch_one(&db)
            .await
            .unwrap(),
        stamp
    );
}

#[tokio::test]
async fn gateway_policy_v473_starts_on_deployment_and_preserves_upstream_and_history() {
    let (_dir, path, pool) = previous_database(473).await;
    sqlx::query("UPDATE panel_settings SET openai_upstream=?,openai_advanced_scheduler_enabled='true' WHERE singleton=1")
        .bind(r#"{"revision":3,"min_cli":"1.2.3"}"#)
        .execute(&pool).await.unwrap();
    drop(Store::open(&path).await.unwrap());
    let (revision, policy): (i64, Option<String>) =
        sqlx::query_as("SELECT revision,policy FROM openai_gateway_policy WHERE singleton=1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((revision, policy), (0, None));
    let existing: (String,String) = sqlx::query_as(
        "SELECT openai_upstream,openai_advanced_scheduler_enabled FROM panel_settings WHERE singleton=1"
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(existing.0, r#"{"revision":3,"min_cli":"1.2.3"}"#);
    assert_eq!(existing.1, "true");
    drop(Store::open(&path).await.unwrap());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM openai_gateway_policy")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

package repository

import (
	"context"
	"database/sql"
	"encoding/json"
	"os"
	"testing"

	"github.com/AsukaCC/EasySub2api/internal/service"
	"github.com/stretchr/testify/require"
)

func TestEasyApiAccountTierContract(t *testing.T) {
	db, err := sql.Open("postgres", os.Getenv("EASYAPI_CONTRACT_DSN"))
	require.NoError(t, err)
	t.Cleanup(func() { _ = db.Close() })
	repo := NewAccountRepository(nil, db, nil).(service.AccountSubscriptionTierRepository)
	exec := func(query string) {
		_, err := db.Exec(query)
		require.NoError(t, err)
	}
	check := func(platform, expected string) {
		rows, err := repo.ListSubscriptionTiers(context.Background(), platform)
		require.NoError(t, err)
		raw, err := json.Marshal(rows)
		require.NoError(t, err)
		require.JSONEq(t, expected, string(raw))
	}
	check("", "[]")
	exec(`INSERT INTO accounts(name,platform,type,credentials,extra) VALUES
		('parent','openai','oauth','{"plan_type":" Team / Plus "}','{}'),
		('unknown','openai','apikey','{}','{}'),
		('gemini','gemini','oauth','{"tier_id":"Team-Plus","plan_type":"other"}','{}'),
		('recent','grok','oauth','{"subscription_tier":"SuperGrokPro"}',
		 jsonb_build_object('grok_usage_snapshot',jsonb_build_object('updated_at',now(),'model','grok-4.5','requests',jsonb_build_object('limit',8300)))),
		('stale','grok','oauth','{"subscription_tier":"SuperGrokPro"}',
		 jsonb_build_object('grok_usage_snapshot',jsonb_build_object('updated_at',now()-interval '2 days','plan_from_45_responses','supergrok_heavy')));
		INSERT INTO accounts(name,platform,type,parent_account_id,quota_dimension)
		 SELECT 'shadow','openai','oauth',id,'spark' FROM accounts WHERE name='parent';`)
	check("", `[{"value":"__unrecognized__","label":"Unrecognized","account_count":1},
		{"value":"supergrok","label":"Supergrok","account_count":1},
		{"value":"supergrok_heavy","label":"Supergrok Heavy","account_count":1},
		{"value":"team_plus","label":"Team Plus","account_count":3}]`)
	exec(`UPDATE accounts SET credentials='{"plan_type":"pro"}' WHERE name='parent';
		UPDATE accounts SET deleted_at=now() WHERE name='unknown';`)
	check("openai", `[{"value":"pro","label":"Pro","platform":"openai","account_count":1},
		{"value":"team_plus","label":"Team Plus","platform":"openai","account_count":1}]`)
	exec(`UPDATE accounts SET credentials='{"plan_type":"enterprise"}', subscription_tier='enterprise' WHERE name='parent'`)
	check("openai", `[{"value":"enterprise","label":"Enterprise","platform":"openai","account_count":2}]`)
	check("missing", "[]")
}

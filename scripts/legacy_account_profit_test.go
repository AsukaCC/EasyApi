package repository

import (
	"context"
	"database/sql"
	"os"
	"testing"
	"time"

	"entgo.io/ent/dialect"
	entsql "entgo.io/ent/dialect/sql"
	dbent "github.com/AsukaCC/EasySub2api/ent"
	_ "github.com/AsukaCC/EasySub2api/ent/runtime"
	"github.com/AsukaCC/EasySub2api/internal/pkg/timezone"
	"github.com/AsukaCC/EasySub2api/internal/pkg/usagestats"
	"github.com/AsukaCC/EasySub2api/internal/service"
	"github.com/stretchr/testify/require"
)

func TestEasyApiAccountProfitContract(t *testing.T) {
	require.NoError(t, timezone.Init("Asia/Shanghai"))
	today := timezone.Today()
	db, err := sql.Open("postgres", os.Getenv("EASYAPI_CONTRACT_DSN"))
	require.NoError(t, err)
	client := dbent.NewClient(dbent.Driver(entsql.OpenDB(dialect.Postgres, db)))
	t.Cleanup(func() { _ = client.Close() })
	ctx := context.Background()
	repo := NewUsageLogRepository(client, db).(*usageLogRepository)
	id := func(query string, args ...any) string {
		var value string
		require.NoError(t, db.QueryRow(query, args...).Scan(&value))
		return value
	}
	exec := func(query string, args ...any) { _, err := db.Exec(query, args...); require.NoError(t, err) }
	owner := id(`INSERT INTO users(email,password_hash) VALUES('profit@example.test','fixture') RETURNING id`)
	key := id(`INSERT INTO api_keys(user_id,name,key) VALUES($1,'fixture',gen_random_uuid()::text) RETURNING id`, owner)
	account := id(`INSERT INTO accounts(name,platform,type,created_at) VALUES('Sample','openai','apikey',$1) RETURNING id`, today.AddDate(0, 0, -40))
	exec(`INSERT INTO accounts(name,platform,type) VALUES('Empty','gemini','apikey')`)
	// Local midnight is the previous UTC date. Exercise both ends of each rolling window.
	offsets := []int{0, -6, -7, -29, -30}
	for _, offset := range offsets {
		exec(`INSERT INTO usage_logs(user_id,api_key_id,account_id,model,actual_cost,total_cost,account_stats_cost,account_rate_multiplier,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,created_at)
     VALUES($1,$2,$3,'fixture',5.25,8,1.25,2,1,2,4,8,$4)`, owner, key, account, today.AddDate(0, 0, offset))
	}
	exec(`INSERT INTO usage_logs(user_id,api_key_id,account_id,model,actual_cost,total_cost,account_stats_cost,account_rate_multiplier,created_at) VALUES($1,$2,$3,'fixture',1,0.5,NULL,NULL,$4)`, owner, key, account, today)
	detail := func(page int) *usagestats.AccountProfitResponse {
		value, err := repo.GetAccountProfit(ctx, account, today.AddDate(0, 0, -2), today.AddDate(0, 0, 1), page, 2)
		require.NoError(t, err)
		return value
	}
	checkPeriod := func(p usagestats.AccountProfitPeriod, days int) {
		count := float64(days)
		require.Equal(t, 5.25*count+1, p.RevenuePoints)
		require.Equal(t, 2.5*count+0.5, p.CostUSD)
		require.Equal(t, 2.75*count+0.5, p.ProfitPoints)
		require.EqualValues(t, days+1, p.Requests)
		require.EqualValues(t, days*15, p.Tokens)
	}
	result := detail(1)
	checkPeriod(result.Today, 1)
	checkPeriod(result.Period7d, 2)
	checkPeriod(result.Period30d, 4)
	checkPeriod(result.Lifetime, 5)
	for _, window := range []struct {
		start  time.Time
		period usagestats.AccountProfitPeriod
	}{{timezone.StartOfWeek(today), result.Week}, {timezone.StartOfMonth(today), result.Month}} {
		days := 0
		for _, offset := range offsets {
			if !today.AddDate(0, 0, offset).Before(window.start) {
				days++
			}
		}
		checkPeriod(window.period, days)
	}
	require.EqualValues(t, 3, result.Total)
	require.True(t, result.HasMore)
	require.Len(t, result.History, 2)
	require.Equal(t, today.Format("2006-01-02"), result.History[0].Date)
	require.Equal(t, result.Today, result.History[0].AccountProfitPeriod)
	require.Equal(t, usagestats.AccountProfitPeriod{}, result.History[1].AccountProfitPeriod)
	last := detail(2)
	require.False(t, last.HasMore)
	require.Len(t, last.History, 1)
	require.Equal(t, today.AddDate(0, 0, -2).Format("2006-01-02"), last.History[0].Label)
	cost := 25.5
	settings, err := repo.SetAccountProfitSubscriptionCost(ctx, account, &cost)
	require.NoError(t, err)
	require.NotNil(t, settings.UpdatedAt)
	result = detail(1)
	require.Equal(t, -3.5, result.Period30d.ProfitPoints)
	require.Equal(t, 10.5, result.Period30d.CostUSD)
	checkPeriod(result.Lifetime, 5)
	list := func(search string) *usagestats.AccountProfitListResponse {
		value, err := repo.ListAccountProfit(ctx, usagestats.AccountProfitListParams{Page: 1, PageSize: 1, Search: search, SortBy: "period_30d_profit", SortOrder: "asc"})
		require.NoError(t, err)
		return value
	}
	page := list("")
	require.EqualValues(t, 2, page.Total)
	require.Len(t, page.Items, 1)
	require.Equal(t, account, page.Items[0].ID)
	require.Equal(t, result.Period30d, page.Items[0].Period30d)
	require.EqualValues(t, 1, list("sAmP").Total)
	settings, err = repo.SetAccountProfitSubscriptionCost(ctx, account, nil)
	require.NoError(t, err)
	require.Nil(t, settings.UpdatedAt)
	checkPeriod(detail(1).Period30d, 4)
	accounts := NewAccountRepository(client, db, nil)
	_, err = accounts.GetByID(ctx, account)
	require.NoError(t, err)
	exec(`UPDATE accounts SET deleted_at=now() WHERE id=$1`, account)
	require.Zero(t, list("sAmP").Total)
	checkPeriod(detail(1).Lifetime, 5)
	_, err = accounts.GetByID(ctx, account)
	require.ErrorIs(t, err, service.ErrAccountNotFound)

	t.Run("selected source IDs retain first visible occurrence", func(t *testing.T) {
		create := func() string {
			return id(`INSERT INTO accounts(name,platform,type) VALUES('Selection twin','openai','apikey') RETURNING id`)
		}
		first, second := create(), create()
		missing := id("SELECT gen_random_uuid()::text")
		selected, err := accounts.GetByIDs(ctx, []string{missing, second, account, second, first})
		require.NoError(t, err)
		require.Len(t, selected, 2)
		require.Equal(t, second, selected[0].ID)
		require.Equal(t, first, selected[1].ID)
		require.Equal(t, selected[0].Name, selected[1].Name)
	})

	t.Run("profit list filters and quota sorting", func(t *testing.T) {
		exec(`INSERT INTO accounts(name,platform,type,credentials,extra,expires_at) VALUES
			('List-A','openai','oauth','{"plan_type":"Team"}',
			 jsonb_build_object('passive_weekly_quota',jsonb_build_object('used_percent',98,'reset_at',now()-interval '1 day'),
			 'codex_7d_used_percent',12,'codex_usage_updated_at',now()),now()+interval '2 days'),
			('List-B','openai','oauth','{"plan_type":"Team"}',
			 jsonb_build_object('passive_weekly_quota',jsonb_build_object('used_percent',65,'reset_at',now()+interval '2 days')),now()-interval '1 day'),
			('List-C','gemini','apikey','{}','{}',NULL),
			('List-D','gemini','apikey','{}','{}',now()+interval '10 days');
			UPDATE accounts SET schedulable=false, rate_limit_reset_at=now()+interval '1 day',
			    temp_unschedulable_until=now()+interval '1 hour' WHERE name='List-B';
			UPDATE accounts SET schedulable=false WHERE name='List-C';
			UPDATE accounts SET rate_limit_reset_at=now()+interval '1 day' WHERE name='List-D';`)
		load := func(p usagestats.AccountProfitListParams) *usagestats.AccountProfitListResponse {
			t.Helper()
			p.Search = "lIsT-"
			if p.Page == 0 {
				p.Page = 1
			}
			if p.PageSize == 0 {
				p.PageSize = 10
			}
			res, err := repo.ListAccountProfit(ctx, p)
			require.NoError(t, err)
			return res
		}
		names := func(res *usagestats.AccountProfitListResponse) []string {
			result := make([]string, 0, len(res.Items))
			for _, row := range res.Items {
				result = append(result, row.Name)
			}
			return result
		}
		for _, pair := range []struct{ status, name string }{
			{"active", "List-A"}, {"temp_unschedulable", "List-B"}, {"unschedulable", "List-C"}, {"rate_limited", "List-D"},
		} {
			res := load(usagestats.AccountProfitListParams{Status: pair.status})
			require.Equal(t, []string{pair.name}, names(res))
			require.Equal(t, "active", res.Items[0].Status)
		}
		for _, pair := range []struct{ expiry, name string }{{"expiring", "List-A"}, {"expired", "List-B"}} {
			require.Equal(t, []string{pair.name}, names(load(usagestats.AccountProfitListParams{ExpiryStatus: pair.expiry, Platform: "openai", SubscriptionTier: "team"})))
		}
		require.Equal(t, []string{"List-C", "List-D"}, names(load(usagestats.AccountProfitListParams{
			Platform: "gemini", SubscriptionTier: service.AccountSubscriptionTierUnrecognizedFilter, SortBy: "lifetime_profit",
		})))
		order := usagestats.AccountProfitListParams{SortBy: "quota_7d_utilization", SortOrder: "desc", PageSize: 2}
		first := load(order)
		require.EqualValues(t, 4, first.Total)
		require.Equal(t, []string{"List-A", "List-B"}, names(first))
		require.Equal(t, 12.0, first.Items[0].Quota7d.UsedPercent)
		require.Equal(t, "openai_passive", first.Items[0].Quota7d.Source)
		require.Equal(t, 65.0, first.Items[1].Quota7d.UsedPercent)
		order.Page = 2
		second := load(order)
		require.Equal(t, []string{"List-C", "List-D"}, names(second))
		require.False(t, second.Items[0].Quota7d.Known)
		order.Page = 1
		order.SortOrder = "asc"
		require.Equal(t, []string{"List-B", "List-A"}, names(load(order)))
		// Keep the cost for the existing migration audit independent of this list sample.
		cost := 0.0
		_, err := repo.SetAccountProfitSubscriptionCost(ctx, first.Items[1].ID, &cost)
		require.NoError(t, err)
		for _, direction := range []string{"asc", "desc"} {
			rows := load(usagestats.AccountProfitListParams{SortBy: "period_30d_subscription_cost", SortOrder: direction})
			require.Equal(t, []string{"List-B", "List-A", "List-C", "List-D"}, names(rows))
			require.NotNil(t, rows.Items[0].SubscriptionCostPoints)
			require.Nil(t, rows.Items[1].SubscriptionCostPoints)
		}
		_, err = repo.SetAccountProfitSubscriptionCost(ctx, first.Items[1].ID, nil)
		require.NoError(t, err)

		// The exported float64 amounts coincide, but the SQL ranks the exact NUMERIC values.
		exec(`INSERT INTO account_profit_daily_rollups(account_id,bucket_date,revenue_points,profit_points)
			SELECT id::text,$1::date,amount,amount FROM accounts
			JOIN (VALUES ('List-A',999999999.0000000002),('List-B',999999999.0000000001)) AS v(n,amount)
			ON accounts.name=v.n`, today.Format("2006-01-02"))
		for _, field := range []string{"period_7d_revenue", "period_30d_profit", "lifetime_revenue"} {
			order := usagestats.AccountProfitListParams{Platform: "openai", SortBy: field, SortOrder: "asc", PageSize: 1}
			lower := load(order)
			order.Page = 2
			higher := load(order)
			require.EqualValues(t, 2, lower.Total)
			require.Equal(t, []string{"List-B"}, names(lower))
			require.Equal(t, []string{"List-A"}, names(higher))
			require.Equal(t, lower.Items[0].Period7d.RevenuePoints, higher.Items[0].Period7d.RevenuePoints)
		}
		exec(`DELETE FROM account_profit_daily_rollups WHERE account_id IN
			(SELECT id::text FROM accounts WHERE name IN ('List-A','List-B'))`)
	})

	t.Run("durable days and independently rounded profit", func(t *testing.T) {
		sample := id(`INSERT INTO accounts(name,platform,type,created_at)
			VALUES('Retained days','openai','apikey',$1) RETURNING id`, today.AddDate(0, 0, -2))
		add := func(day time.Time, revenue, base, rate string) string {
			return id(`INSERT INTO usage_logs(user_id,api_key_id,account_id,model,
				actual_cost,total_cost,account_rate_multiplier,input_tokens,created_at)
				VALUES($1,$2,$3,'fixture',$4,$5,$6,1,$7) RETURNING id`, owner, key, sample, revenue, base, rate, day)
		}
		yesterday := today.AddDate(0, 0, -1)
		add(yesterday, "0.0000000001", "0.0000000001", "0.5")
		remove := add(today, "5", "1", "1")
		add(today, "2", "3", "1")
		history := func() *usagestats.AccountProfitResponse {
			result, err := repo.GetAccountProfit(ctx, sample, yesterday, today.AddDate(0, 0, 1), 1, 2)
			require.NoError(t, err)
			require.Len(t, result.History, 2)
			return result
		}
		first := history()
		oldDay := first.History[1].AccountProfitPeriod
		require.Equal(t, usagestats.AccountProfitPeriod{
			RevenuePoints: 1e-10, CostUSD: 1e-10, ProfitPoints: 1e-10, Requests: 1, Tokens: 1,
		}, oldDay)
		require.Equal(t, float64(3), first.Today.ProfitPoints)
		exec(`DELETE FROM usage_logs WHERE account_id=$1 AND (created_at < $2 OR id=$3)`, sample, today, remove)
		partial := history()
		require.Equal(t, oldDay, partial.History[1].AccountProfitPeriod)
		require.Equal(t, usagestats.AccountProfitPeriod{
			RevenuePoints: 2, CostUSD: 3, ProfitPoints: -1, Requests: 1, Tokens: 1,
		}, partial.Today)
		exec(`DELETE FROM usage_logs WHERE account_id=$1`, sample)
		require.Equal(t, partial, history())
		retained := list("Retained days")
		require.Len(t, retained.Items, 1)
		require.Equal(t, partial.Lifetime, retained.Items[0].Lifetime)

		// Leave both stale and uncomputed buckets for the read-only migration preflight.
		add(today, "2", "3", "1")
		add(today, "5", "1", "1")
		add(today.AddDate(0, 0, -2), "2", "3", "1")
		exec(`WITH orphan AS (
			INSERT INTO account_profit_settings(account_id, subscription_cost_points)
			VALUES(gen_random_uuid()::text, 4) RETURNING account_id
		) INSERT INTO account_profit_daily_rollups(account_id,bucket_date)
		  SELECT account_id,$1::date FROM orphan`, today.Format("2006-01-02"))
		// A new account can reuse the name of an archived owner; snapshots also survive renames.
		exec(`INSERT INTO accounts(name,platform,type) VALUES('Sample','openai','apikey');
			UPDATE accounts SET name='Renamed' WHERE name='Retained days';
			INSERT INTO account_profit_daily_rollups(account_id,bucket_date,account_name_snapshot)
			VALUES('42',CURRENT_DATE,'Sample');
			INSERT INTO account_profit_settings(account_id,subscription_cost_points) VALUES('42',0)`)
	})
}

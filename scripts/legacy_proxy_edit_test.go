// Loaded into the fixed upstream repository's integration test package by the local PG harness.
package repository

import (
	"context"
	"encoding/json"
	"errors"
	"strings"
	"testing"

	"github.com/AsukaCC/EasySub2api/internal/service"
	"github.com/stretchr/testify/require"
)

func TestEasyApiEmailBlacklistStorage(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	admin := service.NewAdminService(NewUserRepository(client, integrationDB), nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	add := func(email, role string) string {
		var id string
		require.NoError(t, integrationDB.QueryRowContext(ctx, "INSERT INTO users(email,role,password_hash) VALUES($1,$2,'synthetic') RETURNING id", email, role).Scan(&id))
		return id
	}
	user := add("b.lacklist+source@googlemail.com", "user")
	add("b.lacklist@example.org", "user")
	operator := add("blacklist-admin@example.org", "admin")
	emails := []string{"blacklist@gmail.com", "blacklist@example.org", "blacklist-admin@example.org", "invalid"}
	matches, err := admin.FindActiveUsersByBlacklistedEmails(ctx, emails)
	require.NoError(t, err)
	require.Len(t, matches, 1)
	require.Equal(t, user, matches[0].ID)
	_, err = integrationDB.ExecContext(ctx, "INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,created_at,expires_at) VALUES('fixture-blacklist','fixture','Fixture',$1,0,'local','user',now(),now()+interval '1 day')", user)
	require.NoError(t, err)
	_, err = admin.BatchDisableUsers(ctx, []string{user, "invalid"})
	require.Error(t, err)
	targets := []string{"", user, user, operator}
	for _, want := range []int{1, 0} {
		affected, err := admin.BatchDisableUsers(ctx, targets)
		require.NoError(t, err)
		require.Equal(t, want, affected)
	}
	var revoked bool
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT revoked_at IS NOT NULL FROM mcp_oauth_grants WHERE id='fixture-blacklist'").Scan(&revoked))
	require.True(t, revoked)
}

func TestEasyApiAdminKeyGroupStorage(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	keys := NewAPIKeyRepository(client, integrationDB)
	admin := service.NewAdminService(NewUserRepository(client, integrationDB), NewAdminGroupRepository(client, integrationDB), nil, nil, keys, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, NewUserSubscriptionRepository(client), nil, nil, nil, nil, nil, nil)
	multi := admin.(interface {
		AdminUpdateAPIKeyGroups(context.Context, string, []string) (*service.AdminUpdateAPIKeyGroupIDResult, error)
	})
	var owner, keyID string
	require.NoError(t, integrationDB.QueryRowContext(ctx, "INSERT INTO users(email,password_hash) VALUES ('directory-key@example.test','synthetic') RETURNING id").Scan(&owner))
	require.NoError(t, integrationDB.QueryRowContext(ctx, "INSERT INTO api_keys(user_id,name,key) VALUES ($1,'group fixture',gen_random_uuid()::text) RETURNING id", owner).Scan(&keyID))
	group := func(name string, exclusive bool, status string) string {
		row, err := client.Group.Create().SetName(name).SetIsExclusive(exclusive).SetStatus(status).Save(ctx)
		require.NoError(t, err)
		return row.ID
	}
	first := group("first exclusive", true, "active")
	second := group("second standard", false, "active")
	inactive := group("inactive", false, "disabled")
	read := func(primary *string, ordered []string) {
		row, err := keys.GetByID(ctx, keyID)
		require.NoError(t, err)
		require.Equal(t, primary, row.GroupID)
		require.Equal(t, ordered, row.GroupIDs)
	}
	_, err := multi.AdminUpdateAPIKeyGroups(ctx, keyID, []string{first, inactive})
	require.Error(t, err)
	read(nil, []string{})
	result, err := multi.AdminUpdateAPIKeyGroups(ctx, keyID, []string{" " + first, "", second, first})
	require.NoError(t, err)
	require.True(t, result.AutoGrantedGroupAccess)
	require.Equal(t, first, *result.GrantedGroupID)
	read(&first, []string{first, second})
	_, err = admin.AdminUpdateAPIKeyGroupID(ctx, keyID, &second)
	require.NoError(t, err)
	read(&second, []string{first, second})
	_, err = multi.AdminUpdateAPIKeyGroups(ctx, keyID, []string{})
	require.NoError(t, err)
	read(nil, []string{})
	var granted int
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT count(*) FROM user_allowed_groups WHERE user_id=$1 AND group_id=$2", owner, first).Scan(&granted))
	require.Equal(t, 1, granted)
}

func TestEasyApiDuplicateProxyEdit(t *testing.T) {
	ctx := context.Background()
	tx := testEntTx(t)
	repo := newProxyRepositoryWithSQL(tx.Client(), tx)
	primary := mustCreateProxy(t, tx.Client(), &service.Proxy{Name: "first", Protocol: "http", Host: "first.invalid", Port: 80, Status: service.StatusActive})
	other := mustCreateProxy(t, tx.Client(), &service.Proxy{Name: "second", Protocol: "http", Host: "second.invalid", Port: 80, Status: service.StatusActive})
	loaded, err := repo.GetByID(ctx, primary.ID)
	require.NoError(t, err)
	loaded.Host = other.Host
	require.NoError(t, repo.Update(ctx, loaded))
	for _, id := range []string{primary.ID, other.ID} {
		row, err := repo.GetByID(ctx, id)
		require.NoError(t, err)
		require.Equal(t, id, row.ID)
		require.Equal(t, other.Host, row.Host)
	}
}

func TestEasyApiProxySoftDelete(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newProxyRepositoryWithSQL(client, integrationDB)
	admin := service.NewAdminService(nil, nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	reserve := mustCreateProxy(t, client, &service.Proxy{Name: "reserve", Host: "reserve.invalid"})
	primary := &service.Proxy{Name: "primary", Protocol: "http", Host: "primary.invalid", Port: 80, Status: service.StatusActive, BackupProxyID: &reserve.ID, FallbackMode: "proxy"}
	require.NoError(t, repo.Create(ctx, primary))
	bound := mustCreateAccount(t, client, &service.Account{Name: "historical", ProxyID: &reserve.ID})
	require.ErrorIs(t, admin.DeleteProxy(ctx, reserve.ID), service.ErrProxyInUse)
	batch, err := admin.BatchDeleteProxies(ctx, []string{reserve.ID})
	require.NoError(t, err)
	require.Nil(t, batch.DeletedIDs)
	require.Equal(t, service.ErrProxyInUse.Error(), batch.Skipped[0].Reason)
	_, err = integrationDB.ExecContext(ctx, "UPDATE accounts SET deleted_at=now() WHERE id=$1", bound.ID)
	require.NoError(t, err)
	missing := "00000000-0000-4000-8000-000000000000"
	batch, err = admin.BatchDeleteProxies(ctx, []string{"bad", reserve.ID, missing, reserve.ID})
	require.NoError(t, err)
	require.Equal(t, []string{reserve.ID, missing, reserve.ID}, batch.DeletedIDs)
	require.Len(t, batch.Skipped, 1)
	require.Equal(t, "bad", batch.Skipped[0].ID)
	require.Contains(t, batch.Skipped[0].Reason, "invalid input syntax for type uuid")
	compact := "00000000000040008000000000000000"
	grouped := "{0000-0000-0000-4000-8000-0000-0000-0000}"
	badFormat := "urn:uuid:" + missing
	batch, err = admin.BatchDeleteProxies(ctx, []string{compact, grouped, badFormat, ""})
	require.NoError(t, err)
	require.Equal(t, []string{compact, grouped}, batch.DeletedIDs)
	require.Len(t, batch.Skipped, 2)
	require.Equal(t, badFormat, batch.Skipped[0].ID)
	require.Equal(t, "", batch.Skipped[1].ID)
	require.NoError(t, admin.DeleteProxy(ctx, missing))
	var archived bool
	var oldBinding, backup string
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT p.deleted_at IS NOT NULL,a.proxy_id,q.backup_proxy_id FROM proxies p JOIN accounts a ON a.proxy_id=p.id JOIN proxies q ON q.backup_proxy_id=p.id WHERE p.id=$1", reserve.ID).Scan(&archived, &oldBinding, &backup))
	require.True(t, archived)
	require.Equal(t, reserve.ID, oldBinding)
	require.Equal(t, reserve.ID, backup)
	_, err = repo.GetByID(ctx, reserve.ID)
	require.ErrorIs(t, err, service.ErrProxyNotFound)
}

func TestEasyApiExplicitProxyCreation(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newProxyRepositoryWithSQL(client, integrationDB)
	admin := service.NewAdminService(nil, nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	input := service.CreateProxyInput{Name: "first", Protocol: "http", Host: "create.invalid", Port: 8080}
	first, err := admin.CreateProxy(ctx, &input)
	require.NoError(t, err)
	require.Equal(t, "active", first.Status)
	require.Equal(t, "none", first.FallbackMode)
	require.Zero(t, first.ExpiryWarnDays)
	require.NoError(t, admin.DeleteProxy(ctx, first.ID))
	// The physical FK can still target the archived UUID. The creation DTO
	// echoes its input spelling, whereas a subsequent GET returns canonical UUIDs.
	compact := strings.ReplaceAll(first.ID, "-", "")
	input.BackupProxyID = &compact
	input.FallbackMode = "proxy"
	second, err := admin.CreateProxy(ctx, &input)
	require.NoError(t, err)
	require.Equal(t, compact, *second.BackupProxyID)
	stored, err := repo.GetByID(ctx, second.ID)
	require.NoError(t, err)
	require.Equal(t, first.ID, *stored.BackupProxyID)
	third, err := admin.CreateProxy(ctx, &input)
	require.NoError(t, err)
	require.NotEqual(t, second.ID, third.ID)
}

func TestEasyApiBatchProxyStorageBounds(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newProxyRepositoryWithSQL(client, integrationDB)
	admin := service.NewAdminService(nil, nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	// The batch handler doesn't apply the item struct's binding validators.
	input := &service.CreateProxyInput{Name: "default", Protocol: "unknown", Host: "batch.invalid", Port: 0}
	row, err := admin.CreateProxy(ctx, input)
	require.NoError(t, err)
	stored, err := repo.GetByID(ctx, row.ID)
	require.NoError(t, err)
	require.Equal(t, "unknown", stored.Protocol)
	require.Zero(t, stored.Port)
	exists, err := admin.CheckProxyExists(ctx, input.Host, input.Port, "", "")
	require.NoError(t, err)
	require.True(t, exists)
	require.NoError(t, admin.DeleteProxy(ctx, row.ID))
	exists, err = admin.CheckProxyExists(ctx, input.Host, input.Port, "", "")
	require.NoError(t, err)
	require.False(t, exists)
	input.Host = ""
	_, err = admin.CreateProxy(ctx, input)
	require.Error(t, err)
	for _, sample := range []struct {
		host, user, pass string
		port             int
	}{
		{"batch.invalid", "", "", 1 << 31}, {"nul\x00.invalid", "", "", 80},
		{"batch.invalid", "nul\x00", "", 80}, {"batch.invalid", "", "nul\x00", 80},
	} {
		exists, lookupErr := admin.CheckProxyExists(ctx, sample.host, sample.port, sample.user, sample.pass)
		require.Error(t, lookupErr)
		require.False(t, exists)
	}
	input.Host = "batch.invalid"
	for _, protocol := range []string{"", "bad\x00scheme", strings.Repeat("界", 7)} {
		input.Protocol = protocol
		_, err = admin.CreateProxy(ctx, input)
		require.Error(t, err)
	}

}

type probeFixture struct {
	result *service.ProxyExitInfo
	err    error
}

func (p *probeFixture) ProbeProxy(_ context.Context, _ string) (*service.ProxyExitInfo, int64, error) {
	return p.result, 0, p.err
}

type latencyFixture struct {
	rows map[string]*service.ProxyLatencyInfo
	fail bool
}

func (c *latencyFixture) GetProxyLatencies(_ context.Context, _ []string) (map[string]*service.ProxyLatencyInfo, error) {
	return c.rows, nil
}
func (c *latencyFixture) SetProxyLatency(_ context.Context, id string, info *service.ProxyLatencyInfo) error {
	if c.fail {
		return errors.New("fixture unavailable")
	}
	c.rows[id] = info
	return nil
}
func TestEasyApiManualProxyMeasurement(t *testing.T) {
	ctx := context.Background()
	repo := newProxyRepositoryWithSQL(integrationEntClient, integrationDB)
	proxy := mustCreateProxy(t, integrationEntClient, &service.Proxy{Name: "offline", Protocol: "http", Host: "127.0.0.1", Port: 1, Status: "inactive"})
	p := &probeFixture{result: &service.ProxyExitInfo{IP: "192.0.2.7", Timezone: "Etc/UTC"}}
	c := &latencyFixture{rows: map[string]*service.ProxyLatencyInfo{proxy.ID: {QualityGrade: "A"}}}
	admin := service.NewAdminService(nil, nil, nil, repo, nil, nil, nil, nil, nil, p, c, nil, integrationEntClient, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	measured, err := admin.TestProxy(ctx, proxy.ID)
	require.NoError(t, err)
	wire, err := json.Marshal(measured)
	require.NoError(t, err)
	require.JSONEq(t, `{"success":true,"message":"Proxy is accessible","ip_address":"192.0.2.7","timezone":"Etc/UTC"}`, string(wire))
	require.NotNil(t, c.rows[proxy.ID].LatencyMs)
	require.Zero(t, *c.rows[proxy.ID].LatencyMs)
	p.err = errors.New("fixture connection failure")
	measured, err = admin.TestProxy(ctx, proxy.ID)
	require.NoError(t, err)
	wire, err = json.Marshal(measured)
	require.NoError(t, err)
	require.JSONEq(t, `{"success":false,"message":"fixture connection failure"}`, string(wire))
	require.Empty(t, c.rows[proxy.ID].IPAddress)
	require.Equal(t, "Etc/UTC", c.rows[proxy.ID].Timezone)
	require.Equal(t, "A", c.rows[proxy.ID].QualityGrade)
	c.fail = true
	p.err = nil
	measured, err = admin.TestProxy(ctx, proxy.ID)
	require.NoError(t, err)
	require.True(t, measured.Success)
	require.False(t, c.rows[proxy.ID].Success)
	require.NoError(t, admin.DeleteProxy(ctx, proxy.ID))
	_, err = admin.TestProxy(ctx, proxy.ID)
	require.ErrorIs(t, err, service.ErrProxyNotFound)
}

func TestEasyApiQualitySnapshot(t *testing.T) {
	ctx := context.Background()
	repo := newProxyRepositoryWithSQL(integrationEntClient, integrationDB)
	proxy := mustCreateProxy(t, integrationEntClient, &service.Proxy{Name: "quality", Protocol: "http", Host: "127.0.0.1", Port: 1, Status: "inactive"})
	p := &probeFixture{err: errors.New("fixture offline")}
	c := &latencyFixture{rows: map[string]*service.ProxyLatencyInfo{proxy.ID: {Timezone: "Etc/UTC", QualityGrade: "A", QualityCFRay: "prior-ray"}}}
	admin := service.NewAdminService(nil, nil, nil, repo, nil, nil, nil, nil, nil, p, c, nil, integrationEntClient, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	c.fail = true
	report, err := admin.CheckProxyQuality(ctx, proxy.ID)
	require.NoError(t, err)
	require.Equal(t, 78, report.Score)
	require.Equal(t, "A", c.rows[proxy.ID].QualityGrade)
	c.fail = false
	report, err = admin.CheckProxyQuality(ctx, proxy.ID)
	require.NoError(t, err)
	require.Equal(t, "B", report.Grade)
	require.Equal(t, 1, report.FailedCount)
	require.Equal(t, "通过 0 项，告警 0 项，失败 1 项，挑战 0 项", report.Summary)
	require.Len(t, report.Items, 1)
	wire, err := json.Marshal(report.Items[0])
	require.NoError(t, err)
	require.JSONEq(t, `{"target":"base_connectivity","status":"fail","message":"fixture offline"}`, string(wire))
	snapshot := c.rows[proxy.ID]
	require.False(t, snapshot.Success)
	require.Equal(t, "failed", snapshot.QualityStatus)
	require.Equal(t, report.CheckedAt, *snapshot.QualityCheckedAt)
	require.Equal(t, "Etc/UTC", snapshot.Timezone)
	require.Equal(t, report.Summary, snapshot.Message)
	require.Empty(t, snapshot.QualityCFRay)
	require.NoError(t, admin.DeleteProxy(ctx, proxy.ID))
	_, err = admin.CheckProxyQuality(ctx, proxy.ID)
	require.ErrorIs(t, err, service.ErrProxyNotFound)
}

// Use the fixed service and repository together with a real PostgreSQL UUID column.
func TestEasyApiAccountResetStorage(t *testing.T) {
	ctx := context.Background()
	tx := testEntTx(t)
	repo := newAccountRepositoryWithSQL(tx.Client(), tx, nil)
	row := mustCreateAccount(t, tx.Client(), &service.Account{Name: "reset fixture", Type: "apikey"})
	require.NoError(t, repo.SetError(ctx, row.ID, "synthetic failure"))
	got, err := repo.GetByID(ctx, row.ID)
	require.NoError(t, err)
	require.Equal(t, "error", got.Status)
	require.False(t, got.Schedulable)
	alias := strings.ToUpper(strings.ReplaceAll(row.ID, "-", ""))
	admin := service.NewAdminService(nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, tx.Client(), nil, nil, nil, nil, nil, nil, nil, nil, nil)
	got, err = admin.ClearAccountError(ctx, alias)
	require.NoError(t, err)
	require.Equal(t, row.ID, got.ID)
	require.Empty(t, got.ErrorMessage)
	require.Equal(t, "active", got.Status)
	require.False(t, got.Schedulable)
	_, err = admin.ClearAccountError(ctx, "00000000-0000-4000-8000-000000000000")
	require.ErrorIs(t, err, service.ErrAccountNotFound)
	require.ErrorContains(t, repo.ClearError(ctx, "bad"), "invalid input syntax for type uuid")
}

func TestEasyApiAccountDeleteStorage(t *testing.T) {
	ctx := context.Background()
	tx := testEntTx(t)
	client := tx.Client()
	repo := newAccountRepositoryWithSQL(client, tx, nil)
	admin := service.NewAdminService(nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	parent := mustCreateAccount(t, client, &service.Account{Name: "parent fixture"})
	child := mustCreateAccount(t, client, &service.Account{Name: "child fixture"})
	other := mustCreateAccount(t, client, &service.Account{Name: "unselected fixture"})
	group, err := client.Group.Create().SetName("archived account group").SetPlatform("anthropic").SetRateMultiplier(1).Save(ctx)
	require.NoError(t, err)
	_, err = client.ExecContext(ctx, "UPDATE accounts SET parent_account_id=$1, quota_dimension='spark' WHERE id=$2", parent.ID, child.ID)
	require.NoError(t, err)
	resultIDs := make(map[string]string)
	for _, id := range []string{parent.ID, child.ID, other.ID} {
		_, err = client.ExecContext(ctx, "INSERT INTO account_groups(account_id,group_id) VALUES($1,$2)", id, group.ID)
		require.NoError(t, err)
		rows, err := client.QueryContext(ctx, `WITH plan AS (
			INSERT INTO scheduled_test_plans(account_id) VALUES($1) RETURNING id
		) INSERT INTO scheduled_test_results(plan_id) SELECT id FROM plan RETURNING id`, id)
		require.NoError(t, err)
		require.True(t, rows.Next())
		var resultID string
		require.NoError(t, rows.Scan(&resultID))
		rows.Close()
		resultIDs[id] = resultID
	}
	// The batch's preflight only maps canonical strings back onto its inputs.
	alias := strings.ToUpper(strings.ReplaceAll(parent.ID, "-", ""))
	matches, err := admin.GetAccountsByIDs(ctx, []string{alias, other.ID})
	require.NoError(t, err)
	require.Len(t, matches, 1)
	require.Equal(t, other.ID, matches[0].ID)
	require.NoError(t, admin.DeleteAccount(ctx, parent.ID))
	check := func(id string, archived bool, count int) {
		t.Helper()
		rows, err := client.QueryContext(ctx, `SELECT deleted_at IS NOT NULL,
		(SELECT count(*) FROM account_groups WHERE account_id=a.id),
		(SELECT count(*) FROM scheduled_test_plans WHERE account_id=a.id)
		FROM accounts a WHERE a.id=$1`, id)
		require.NoError(t, err)
		defer rows.Close()
		require.True(t, rows.Next())
		var deleted bool
		var groups, plans int
		require.NoError(t, rows.Scan(&deleted, &groups, &plans))
		require.Equal(t, archived, deleted)
		require.Equal(t, count, groups)
		require.Equal(t, count, plans)
	}
	check(parent.ID, true, 0)
	check(child.ID, true, 0)
	check(other.ID, false, 1)
	// Prove the execution history belonging to the removed plans was cleared,
	// and that deleting their owner did not erase another account's results.
	rows, err := client.QueryContext(ctx, "SELECT id FROM scheduled_test_results WHERE id IN ($1,$2,$3)",
		resultIDs[parent.ID], resultIDs[child.ID], resultIDs[other.ID])
	require.NoError(t, err)
	var retained []string
	for rows.Next() {
		var id string
		require.NoError(t, rows.Scan(&id))
		retained = append(retained, id)
	}
	require.NoError(t, rows.Err())
	rows.Close()
	require.Equal(t, []string{resultIDs[other.ID]}, retained)
	for _, id := range []string{parent.ID, child.ID} {
		rows, err := client.QueryContext(ctx, "SELECT payload FROM scheduler_outbox WHERE event_type='account_changed' AND account_id=$1", id)
		require.NoError(t, err)
		require.True(t, rows.Next())
		var payload string
		require.NoError(t, rows.Scan(&payload))
		rows.Close()
		require.JSONEq(t, `{"group_ids":["`+group.ID+`"]}`, payload)
	}
	require.NoError(t, admin.DeleteAccount(ctx, parent.ID))
	missing := "00000000-0000-4000-8000-000000000000"
	require.NoError(t, admin.DeleteAccount(ctx, missing))
	require.NoError(t, admin.DeleteAccount(ctx, missing))
	rows, err = client.QueryContext(ctx, `SELECT count(*) FROM scheduler_outbox WHERE
		account_id=$1 AND event_type='account_changed' AND payload IS NULL`, missing)
	require.NoError(t, err)
	require.True(t, rows.Next())
	var pending int
	require.NoError(t, rows.Scan(&pending))
	rows.Close()
	require.Equal(t, 1, pending)
	_, err = admin.GetAccountsByIDs(ctx, []string{other.ID, "not-a-uuid"})
	require.ErrorContains(t, err, "invalid input syntax for type uuid")
}

// Exercise the same service entry point as the original toolbar's two scheduling buttons.
// Other upstream repository tests count all pending bulk events on this disposable DB.
func cleanupAccountBulkEvents(t *testing.T, id, alias string) {
	t.Helper()
	t.Cleanup(func() {
		_, err := integrationDB.Exec("DELETE FROM scheduler_outbox WHERE event_type='account_bulk_changed' AND (payload->'account_ids') ?| ARRAY[$1::text,$2::text]", id, alias)
		require.NoError(t, err)
	})
}

func TestEasyApiBulkAccountSchedulingStorage(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newAccountRepositoryWithSQL(client, integrationDB, nil)
	admin := service.NewAdminService(nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	current := mustCreateAccount(t, client, &service.Account{Name: "bulk scheduling target"})
	archived := mustCreateAccount(t, client, &service.Account{Name: "bulk scheduling archive"})
	_, err := integrationDB.ExecContext(ctx, "UPDATE accounts SET deleted_at=NOW() WHERE id=$1", archived.ID)
	require.NoError(t, err)
	alias := strings.ToUpper(strings.ReplaceAll(current.ID, "-", ""))
	missing := "00000000-0000-4000-8000-000000000000"
	cleanupAccountBulkEvents(t, current.ID, alias)
	selected := []string{alias, missing, archived.ID, current.ID, alias}
	enable := false
	update := func(ids []string) (*service.BulkUpdateAccountsResult, error) {
		return admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: ids, Schedulable: &enable})
	}
	got, err := update(selected)
	require.NoError(t, err)
	require.Equal(t, len(selected), got.Success)
	require.Equal(t, selected, got.SuccessIDs)
	require.Empty(t, got.FailedIDs)
	for i, result := range got.Results {
		require.Equal(t, service.BulkUpdateAccountResult{AccountID: selected[i], Success: true}, result)
	}
	assertSchedule := func(id string, expected bool) {
		t.Helper()
		var value bool
		require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT schedulable FROM accounts WHERE id=$1", id).Scan(&value))
		require.Equal(t, expected, value)
	}
	assertSchedule(current.ID, false)
	assertSchedule(archived.ID, true)
	var payload []byte
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT payload FROM scheduler_outbox WHERE event_type='account_bulk_changed' AND (payload->'account_ids') ? $1", current.ID).Scan(&payload))
	expected, err := json.Marshal(map[string]any{"account_ids": selected})
	require.NoError(t, err)
	require.JSONEq(t, string(expected), string(payload))

	enable = true
	_, err = update([]string{current.ID, "invalid-uuid"})
	require.ErrorContains(t, err, "invalid input syntax for type uuid")
	assertSchedule(current.ID, false)
	got, err = update([]string{missing})
	require.NoError(t, err)
	require.Equal(t, []string{missing}, got.SuccessIDs)
	var emptyTargetEvents int
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT count(*) FROM scheduler_outbox WHERE event_type='account_bulk_changed' AND payload=jsonb_build_object('account_ids',jsonb_build_array($1::text))", missing).Scan(&emptyTargetEvents))
	require.Zero(t, emptyTargetEvents)
	got, err = update([]string{alias})
	require.NoError(t, err)
	require.Equal(t, []string{alias}, got.SuccessIDs)
	assertSchedule(current.ID, true)
}

// Repeat the two failing upstream unit scenarios with real group and account UUIDs.
func TestEasyApiBulkAccountFilterAndGroupStorage(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newAccountRepositoryWithSQL(client, integrationDB, nil)
	groups := NewAdminGroupRepository(client, integrationDB)
	admin := service.NewAdminService(nil, groups, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	group, err := client.Group.Create().SetName("bulk filter fixture").SetPlatform(service.PlatformAnthropic).SetRateMultiplier(1).Save(ctx)
	require.NoError(t, err)
	first := mustCreateAccount(t, client, &service.Account{Name: "bulk filter first", Platform: service.PlatformAnthropic})
	second := mustCreateAccount(t, client, &service.Account{Name: "bulk filter second", Platform: service.PlatformAntigravity})
	cleanupAccountBulkEvents(t, first.ID, second.ID)
	require.NoError(t, repo.BindGroups(ctx, first.ID, []string{group.ID}))
	bind := []string{group.ID}
	result, err := admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: []string{second.ID}, GroupIDs: &bind})
	require.NoError(t, err)
	require.Equal(t, []string{second.ID}, result.SuccessIDs)
	var members int
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT count(*) FROM account_groups WHERE group_id=$1", group.ID).Scan(&members))
	require.Equal(t, 2, members)

	flag := false
	filters := &service.BulkUpdateAccountFilters{Platform: service.PlatformAntigravity, Group: group.ID, Search: "bulk filter"}
	result, err = admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{Filters: filters, Schedulable: &flag})
	require.NoError(t, err)
	require.Equal(t, []string{second.ID}, result.SuccessIDs)
	for _, row := range []struct {
		id      string
		enabled bool
	}{{first.ID, true}, {second.ID, false}} {
		actual, err := repo.GetByID(ctx, row.id)
		require.NoError(t, err)
		require.Equal(t, row.enabled, actual.Schedulable)
	}
	missing := "00000000-0000-4000-8000-000000000087"
	replace := func(ids []string, targets []string) (*service.BulkUpdateAccountsResult, error) {
		return admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: ids, GroupIDs: &targets})
	}
	// Group validation runs before writes. Each binding is then an independent transaction.
	_, err = replace([]string{first.ID}, []string{missing})
	require.ErrorIs(t, err, service.ErrGroupNotFound)
	got, err := replace([]string{first.ID, missing, first.ID}, []string{group.ID})
	require.NoError(t, err)
	require.Equal(t, []string{first.ID, first.ID}, got.SuccessIDs)
	require.Equal(t, []string{missing}, got.FailedIDs)
	require.NotEmpty(t, got.Results[1].Error)
	got, err = replace([]string{first.ID}, []string{group.ID, group.ID})
	require.NoError(t, err)
	require.Equal(t, []string{first.ID}, got.FailedIDs)
	var priority int
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT priority FROM account_groups WHERE account_id=$1 AND group_id=$2", first.ID, group.ID).Scan(&priority))
	require.Equal(t, 1, priority)
	countEvents := func() int {
		var n int
		require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT count(*) FROM scheduler_outbox WHERE event_type='account_groups_changed' AND account_id=$1", first.ID).Scan(&n))
		return n
	}
	events := countEvents()
	got, err = replace([]string{first.ID, missing}, []string{})
	require.NoError(t, err)
	require.Equal(t, []string{first.ID, missing}, got.SuccessIDs)
	require.Equal(t, events, countEvents())
	require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT count(*) FROM account_groups WHERE account_id=$1", first.ID).Scan(&members))
	require.Zero(t, members)

}

// Exercise scalar bulk updates before selecting their SQLite representation.
func TestEasyApiBulkAccountScalarStorage(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newAccountRepositoryWithSQL(client, integrationDB, nil)
	admin := service.NewAdminService(nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	a := mustCreateAccount(t, client, &service.Account{Name: "scalar ordinary"})
	b := mustCreateAccount(t, client, &service.Account{Name: "scalar protected", Extra: map[string]any{"anti_degrade": map[string]any{"enabled": true}}})
	cleanupAccountBulkEvents(t, a.ID, b.ID)
	ids := []string{a.ID, b.ID}
	negative, zero, load := -2, 0, 12
	result, err := admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{
		AccountIDs: ids, Concurrency: &negative, Priority: &negative, LoadFactor: &load, Status: "inactive",
	})
	require.NoError(t, err)
	require.Equal(t, ids, result.SuccessIDs)
	check := func(id string, concurrency int) {
		t.Helper()
		var gotConcurrency, priority, loadFactor int
		var status string
		var schedulable bool
		require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT concurrency,priority,load_factor,status,schedulable FROM accounts WHERE id=$1", id).Scan(&gotConcurrency, &priority, &loadFactor, &status, &schedulable))
		require.Equal(t, concurrency, gotConcurrency)
		require.Equal(t, negative, priority)
		require.Equal(t, load, loadFactor)
		require.Equal(t, "inactive", status)
		require.True(t, schedulable)
	}
	check(a.ID, negative)
	check(b.ID, 16)
	result, err = admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: ids, LoadFactor: &zero})
	require.NoError(t, err)
	require.Equal(t, ids, result.SuccessIDs)
	check(a.ID, negative)
	check(b.ID, 16)
	high := 10001
	_, err = admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: ids, Priority: &zero, LoadFactor: &high})
	require.ErrorContains(t, err, "load_factor must be <= 10000")
	check(a.ID, negative)
}

// Verify the decimal storage boundary and the guard on accounts managed by a rate-sync task.
func TestEasyApiBulkAccountRates(t *testing.T) {
	ctx := context.Background()
	client := integrationEntClient
	repo := newAccountRepositoryWithSQL(client, integrationDB, nil)
	admin := service.NewAdminService(nil, nil, repo, nil, nil, nil, nil, nil, nil, nil, nil, nil, client, nil, nil, nil, nil, nil, nil, nil, nil, nil)
	plain := mustCreateAccount(t, client, &service.Account{Name: "bulk rate sample"})
	synced := mustCreateAccount(t, client, &service.Account{Name: "bulk rate managed", Extra: map[string]any{service.UpstreamBillingRateSyncEnabledExtraKey: true}})
	cleanupAccountBulkEvents(t, plain.ID, synced.ID)
	set := func(ids []string, rate float64) error {
		_, err := admin.BulkUpdateAccounts(ctx, &service.BulkUpdateAccountsInput{AccountIDs: ids, RateMultiplier: &rate})
		return err
	}
	read := func() string {
		var text string
		require.NoError(t, integrationDB.QueryRowContext(ctx, "SELECT rate_multiplier::text FROM accounts WHERE id=$1", plain.ID).Scan(&text))
		return text
	}
	// Gin decodes the incoming JSON number to float64 before pq binds NUMERIC(10,4).
	for _, tc := range []struct{ input, expected string }{
		{"1.234549999999999999999", "1.2346"}, {"-1e-999", "0.0000"},
	} {
		var input struct {
			Rate float64 `json:"rate_multiplier"`
		}
		require.NoError(t, json.Unmarshal([]byte(`{"rate_multiplier":`+tc.input+`}`), &input))
		require.NoError(t, set([]string{plain.ID}, input.Rate))
		require.Equal(t, tc.expected, read())
	}
	for _, tc := range []struct {
		rate     float64
		expected string
	}{
		{0, "0.0000"}, {0.00005, "0.0001"}, {1.23454, "1.2345"}, {1.23455, "1.2346"}, {999999.99994, "999999.9999"},
	} {
		require.NoError(t, set([]string{plain.ID}, tc.rate))
		require.Equal(t, tc.expected, read())
	}
	require.Error(t, set([]string{plain.ID}, 999999.99995))
	require.Error(t, set([]string{plain.ID}, -1))
	err := set([]string{plain.ID, synced.ID, synced.ID}, 2)
	require.ErrorIs(t, err, service.ErrUpstreamBillingRateSyncBulkConflict)
	require.Contains(t, err.Error(), "count:1")
	require.Equal(t, "999999.9999", read())
}

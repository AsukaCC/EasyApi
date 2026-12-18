package repository

import (
	"context"
	"database/sql"
	"os"
	"testing"

	"entgo.io/ent/dialect"
	entsql "entgo.io/ent/dialect/sql"
	dbent "github.com/AsukaCC/EasySub2api/ent"
	"github.com/AsukaCC/EasySub2api/internal/service"
	"github.com/lib/pq"
	"github.com/stretchr/testify/require"
)

// Run through smoke-legacy-users.py against its disposable PG database.
func TestEasyApiUserPurgeContract(t *testing.T) {
	db, err := sql.Open("postgres", os.Getenv("EASYAPI_CONTRACT_DSN"))
	require.NoError(t, err)
	client := dbent.NewClient(dbent.Driver(entsql.OpenDB(dialect.Postgres, db)))
	t.Cleanup(func() { _ = client.Close() })
	repo := NewUserRepository(client, db).(service.UserDeletionRepository)
	ctx := context.Background()
	insertUser := func(email string) string {
		var id string
		err := db.QueryRow("INSERT INTO users(email,password_hash,recharge_balance) VALUES($1,'fixture',4) RETURNING id", email).Scan(&id)
		require.NoError(t, err)
		return id
	}
	exec := func(query string, args ...any) {
		_, err := db.Exec(query, args...)
		require.NoError(t, err)
	}
	count := func(query, owner string, expected int) {
		var n int
		require.NoError(t, db.QueryRow(query, owner).Scan(&n))
		require.Equal(t, expected, n)
	}
	target := insertUser("purge@example.test")
	other := insertUser("retain@example.test")
	var account, group string
	require.NoError(t, db.QueryRow("INSERT INTO accounts(name,platform,type) VALUES('fixture','anthropic','apikey') RETURNING id").Scan(&account))
	require.NoError(t, db.QueryRow("INSERT INTO groups(name,subscription_type) VALUES('purge-plan','subscription') RETURNING id").Scan(&group))
	orders := make(map[string]string)
	for _, id := range []string{target, other} {
		var order string
		require.NoError(t, db.QueryRow("INSERT INTO payment_orders(user_id,out_trade_no,order_type,status,amount,pay_amount,expires_at) VALUES($1,gen_random_uuid()::text,'subscription','CANCELLED',4.12,4.12,now()) RETURNING id", id).Scan(&order))
		orders[id] = order
		exec("INSERT INTO payment_audit_logs(order_id,action,operator) VALUES($1,'ORDER_CANCELLED','admin'),($1,'ORDER_ARCHIVED','admin')", order)
		exec("INSERT INTO payment_refunds(order_id,user_id,requested_by,source,status,idempotency_key,provider_request_id,requested_principal_amount) VALUES($1,$2,$3,'ADMIN','FAILED','fixture',gen_random_uuid()::text,1.23)", order, id, target)
		var keyID string
		require.NoError(t, db.QueryRow("INSERT INTO api_keys(user_id,name,key) VALUES($1,'fixture',gen_random_uuid()::text) RETURNING id", id).Scan(&keyID))
		exec("INSERT INTO usage_logs(user_id,api_key_id,account_id,model,actual_cost) VALUES($1,$2,$3,'fixture',1.25)", id, keyID, account)
		exec("INSERT INTO user_subscriptions(user_id,group_id,starts_at,expires_at) VALUES($1,$2,now(),now()+interval '1 day')", id, group)
		exec("INSERT INTO orphan_allowed_groups_audit(user_id,group_id) VALUES($1,gen_random_uuid())", id)
	}
	verify := func(owner string, n int) {
		order := orders[owner]
		count("SELECT count(*) FROM payment_orders WHERE id=$1 AND amount=4.12 AND status='CANCELLED'", order, n)
		count("SELECT count(*) FROM payment_audit_logs WHERE order_id=$1 AND action IN ('ORDER_CANCELLED','ORDER_ARCHIVED') AND operator='admin'", order, 2*n)
		var refunds int
		require.NoError(t, db.QueryRow("SELECT count(*) FROM payment_refunds WHERE order_id=$1 AND user_id=$2 AND requested_by=$3 AND requested_principal_amount=1.23", order, owner, target).Scan(&refunds))
		require.Equal(t, n, refunds)
		count("SELECT count(*) FROM users WHERE id=$1", owner, n)
		count("SELECT count(*) FROM api_keys WHERE user_id=$1", owner, n)
		count("SELECT count(*) FROM usage_logs WHERE user_id=$1 AND actual_cost=1.25", owner, n)
		count("SELECT count(*) FROM user_subscriptions WHERE user_id=$1", owner, n)
		count("SELECT count(*) FROM user_level_rule_assignments WHERE user_id=$1", owner, n)
		count("SELECT count(*) FROM orphan_allowed_groups_audit WHERE user_id=$1", owner, n)
	}
	exec("CREATE TABLE easyapi_purge_blocker(owner uuid REFERENCES users(id))")
	exec("INSERT INTO easyapi_purge_blocker VALUES($1)", target)
	_, err = repo.PermanentlyDeleteUser(ctx, target)
	var constraint *pq.Error
	require.ErrorAs(t, err, &constraint)
	require.Equal(t, "23503", string(constraint.Code))
	verify(target, 1)
	exec("DROP TABLE easyapi_purge_blocker")
	result, err := repo.PermanentlyDeleteUser(ctx, target)
	require.NoError(t, err)
	require.Equal(t, []string{target}, result.UserIDs)
	require.Len(t, result.APIKeys, 1)
	verify(target, 0)
	verify(other, 1)
	_, err = repo.PermanentlyDeleteUser(ctx, target)
	require.ErrorIs(t, err, service.ErrUserNotFound)
}

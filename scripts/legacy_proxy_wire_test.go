// Loaded into the pinned upstream admin test package through go test -overlay.
package admin

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"sync"
	"testing"
	"time"

	"github.com/AsukaCC/EasySub2api/internal/service"
	"github.com/gin-gonic/gin"
	"github.com/stretchr/testify/require"
)

// The original test stub records creates but does not persist them for later GETs.
type wireProxyStore struct{ *stubAdminService }

func (s *wireProxyStore) CreateProxy(_ context.Context, p *service.CreateProxyInput) (*service.Proxy, error) {
	out := service.Proxy{
		ID:   fmt.Sprintf("00000000-0000-4000-8000-%012d", len(s.proxies)+1),
		Name: p.Name, Host: p.Host, Port: p.Port, Protocol: p.Protocol, Username: p.Username, Password: p.Password,
		ExpiresAt: p.ExpiresAt, FallbackMode: p.FallbackMode, BackupProxyID: p.BackupProxyID, ExpiryWarnDays: p.ExpiryWarnDays,
		Status: service.StatusActive,
	}
	s.proxies = append(s.proxies, out)
	return &out, nil
}

func TestEasyApiProxyWire(t *testing.T) {
	const url = "/api/v1/admin/proxies/data"
	data, err := io.ReadAll(io.LimitReader(os.Stdin, (8<<20)+1))
	if err != nil || len(data) > 8<<20 || !json.Valid(data) {
		t.Fatal("invalid test bundle")
	}
	gin.SetMode(gin.TestMode)
	store := &wireProxyStore{&stubAdminService{}}
	h := NewProxyHandler(store)
	router := gin.New()
	router.POST(url, h.ImportData)
	router.GET(url, h.ExportData)
	body, err := json.Marshal(map[string]json.RawMessage{"data": data})
	if err != nil {
		t.Fatal("invalid import wrapper")
	}
	req := httptest.NewRequest(http.MethodPost, url, bytes.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	res := httptest.NewRecorder()
	router.ServeHTTP(res, req)
	var report proxyImportResponse
	if res.Code != 200 || json.Unmarshal(res.Body.Bytes(), &report) != nil || report.Code != 0 ||
		report.Data.ProxyCreated != 2 || report.Data.ProxyFailed != 0 || len(report.Data.Errors) != 0 {
		t.Fatal("legacy handler rejected the two-proxy backup")
	}
	if len(store.proxies) != 2 || store.proxies[1].BackupProxyID == nil || *store.proxies[1].BackupProxyID != store.proxies[0].ID {
		t.Fatal("legacy importer did not resolve the named backup")
	}
	res = httptest.NewRecorder()
	router.ServeHTTP(res, httptest.NewRequest(http.MethodGet, url+"?sort_by=name&sort_order=asc", nil))
	var exported struct {
		Code int
		Data json.RawMessage
	}
	if res.Code != 200 || json.Unmarshal(res.Body.Bytes(), &exported) != nil || exported.Code != 0 || !json.Valid(exported.Data) {
		t.Fatal("legacy export failed")
	}
	// Generate a separate account-management file using the original account exporter.
	accountRouter, accountStore := setupAccountDataRouter()
	primaryID := store.proxies[1].ID
	accountStore.proxies = store.proxies
	accountStore.accounts = []service.Account{{
		ID: "00000000-0000-4000-8001-000000000001", Name: "Legacy attached account",
		Platform: "openai", Type: "apikey", Credentials: map[string]any{"api_key": rand.Text()},
		ProxyID: &primaryID, Concurrency: 3, Priority: 50, Status: service.StatusActive,
	}}
	if os.Getenv("EASYAPI_TIER_WIRE") == "1" {
		parentID := "00000000-0000-4000-8001-000000000002"
		accountStore.accounts = append(accountStore.accounts, service.Account{
			ID: parentID, Name: "Synthetic tier parent", Platform: "openai", Type: "oauth",
			Credentials: map[string]any{"access_token": rand.Text(), "plan_type": " Team / Plus "},
			SubscriptionTier: "team_plus", Extra: map[string]any{"subscription_tier": "fallback-tier"},
			Status: service.StatusActive,
		}, service.Account{
			ID: "00000000-0000-4000-8001-000000000003", Name: "Synthetic Spark shadow",
			Platform: "openai", Type: "oauth", ParentAccountID: &parentID, QuotaDimension: "spark",
			SubscriptionTier: "prior-tier", Status: service.StatusActive,
		})
	}
	accountRes := httptest.NewRecorder()
	accountRouter.ServeHTTP(accountRes, httptest.NewRequest(http.MethodGet, "/api/v1/admin/accounts/data", nil))
	var accounts struct {
		Code int
		Data json.RawMessage
	}
	if accountRes.Code != 200 || json.Unmarshal(accountRes.Body.Bytes(), &accounts) != nil || accounts.Code != 0 || !json.Valid(accounts.Data) {
		t.Fatal("legacy account export failed")
	}
	// The caller retains the file in memory. Never print the backup to test logs.
	pipe := os.NewFile(3, "proxy backup pipe")
	if pipe == nil {
		t.Fatal("missing browser pipe")
	}
	defer pipe.Close()
	if err = json.NewEncoder(pipe).Encode(map[string]json.RawMessage{"proxyFile": exported.Data, "accountFile": accounts.Data}); err != nil {
		t.Fatal("cannot return legacy backup")
	}
}

// The fixed Gin handler calls ShouldBindJSON even for clients that omit the media type.
func TestEasyApiBatchDeleteJSON(t *testing.T) {
	gin.SetMode(gin.TestMode)
	router := gin.New()
	router.POST("/batch-delete", NewProxyHandler(&stubAdminService{}).BatchDelete)
	for _, fixture := range []struct{ contentType, field string }{
		{"", "IDs"}, {"text/plain", "iDS"}, {"application/json", "Ids"},
	} {
		body := fmt.Sprintf(`{"unknown":{"flag":"ignored"},"%s":["00000000-0000-4000-8000-000000000000"]}`, fixture.field)
		req := httptest.NewRequest(http.MethodPost, "/batch-delete", bytes.NewBufferString(body))
		if fixture.contentType != "" {
			req.Header.Set("Content-Type", fixture.contentType)
		}
		res := httptest.NewRecorder()
		router.ServeHTTP(res, req)
		var response struct {
			Data service.ProxyBatchDeleteResult `json:"data"`
		}
		if res.Code != http.StatusOK || json.Unmarshal(res.Body.Bytes(), &response) != nil ||
			len(response.Data.DeletedIDs) != 1 || response.Data.DeletedIDs[0] != "00000000-0000-4000-8000-000000000000" {
			t.Fatal("batch-delete JSON binding mismatch")
		}
	}
}

func TestEasyApiProxyCreateReceipt(t *testing.T) {
	gin.SetMode(gin.TestMode)
	repo := newMemoryIdempotencyRepoStub()
	service.SetDefaultIdempotencyCoordinator(service.NewIdempotencyCoordinator(repo, service.DefaultIdempotencyConfig()))
	t.Cleanup(func() { service.SetDefaultIdempotencyCoordinator(nil) })
	const path = "/api/v1/admin/proxies"
	store := &wireProxyStore{&stubAdminService{}}
	router := gin.New()
	router.POST(path, NewProxyHandler(store).Create)
	secret := rand.Text()
	body := map[string]any{"NAME": " first ", "Protocol": "http", "host": "127.0.0.1", "port": 1, "username": nil, "password": secret}
	key := rand.Text()
	send := func(fields map[string]any) (int, http.Header, map[string]any) {
		wire, err := json.Marshal(fields)
		if err != nil {
			t.Fatal("invalid test body")
		}
		req := httptest.NewRequest(http.MethodPost, path, bytes.NewReader(wire))
		req.Header.Set("Idempotency-Key", key)
		res := httptest.NewRecorder()
		router.ServeHTTP(res, req)
		var out map[string]any
		if json.Unmarshal(res.Body.Bytes(), &out) != nil {
			t.Fatal("invalid response")
		}
		return res.Code, res.Header(), out
	}
	code, header, fresh := send(body)
	if code != 200 || header.Get("X-Idempotency-Replayed") != "" {
		t.Fatal("first request failed")
	}
	row := fresh["data"].(map[string]any)
	if row["name"] != "first" || row["password"] != secret {
		t.Fatal("unexpected initial DTO")
	}
	code, header, replay := send(body)
	if code != 200 || header.Get("X-Idempotency-Replayed") != "true" {
		t.Fatal("replay failed")
	}
	row2 := replay["data"].(map[string]any)
	if row2["id"] != row["id"] || row2["password"] != "***" {
		t.Fatal("unexpected replay DTO")
	}
	body["NAME"] = "first" // Whitespace is significant in the bound request fingerprint.
	code, _, conflict := send(body)
	if code != 409 || conflict["reason"] != "IDEMPOTENCY_KEY_CONFLICT" || len(store.proxies) != 1 {
		t.Fatal("conflict contract differs")
	}
}

func TestEasyApiBatchCreateJSON(t *testing.T) {
	gin.SetMode(gin.TestMode)
	store := &wireProxyStore{&stubAdminService{}}
	router := gin.New()
	router.POST("/batch", NewProxyHandler(store).BatchCreate)
	for _, item := range []struct {
		body   string
		status int
	}{
		{`{"proxies":[]}`, 400},
		{`{"proxies":[{"protocol":"http","host":"ok","port":1},{"port":"80"}]}`, 400},
		{`{"PROXIES":[{"Host":" odd ","port":null,"PROTOCOL":" something ","name":false}]}`, 200},
	} {
		req := httptest.NewRequest(http.MethodPost, "/batch", bytes.NewBufferString(item.body))
		res := httptest.NewRecorder()
		router.ServeHTTP(res, req)
		if res.Code != item.status {
			t.Fatal("unexpected batch response", res.Code)
		}
	}
	if len(store.proxies) != 1 {
		t.Fatal("batch decoding wrote an unexpected number of endpoints")
	}
	p := store.proxies[0]
	if p.Name != "default" || p.Host != "odd" || p.Protocol != "something" || p.Port != 0 {
		t.Fatal("batch fields changed")
	}
}

type manualWireStore struct{ *stubAdminService }

func (s *manualWireStore) TestProxy(_ context.Context, id string) (*service.ProxyTestResult, error) {
	switch id {
	case "00000000-0000-4000-8000-000000000001":
		return &service.ProxyTestResult{Success: true, Message: "ok", Timezone: "Etc/UTC"}, nil
	case "00000000-0000-4000-8000-000000000002":
		return &service.ProxyTestResult{Success: false, Message: "offline"}, nil
	default:
		return nil, service.ErrProxyNotFound
	}
}

func TestEasyApiManualProxyJSON(t *testing.T) {
	gin.SetMode(gin.TestMode)
	router := gin.New()
	router.POST("/proxies/:id/test", NewProxyHandler(&manualWireStore{&stubAdminService{}}).Test)
	for _, item := range []struct {
		id     string
		status int
		data   string
	}{
		{"00000000000040008000000000000001", 200, `{"success":true,"message":"ok","timezone":"Etc/UTC"}`},
		{"00000000-0000-4000-8000-000000000002", 200, `{"success":false,"message":"offline"}`},
		{"00000000-0000-4000-8000-000000000003", 404, ""},
		{"missing", 400, ""},
	} {
		req := httptest.NewRequest("POST", "/proxies/"+item.id+"/test", bytes.NewBufferString("ignored body"))
		res := httptest.NewRecorder()
		router.ServeHTTP(res, req)
		require.Equal(t, item.status, res.Code)
		var body struct {
			Data   json.RawMessage
			Reason string
		}
		require.NoError(t, json.Unmarshal(res.Body.Bytes(), &body))
		if item.status == 404 {
			require.Equal(t, "PROXY_NOT_FOUND", body.Reason)
		}
		if item.data != "" {
			require.JSONEq(t, item.data, string(body.Data))
		}
	}
}

func TestEasyApiFileImportProbeCalls(t *testing.T) {
	gin.SetMode(gin.TestMode)
	for _, kind := range []string{"proxies", "accounts"} {
		t.Run(kind, func(t *testing.T) {
			store := &wireProxyStore{&stubAdminService{}}
			router := gin.New()
			url := "/api/v1/admin/" + kind + "/data"
			if kind == "proxies" {
				router.POST(url, NewProxyHandler(store).ImportData)
			} else {
				handler := &AccountHandler{adminService: store}
				router.POST(url, handler.ImportData)
			}
			body := `{"data":{"accounts":[],"proxies":[
                {"name":"a","host":"example.invalid","protocol":"http","port":1},
                {"name":"b","host":"example.invalid","protocol":"http","port":2},
                {"host":"example.invalid","protocol":"http","port":2},
                {"host":"example.invalid","protocol":"http","port":1},
                {"host":"example.invalid","protocol":"http","port":2},
                {"host":"example.invalid","protocol":"http","port":0}]}}`
			req := httptest.NewRequest(http.MethodPost, url, bytes.NewBufferString(body))
			res := httptest.NewRecorder()
			router.ServeHTTP(res, req)
			require.Equal(t, 200, res.Code)
			var result proxyImportResponse
			require.NoError(t, json.Unmarshal(res.Body.Bytes(), &result))
			require.Equal(t, 2, result.Data.ProxyCreated)
			require.Equal(t, 3, result.Data.ProxyReused)
			require.Equal(t, 1, result.Data.ProxyFailed)
			tested := func() []string {
				store.mu.Lock()
				defer store.mu.Unlock()
				return append([]string{}, store.testedProxyIDs...)
			}
			// CreateProxy calls the real prober in the service. These are the extra
			// TestProxy calls made by the actual Gin handlers on reused records.
			if kind == "proxies" {
				require.Eventually(t, func() bool { return len(tested()) == 3 }, time.Second, time.Millisecond)
				require.Equal(t, []string{store.proxies[1].ID, store.proxies[0].ID, store.proxies[1].ID}, tested())
			} else {
				require.Never(t, func() bool { return len(tested()) > 0 }, 100*time.Millisecond, time.Millisecond)
			}
		})
	}
}

type wireFallbackStore struct {
	*stubAdminService
	origin bool
}

func (s *wireFallbackStore) RevertAccountProxyFallback(_ context.Context, id string) error {
	if id != "00000000-0000-4000-8000-000000000001" || !s.origin {
		return service.ErrAccountNotInFallback
	}
	s.origin = false
	return nil
}

func TestEasyApiRevertProxyJSON(t *testing.T) {
	gin.SetMode(gin.TestMode)
	store := &wireFallbackStore{stubAdminService: &stubAdminService{}, origin: true}
	handler := &AccountHandler{adminService: store}
	r := gin.New()
	r.POST("/accounts/:id/revert-proxy-fallback", handler.RevertProxyFallback)
	for _, tc := range []struct {
		id      string
		status  int
		message string
	}{
		{"invalid", 400, "Invalid account ID"},
		{"00000000000040008000000000000001", 200, "reverted"},
		{"00000000-0000-4000-8000-000000000001", 400, "account is not in proxy fallback state"},
	} {
		w := httptest.NewRecorder()
		req := httptest.NewRequest(http.MethodPost, "/accounts/"+tc.id+"/revert-proxy-fallback", bytes.NewBufferString("broken JSON"))
		req.Header.Set("Content-Type", "application/json")
		r.ServeHTTP(w, req)
		require.Equal(t, tc.status, w.Code)
		var reply struct {
			Message string
			Reason  string
			Data    struct{ Message string }
		}
		require.NoError(t, json.Unmarshal(w.Body.Bytes(), &reply))
		if tc.status == 200 {
			require.Equal(t, tc.message, reply.Data.Message)
		} else {
			require.Equal(t, tc.message, reply.Message)
			if tc.id != "invalid" {
				require.Equal(t, "ACCOUNT_NOT_IN_FALLBACK", reply.Reason)
			}
		}
	}
}

type easyApiScheduleStub struct {
	*stubAdminService
	calls int
}

func (s *easyApiScheduleStub) SetAccountSchedulable(_ context.Context, id string, enabled bool) (*service.Account, error) {
	s.calls++
	return &service.Account{ID: id, Name: "Imported", Platform: "openai", Type: "apikey", Schedulable: enabled}, nil
}

func TestEasyApiOriginalScheduleToggle(t *testing.T) {
	gin.SetMode(gin.TestMode)
	stub := &easyApiScheduleStub{stubAdminService: &stubAdminService{}}
	r := gin.New()
	r.POST("/:id/schedulable", (&AccountHandler{adminService: stub}).SetSchedulable)
	for _, tc := range []struct {
		name, body string
		code       int
		enabled    bool
	}{
		{"set", `{"schedulable":true}`, 200, true}, {"clear", `{"schedulable":false}`, 200, false},
		{"missing", `{}`, 200, false}, {"null field", `{"schedulable":null}`, 200, false}, {"null object", `null`, 200, false},
		{"case insensitive", `{"Schedulable":true}`, 200, true}, {"duplicate", `{"schedulable":false,"schedulable":true}`, 200, true},
		{"duplicate null", `{"schedulable":true,"schedulable":null}`, 200, true},
		{"trailing", `{"SCHEDULABLE":true} trailing`, 200, true}, {"array", `[]`, 400, false},
		{"string", `{"schedulable":"true"}`, 400, false}, {"missing body", "", 400, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			count := stub.calls
			w := httptest.NewRecorder()
			req := httptest.NewRequest("POST", "/00000000000040008000000000000001/schedulable", bytes.NewBufferString(tc.body))
			r.ServeHTTP(w, req)
			require.Equal(t, tc.code, w.Code)
			if tc.code != 200 {
				require.Equal(t, count, stub.calls)
				return
			}
			var resp struct {
				Data struct {
					ID                 string
					Schedulable        bool
					CurrentConcurrency *int `json:"current_concurrency"`
				}
			}
			require.NoError(t, json.Unmarshal(w.Body.Bytes(), &resp))
			require.Equal(t, "00000000-0000-4000-8000-000000000001", resp.Data.ID)
			require.Equal(t, tc.enabled, resp.Data.Schedulable)
			require.NotNil(t, resp.Data.CurrentConcurrency)
		})
	}
}

type recoveryAccountStore struct {
	service.AccountRepository
	account *service.Account
	clears  []string
}

func (r *recoveryAccountStore) GetByID(_ context.Context, id string) (*service.Account, error) {
	if id != r.account.ID {
		return nil, service.ErrAccountNotFound
	}
	return r.account, nil
}
func (r *recoveryAccountStore) ClearRateLimit(_ context.Context, id string) error {
	r.clears = append(r.clears, "rate")
	r.account.RateLimitResetAt = nil
	r.account.RateLimitedAt = nil
	r.account.OverloadUntil = nil
	return nil
}
func (r *recoveryAccountStore) ClearModelRateLimits(_ context.Context, id string) error {
	if id != r.account.ID {
		return service.ErrAccountNotFound
	}
	r.clears = append(r.clears, "models")
	delete(r.account.Extra, "model_rate_limits")
	return nil
}
func (r *recoveryAccountStore) ClearTempUnschedulable(_ context.Context, id string) error {
	r.clears = append(r.clears, "temp")
	r.account.TempUnschedulableUntil = nil
	r.account.TempUnschedulableReason = ""
	return nil
}
func (r *recoveryAccountStore) ClearError(_ context.Context, id string) error {
	r.clears = append(r.clears, "error")
	r.account.Status = "active"
	r.account.ErrorMessage = ""
	return nil
}

type recoveryAccountAdmin struct {
	*stubAdminService
	store *recoveryAccountStore
}

func (a *recoveryAccountAdmin) GetAccount(ctx context.Context, id string) (*service.Account, error) {
	return a.store.GetByID(ctx, id)
}
func TestEasyApiTempRecovery(t *testing.T) {
	gin.SetMode(gin.TestMode)
	id := "00000000-0000-4000-8000-000000000001"
	account := &service.Account{ID: id, Platform: "anthropic", Type: "apikey", Status: "active", Schedulable: false}
	store := &recoveryAccountStore{account: account}
	handler := &AccountHandler{adminService: &recoveryAccountAdmin{&stubAdminService{}, store}, rateLimitService: service.NewRateLimitService(store, nil, nil)}
	engine := gin.New()
	engine.GET("/:id/temp", handler.GetTempUnschedulable)
	engine.DELETE("/:id/temp", handler.ClearTempUnschedulable)
	engine.POST("/:id/recover", handler.RecoverState)
	engine.POST("/:id/rate", handler.ClearRateLimit)
	invoke := func(method, path string, code int) map[string]any {
		w := httptest.NewRecorder()
		engine.ServeHTTP(w, httptest.NewRequest(method, path, nil))
		require.Equal(t, code, w.Code)
		var resp struct{ Data map[string]any }
		require.NoError(t, json.Unmarshal(w.Body.Bytes(), &resp))
		return resp.Data
	}
	now := time.Now()
	past := now.Add(-time.Hour)
	future := now.Add(time.Hour)
	for _, tc := range []struct {
		name, reason string
		dbTime       *time.Time
		active       bool
		msg          string
	}{
		{"no deadline", "", nil, false, ""}, {"expired", "reason", &past, false, ""},
		{"empty", "", &future, true, ""}, {"plain", "synthetic reason", &future, true, "synthetic reason"},
		{"json", `{"status_code":429,"error_message":"fixture"}`, &future, true, "fixture"},
		{"json-expired", `{"until_unix":1,"error_message":"fixture"}`, &future, false, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			account.TempUnschedulableUntil = tc.dbTime
			account.TempUnschedulableReason = tc.reason
			got := invoke("GET", "/"+id+"/temp", 200)
			require.Equal(t, tc.active, got["active"])
			if tc.active {
				state := got["state"].(map[string]any)
				require.Equal(t, tc.msg, state["error_message"])
				require.Equal(t, float64(future.Unix()), state["until_unix"])
				require.Contains(t, state, "rule_index")
			} else {
				require.NotContains(t, got, "state")
			}
		})
	}
	invoke("GET", "/invalid/temp", 400)
	invoke("GET", "/00000000-0000-4000-8000-000000000002/temp", 404)
	account.TempUnschedulableUntil = &future
	account.Status = "error"
	account.Extra = map[string]any{"model_rate_limits": map[string]any{"fixture": true}}
	got := invoke("POST", "/"+id+"/recover", 200)
	require.Equal(t, false, got["schedulable"])
	require.Equal(t, "active", got["status"])
	require.Equal(t, []string{"error", "rate", "models", "temp"}, store.clears)
	store.clears = nil
	invoke("POST", "/"+id+"/recover", 200)
	require.Empty(t, store.clears)
	invoke("DELETE", "/"+id+"/temp", 200)
	require.Equal(t, []string{"temp", "models"}, store.clears)
	account.Status = "error"
	require.Equal(t, "error", invoke("POST", "/"+id+"/rate", 200)["status"])
	invoke("DELETE", "/00000000-0000-4000-8000-000000000002/temp", 200)
}

type resetBatchStub struct {
	*stubAdminService
	mu  sync.Mutex
	ids []string
}

func (s *resetBatchStub) ClearAccountError(_ context.Context, id string) (*service.Account, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.ids = append(s.ids, id)
	if id != "known" {
		return nil, service.ErrAccountNotFound
	}
	return &service.Account{ID: id, Type: "apikey"}, nil
}

func TestEasyApiOriginalBatchAccountReset(t *testing.T) {
	gin.SetMode(gin.TestMode)
	for _, tc := range []struct {
		name, body string
		http       int
		ids        []string
		success    int
	}{
		{"empty", "", 400, nil, 0}, {"null", "null", 400, nil, 0}, {"missing", "{}", 400, nil, 0}, {"empty array", `{"account_ids":[]}`, 400, nil, 0},
		{"wrong type", `{"account_ids":"known"}`, 400, nil, 0}, {"wrong element", `{"account_ids":["known",3]}`, 400, nil, 0},
		{"duplicate", `{"ACCOUNT_IDS":["known","known"]} trailing`, 200, []string{"known", "known"}, 2},
		{"partial", `{"account_ids":["known","missing",null]}`, 200, []string{"known", "missing", ""}, 1},
		{"replace list", `{"account_ids":["missing"],"account_ids":["known"]}`, 200, []string{"known"}, 1},
		{"clear list", `{"account_ids":["known"],"account_ids":null}`, 400, nil, 0},
		{"null preserves reused element", `{"account_ids":["known"],"account_ids":[null]}`, 200, []string{"known"}, 1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			stub := &resetBatchStub{stubAdminService: &stubAdminService{}}
			engine := gin.New()
			handler := &AccountHandler{adminService: stub}
			engine.POST("/reset", handler.BatchClearError)
			req := httptest.NewRequest("POST", "/reset", bytes.NewBufferString(tc.body))
			req.Header.Set("Content-Type", "text/plain")
			w := httptest.NewRecorder()
			engine.ServeHTTP(w, req)
			require.Equal(t, tc.http, w.Code)
			require.ElementsMatch(t, tc.ids, stub.ids)
			if tc.http == 200 {
				var response struct{ Data map[string]any }
				require.NoError(t, json.Unmarshal(w.Body.Bytes(), &response))
				require.Equal(t, float64(len(tc.ids)), response.Data["total"])
				require.Equal(t, float64(tc.success), response.Data["success"])
				require.Equal(t, float64(len(tc.ids)-tc.success), response.Data["failed"])
				require.Contains(t, response.Data, "errors")
				if len(tc.ids) == tc.success {
					require.Nil(t, response.Data["errors"])
				} else {
					var failed []string
					for _, v := range response.Data["errors"].([]any) {
						err := v.(map[string]any)
						require.Equal(t, service.ErrAccountNotFound.Error(), err["error"])
						failed = append(failed, err["account_id"].(string))
					}
					require.ElementsMatch(t, []string{"missing", ""}, failed)
				}
			}
		})
	}
}

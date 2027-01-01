package api

import (
	"bytes"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func TestTenantAuthorizationIsolation(t *testing.T) {
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open failed: %v", err)
	}
	ledger := billing.NewLedger()
	recA, keyA, err := ledger.IssueKey("tenant-a", billing.Quota{MaxExecutions: 10, MaxCPUMicros: 1000})
	if err != nil {
		t.Fatalf("issue tenant-a key: %v", err)
	}
	recB, _, err := ledger.IssueKey("tenant-b", billing.Quota{MaxExecutions: 10, MaxCPUMicros: 1000})
	if err != nil {
		t.Fatalf("issue tenant-b key: %v", err)
	}

	h := NewServer(Config{
		Store:    st,
		Ledger:   ledger,
		APIToken: "admin-secret",
	}).Handler()

	doReq := func(method, path, token, body string) *httptest.ResponseRecorder {
		req := httptest.NewRequest(method, path, bytes.NewBufferString(body))
		if token != "" {
			req.Header.Set("Authorization", "Bearer "+token)
		}
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		return rec
	}

	// 1. Missing and invalid credentials -> 401.
	if got := doReq(http.MethodGet, "/v1/usage/tenant-a", "", "").Code; got != http.StatusUnauthorized {
		t.Fatalf("missing token expected 401, got %d", got)
	}
	if got := doReq(http.MethodGet, "/v1/usage/tenant-a", "bad-token", "").Code; got != http.StatusUnauthorized {
		t.Fatalf("invalid token expected 401, got %d", got)
	}

	// 2. Tenant A cannot issue new API keys (admin-only) -> 403.
	if got := doReq(http.MethodPost, "/v1/keys", keyA, `{"tenant_id":"tenant-a"}`).Code; got != http.StatusForbidden {
		t.Fatalf("tenant issuing key expected 403, got %d", got)
	}

	// 3. Tenant A cannot read Tenant B usage -> 403.
	if got := doReq(http.MethodGet, "/v1/usage/tenant-b", keyA, "").Code; got != http.StatusForbidden {
		t.Fatalf("cross-tenant usage read expected 403, got %d", got)
	}

	// 4. Tenant A cannot record usage for Tenant B -> 403.
	if got := doReq(http.MethodPost, "/v1/usage/tenant-b/record", keyA, `{"executions":1}`).Code; got != http.StatusForbidden {
		t.Fatalf("cross-tenant usage record expected 403, got %d", got)
	}

	// 5. Tenant A cannot revoke Tenant B key -> 403.
	if got := doReq(http.MethodPost, "/v1/keys/"+recB.ID+"/revoke", keyA, "").Code; got != http.StatusForbidden {
		t.Fatalf("cross-tenant revoke expected 403, got %d", got)
	}

	// 6. Tenant A CAN read and record its own usage -> 200.
	if got := doReq(http.MethodPost, "/v1/usage/tenant-a/record", keyA, `{"executions":1,"cpu_micros":50}`).Code; got != http.StatusOK {
		t.Fatalf("own usage record expected 200, got %d", got)
	}
	if got := doReq(http.MethodGet, "/v1/usage/tenant-a", keyA, "").Code; got != http.StatusOK {
		t.Fatalf("own usage read expected 200, got %d", got)
	}

	// 7. Tenant A CAN revoke its own key -> 200, and subsequent calls fail closed -> 401.
	if got := doReq(http.MethodPost, "/v1/keys/"+recA.ID+"/revoke", keyA, "").Code; got != http.StatusOK {
		t.Fatalf("own key revoke expected 200, got %d", got)
	}
	if got := doReq(http.MethodGet, "/v1/usage/tenant-a", keyA, "").Code; got != http.StatusUnauthorized {
		t.Fatalf("revoked key expected 401, got %d", got)
	}

	// 8. Admin CAN access Tenant B usage and revoke Tenant B key -> 200.
	if got := doReq(http.MethodGet, "/v1/usage/tenant-b", "admin-secret", "").Code; got != http.StatusOK {
		t.Fatalf("admin usage read expected 200, got %d", got)
	}
	if got := doReq(http.MethodPost, "/v1/keys/"+recB.ID+"/revoke", "admin-secret", "").Code; got != http.StatusOK {
		t.Fatalf("admin revoke expected 200, got %d", got)
	}
}

package api

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/auth"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func TestTenantIsolationAndAuthorization(t *testing.T) {
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open failed: %v", err)
	}
	ledger := billing.NewLedger()
	srv := NewServer(Config{
		Store:  st,
		Ledger: ledger,
	})

	_, secretA, err := ledger.IssueKey("tenant-a", billing.Quota{MaxExecutions: 10, MaxCPUMicros: 10000})
	if err != nil {
		t.Fatalf("issue key A: %v", err)
	}
	recB, _, err := ledger.IssueKey("tenant-b", billing.Quota{MaxExecutions: 10, MaxCPUMicros: 10000})
	if err != nil {
		t.Fatalf("issue key B: %v", err)
	}

	verifier := func(plaintext string) (string, string, bool) {
		rec, err := ledger.Authenticate(plaintext)
		if err != nil {
			return "", "", false
		}
		return rec.TenantID, rec.ID, true
	}

	handler := auth.TenantAuth("admin-secret", verifier, srv.Handler())

	// 1. Unauthenticated request -> 401
	req := httptest.NewRequest(http.MethodGet, "/v1/usage/tenant-a", nil)
	rec := httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 unauthenticated, got %d", rec.Code)
	}

	// 2. Tenant A accessing own usage -> 200
	req = httptest.NewRequest(http.MethodGet, "/v1/usage/tenant-a", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200 for own tenant, got %d: %s", rec.Code, rec.Body.String())
	}

	// 3. Tenant A accessing Tenant B usage -> 403
	req = httptest.NewRequest(http.MethodGet, "/v1/usage/tenant-b", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("expected 403 cross-tenant usage, got %d", rec.Code)
	}

	// 4. Tenant A issuing key for Tenant B -> 403
	req = httptest.NewRequest(http.MethodPost, "/v1/keys", strings.NewReader(`{"tenant_id":"tenant-b","quota":{"max_executions":1}}`))
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("expected 403 cross-tenant key issue, got %d", rec.Code)
	}

	// 5. Tenant A revoking Tenant B key -> 403
	req = httptest.NewRequest(http.MethodPost, "/v1/keys/"+recB.ID+"/revoke", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("expected 403 cross-tenant key revoke, got %d", rec.Code)
	}

	// 6. Admin token accessing Tenant B usage -> 200
	req = httptest.NewRequest(http.MethodGet, "/v1/usage/tenant-b", nil)
	req.Header.Set("Authorization", "Bearer admin-secret")
	rec = httptest.NewRecorder()
	handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200 for admin, got %d", rec.Code)
	}
}

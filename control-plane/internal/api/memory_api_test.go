package api

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/memory"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func TestMemoryEndpointsTenantIsolation(t *testing.T) {
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/ns/tenant-a/document":
			_, _ = w.Write([]byte(`{"id":"doc-1","status":"queued"}`))
		case "/ns/tenant-a/search":
			_, _ = w.Write([]byte(`{"results":[{"id":"doc-1"}]}`))
		case "/ns/tenant-a/profile":
			_, _ = w.Write([]byte(`{"profile":{"static":[]}}`))
		default:
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer upstream.Close()

	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open: %v", err)
	}
	ledger := billing.NewLedger()
	_, secretA, err := ledger.IssueKey("tenant-a", billing.Quota{MaxExecutions: 5, MaxCPUMicros: 10000})
	if err != nil {
		t.Fatalf("IssueKey: %v", err)
	}
	memClient, err := memory.NewClient("sm_test", memory.WithBaseURL(upstream.URL))
	if err != nil {
		t.Fatalf("memory.NewClient: %v", err)
	}

	srv := NewServer(Config{
		Store:    st,
		Ledger:   ledger,
		Memory:   memClient,
		APIToken: "admin-secret",
	})
	h := srv.Handler()

	// 1. Tenant A add -> 200
	req := httptest.NewRequest(http.MethodPost, "/v1/memory/tenant-a/document", strings.NewReader(`{"content":"hello"}`))
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", rec.Code, rec.Body.String())
	}

	// 2. Tenant A search -> 200
	req = httptest.NewRequest(http.MethodPost, "/v1/memory/tenant-a/search", strings.NewReader(`{"query":"hello"}`))
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", rec.Code, rec.Body.String())
	}

	// 3. Tenant A profile -> 200
	req = httptest.NewRequest(http.MethodGet, "/v1/memory/tenant-a/profile", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", rec.Code, rec.Body.String())
	}

	// 4. Tenant A accessing Tenant B memory -> 403
	req = httptest.NewRequest(http.MethodGet, "/v1/memory/tenant-b/profile", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("expected 403 cross-tenant memory, got %d", rec.Code)
	}
}

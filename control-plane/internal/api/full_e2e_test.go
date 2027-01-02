package api

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func TestFullSystemE2E(t *testing.T) {
	stateDir := t.TempDir()
	st, err := store.Open(stateDir)
	if err != nil {
		t.Fatalf("store.Open: %v", err)
	}
	ledger := billing.NewLedger()
	_, secretA, err := ledger.IssueKey("tenant-a", billing.Quota{MaxExecutions: 2, MaxCPUMicros: 100000})
	if err != nil {
		t.Fatalf("IssueKey A: %v", err)
	}
	_, secretB, err := ledger.IssueKey("tenant-b", billing.Quota{MaxExecutions: 2, MaxCPUMicros: 100000})
	if err != nil {
		t.Fatalf("IssueKey B: %v", err)
	}

	srv := NewServer(Config{
		Store:    st,
		Ledger:   ledger,
		APIToken: "admin-secret",
	})
	h := srv.Handler()

	// 1. Live Rust nexus-exec capabilities check (no mock)
	nexusExec := filepath.Clean(filepath.Join("..", "..", "..", "target", "debug", "nexus-exec"))
	if _, err := os.Stat(nexusExec); err != nil {
		t.Skipf("nexus-exec binary not built at %s: %v", nexusExec, err)
	}
	out, err := exec.Command(nexusExec, "capabilities").Output()
	if err != nil {
		t.Fatalf("nexus-exec capabilities: %v", err)
	}
	var caps map[string]any
	if err := json.Unmarshal(out, &caps); err != nil || caps["backend_name"] == nil {
		t.Fatalf("invalid nexus-exec capabilities: %v", err)
	}

	// 2. Authenticated execution creation -> start -> terminate lifecycle
	req := httptest.NewRequest(http.MethodPost, "/v1/executions", strings.NewReader(`{"name":"e2e-job","backend":"linux-native","command":["/bin/true"]}`))
	req.Header.Set("Authorization", "Bearer "+secretA)
	req.Header.Set("Idempotency-Key", "e2e-idem-1")
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusCreated {
		t.Fatalf("create execution: expected 201, got %d: %s", rec.Code, rec.Body.String())
	}
	var created map[string]any
	_ = json.Unmarshal(rec.Body.Bytes(), &created)
	execID, _ := created["id"].(string)
	if execID == "" {
		t.Fatalf("missing execution id in response: %v", created)
	}

	// Start execution
	req = httptest.NewRequest(http.MethodPost, "/v1/executions/"+execID+"/start", nil)
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("start execution: expected 200, got %d: %s", rec.Code, rec.Body.String())
	}

	// 3. Cross-tenant attack: Tenant B cannot access Tenant A's usage
	req = httptest.NewRequest(http.MethodGet, "/v1/usage/tenant-a", nil)
	req.Header.Set("Authorization", "Bearer "+secretB)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("expected 403 cross-tenant usage, got %d", rec.Code)
	}

	// 4. Quota enforcement: 2 executions allowed, 3rd returns 429
	for i := 0; i < 2; i++ {
		req = httptest.NewRequest(http.MethodPost, "/v1/usage/tenant-a/record", strings.NewReader(`{"executions":1,"cpu_micros":100,"memory_byte_seconds":100}`))
		req.Header.Set("Authorization", "Bearer "+secretA)
		rec = httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("record usage %d: expected 200, got %d", i+1, rec.Code)
		}
	}
	req = httptest.NewRequest(http.MethodPost, "/v1/usage/tenant-a/record", strings.NewReader(`{"executions":1,"cpu_micros":100,"memory_byte_seconds":100}`))
	req.Header.Set("Authorization", "Bearer "+secretA)
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusTooManyRequests {
		t.Fatalf("expected 429 quota exceeded, got %d", rec.Code)
	}

	// 5. Crash recovery: reopen durable store and verify active execution is reconciled as orphaned
	st2, err := store.Open(stateDir)
	if err != nil {
		t.Fatalf("reopen store: %v", err)
	}
	if st2.ReconciledOrphans() < 1 {
		t.Fatalf("expected >= 1 reconciled orphan after restart, got %d", st2.ReconciledOrphans())
	}
}

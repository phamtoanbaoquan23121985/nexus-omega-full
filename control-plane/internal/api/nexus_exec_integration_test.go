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

func TestGoRustLiveIntegration(t *testing.T) {
	nexusExec := filepath.Clean(filepath.Join("..", "..", "..", "target", "debug", "nexus-exec"))
	if _, err := os.Stat(nexusExec); err != nil {
		t.Skipf("nexus-exec binary not built at %s: %v", nexusExec, err)
	}

	// 1. Live subprocess call to Rust nexus-exec capabilities (no mocks)
	out, err := exec.Command(nexusExec, "capabilities").Output()
	if err != nil {
		t.Fatalf("nexus-exec capabilities failed: %v", err)
	}
	var caps map[string]any
	if err := json.Unmarshal(out, &caps); err != nil {
		t.Fatalf("invalid JSON from nexus-exec capabilities: %v\nraw: %s", err, string(out))
	}
	if _, ok := caps["backend_name"]; !ok {
		t.Fatalf("expected backend_name in nexus-exec capabilities, got: %v", caps)
	}

	// 2. Control Plane authenticated execution creation + idempotency
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open: %v", err)
	}
	ledger := billing.NewLedger()
	_, secretA, err := ledger.IssueKey("tenant-a", billing.Quota{MaxExecutions: 5, MaxCPUMicros: 100000})
	if err != nil {
		t.Fatalf("IssueKey: %v", err)
	}
	srv := NewServer(Config{
		Store:    st,
		Ledger:   ledger,
		APIToken: "admin-secret",
	})

	body := `{"name":"live-rust-check","backend":"linux-native","command":["/bin/true"]}`
	req1 := httptest.NewRequest(http.MethodPost, "/v1/executions", strings.NewReader(body))
	req1.Header.Set("Authorization", "Bearer "+secretA)
	req1.Header.Set("Idempotency-Key", "idem-live-1")
	rec1 := httptest.NewRecorder()
	srv.Handler().ServeHTTP(rec1, req1)
	if rec1.Code != http.StatusCreated {
		t.Fatalf("expected 201 on create execution, got %d: %s", rec1.Code, rec1.Body.String())
	}

	// Duplicate request with same Idempotency-Key returns same execution
	req2 := httptest.NewRequest(http.MethodPost, "/v1/executions", strings.NewReader(body))
	req2.Header.Set("Authorization", "Bearer "+secretA)
	req2.Header.Set("Idempotency-Key", "idem-live-1")
	rec2 := httptest.NewRecorder()
	srv.Handler().ServeHTTP(rec2, req2)
	if rec2.Code != http.StatusOK && rec2.Code != http.StatusCreated {
		t.Fatalf("expected 200/201 on idempotent replay, got %d: %s", rec2.Code, rec2.Body.String())
	}
}

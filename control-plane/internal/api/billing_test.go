package api

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func TestBillingKeysAndUsageEndpoints(t *testing.T) {
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open failed: %v", err)
	}
	srv := NewServer(Config{
		Store:    st,
		Ledger:   billing.NewLedger(),
		APIToken: "admin-secret",
	})
	h := srv.Handler()

	// 1. Issue API key with quota of 1 execution.
	body := `{"tenant_id":"acme","quota":{"max_executions":1,"max_cpu_micros":1000}}`
	req := httptest.NewRequest(http.MethodPost, "/v1/keys", bytes.NewBufferString(body))
	req.Header.Set("Authorization", "Bearer admin-secret")
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusCreated {
		t.Fatalf("expected 201 on POST /v1/keys, got %d: %s", rec.Code, rec.Body.String())
	}
	var issued struct {
		KeyID    string `json:"key_id"`
		TenantID string `json:"tenant_id"`
		APIKey   string `json:"api_key"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &issued); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if issued.KeyID == "" || issued.APIKey == "" {
		t.Fatalf("expected non-empty key_id and api_key: %+v", issued)
	}

	// 2. Record 1 execution -> 200 OK.
	recReq := httptest.NewRequest(http.MethodPost, "/v1/usage/acme/record", bytes.NewBufferString(`{"executions":1,"cpu_micros":250,"memory_byte_seconds":512}`))
	recReq.Header.Set("Authorization", "Bearer admin-secret")
	recRes := httptest.NewRecorder()
	h.ServeHTTP(recRes, recReq)
	if recRes.Code != http.StatusOK {
		t.Fatalf("expected 200 on first record, got %d: %s", recRes.Code, recRes.Body.String())
	}

	// 3. Second execution exceeds quota -> 429 Too Many Requests.
	recReq2 := httptest.NewRequest(http.MethodPost, "/v1/usage/acme/record", bytes.NewBufferString(`{"executions":1,"cpu_micros":10,"memory_byte_seconds":0}`))
	recReq2.Header.Set("Authorization", "Bearer admin-secret")
	recRes2 := httptest.NewRecorder()
	h.ServeHTTP(recRes2, recReq2)
	if recRes2.Code != http.StatusTooManyRequests {
		t.Fatalf("expected 429 on quota exceeded, got %d: %s", recRes2.Code, recRes2.Body.String())
	}

	// 4. GET /v1/usage/acme returns observed usage.
	getReq := httptest.NewRequest(http.MethodGet, "/v1/usage/acme", nil)
	getReq.Header.Set("Authorization", "Bearer admin-secret")
	getRes := httptest.NewRecorder()
	h.ServeHTTP(getRes, getReq)
	if getRes.Code != http.StatusOK {
		t.Fatalf("expected 200 on GET /v1/usage/acme, got %d", getRes.Code)
	}
	var usage billing.Usage
	if err := json.Unmarshal(getRes.Body.Bytes(), &usage); err != nil {
		t.Fatalf("decode usage: %v", err)
	}
	if usage.Executions != 1 || usage.CPUMicros != 250 {
		t.Fatalf("unexpected usage snapshot: %+v", usage)
	}

	// 5. Revoke key -> 200 OK.
	revReq := httptest.NewRequest(http.MethodPost, "/v1/keys/"+issued.KeyID+"/revoke", nil)
	revReq.Header.Set("Authorization", "Bearer admin-secret")
	revRes := httptest.NewRecorder()
	h.ServeHTTP(revRes, revReq)
	if revRes.Code != http.StatusOK {
		t.Fatalf("expected 200 on revoke, got %d: %s", revRes.Code, revRes.Body.String())
	}
}

package api

import (
	"bytes"
	"encoding/json"
	"io"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/auth"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func newTestServer(t *testing.T, token string, rl *auth.RateLimiter) (*httptest.Server, *store.Store) {
	t.Helper()
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatalf("store.Open failed: %v", err)
	}
	srv := NewServer(Config{
		Store:       st,
		APIToken:    token,
		RateLimiter: rl,
		Logger:      slog.New(slog.NewJSONHandler(io.Discard, nil)),
	})
	ts := httptest.NewServer(srv.Handler())
	t.Cleanup(ts.Close)
	return ts, st
}

func doReq(t *testing.T, method, url, token string, body any) *http.Response {
	t.Helper()
	var rdr io.Reader
	if body != nil {
		b, err := json.Marshal(body)
		if err != nil {
			t.Fatalf("marshal body: %v", err)
		}
		rdr = bytes.NewReader(b)
	}
	req, err := http.NewRequest(method, url, rdr)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("Do request: %v", err)
	}
	return resp
}

func TestHealthAndReadinessExemptFromAuth(t *testing.T) {
	ts, _ := newTestServer(t, "secret-token", nil)

	resp := doReq(t, http.MethodGet, ts.URL+"/v1/health", "", nil)
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on /v1/health, got %d", resp.StatusCode)
	}

	resp2 := doReq(t, http.MethodGet, ts.URL+"/v1/ready", "", nil)
	defer resp2.Body.Close()
	if resp2.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on /v1/ready, got %d", resp2.StatusCode)
	}
}

func TestAuthFailClosed(t *testing.T) {
	ts, _ := newTestServer(t, "secret-token", nil)

	resp := doReq(t, http.MethodGet, ts.URL+"/v1/executions", "", nil)
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 without token, got %d", resp.StatusCode)
	}

	resp2 := doReq(t, http.MethodGet, ts.URL+"/v1/executions", "wrong-token", nil)
	defer resp2.Body.Close()
	if resp2.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 with wrong token, got %d", resp2.StatusCode)
	}

	resp3 := doReq(t, http.MethodGet, ts.URL+"/v1/capabilities", "secret-token", nil)
	defer resp3.Body.Close()
	if resp3.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 with valid token, got %d", resp3.StatusCode)
	}
}

func TestRateLimiting(t *testing.T) {
	rl := auth.NewRateLimiter(1, 2)
	ts, _ := newTestServer(t, "", rl)

	r1 := doReq(t, http.MethodGet, ts.URL+"/v1/health", "", nil)
	_ = r1.Body.Close()
	r2 := doReq(t, http.MethodGet, ts.URL+"/v1/health", "", nil)
	_ = r2.Body.Close()
	r3 := doReq(t, http.MethodGet, ts.URL+"/v1/health", "", nil)
	defer r3.Body.Close()

	if r1.StatusCode != http.StatusOK || r2.StatusCode != http.StatusOK {
		t.Fatalf("expected first two requests to succeed, got %d, %d", r1.StatusCode, r2.StatusCode)
	}
	if r3.StatusCode != http.StatusTooManyRequests {
		t.Fatalf("expected 429 on third burst request, got %d", r3.StatusCode)
	}
}

func TestExecutionLifecycleAndEndpoints(t *testing.T) {
	ts, _ := newTestServer(t, "tok", nil)

	// Invalid input: empty command.
	bad := doReq(t, http.MethodPost, ts.URL+"/v1/executions", "tok", map[string]any{"command": []string{}})
	_ = bad.Body.Close()
	if bad.StatusCode != http.StatusBadRequest {
		t.Fatalf("expected 400 for empty command, got %d", bad.StatusCode)
	}

	// Create execution.
	resp := doReq(t, http.MethodPost, ts.URL+"/v1/executions", "tok", map[string]any{
		"name":            "test-exec",
		"backend":         "linux-native",
		"command":         []string{"/bin/echo", "ok"},
		"idempotency_key": "idem-1",
	})
	if resp.StatusCode != http.StatusCreated {
		t.Fatalf("expected 201, got %d", resp.StatusCode)
	}
	var created store.ExecutionUnit
	if err := json.NewDecoder(resp.Body).Decode(&created); err != nil {
		t.Fatalf("decode created: %v", err)
	}
	_ = resp.Body.Close()

	// Idempotent replay returns 200 with same ID.
	replay := doReq(t, http.MethodPost, ts.URL+"/v1/executions", "tok", map[string]any{
		"command":         []string{"/bin/echo", "ok"},
		"idempotency_key": "idem-1",
	})
	if replay.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on idempotent replay, got %d", replay.StatusCode)
	}
	var replayed store.ExecutionUnit
	_ = json.NewDecoder(replay.Body).Decode(&replayed)
	_ = replay.Body.Close()
	if replayed.ID != created.ID {
		t.Fatalf("expected same ID %s, got %s", created.ID, replayed.ID)
	}

	// Start -> Kill -> Delete.
	for _, action := range []struct {
		method string
		path   string
		want   store.ExecutionState
	}{
		{http.MethodPost, "/v1/executions/" + created.ID + "/start", store.StateRunning},
		{http.MethodPost, "/v1/executions/" + created.ID + "/kill", store.StateStopping},
		{http.MethodDelete, "/v1/executions/" + created.ID, store.StateDestroyed},
	} {
		r := doReq(t, action.method, ts.URL+action.path, "tok", nil)
		if r.StatusCode != http.StatusOK {
			t.Fatalf("%s %s expected 200, got %d", action.method, action.path, r.StatusCode)
		}
		var u store.ExecutionUnit
		_ = json.NewDecoder(r.Body).Decode(&u)
		_ = r.Body.Close()
		if u.State != action.want {
			t.Fatalf("%s %s expected state %s, got %s", action.method, action.path, action.want, u.State)
		}
	}

	// Events, stats, evidence.
	evResp := doReq(t, http.MethodGet, ts.URL+"/v1/executions/"+created.ID+"/events", "tok", nil)
	if evResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on events, got %d", evResp.StatusCode)
	}
	var evPayload struct {
		Events []store.ExecutionEvent `json:"events"`
	}
	_ = json.NewDecoder(evResp.Body).Decode(&evPayload)
	_ = evResp.Body.Close()
	if len(evPayload.Events) != 4 {
		t.Fatalf("expected 4 events, got %d", len(evPayload.Events))
	}

	stResp := doReq(t, http.MethodGet, ts.URL+"/v1/executions/"+created.ID+"/stats", "tok", nil)
	_ = stResp.Body.Close()
	if stResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on stats, got %d", stResp.StatusCode)
	}

	proofResp := doReq(t, http.MethodGet, ts.URL+"/v1/executions/"+created.ID+"/evidence", "tok", nil)
	_ = proofResp.Body.Close()
	if proofResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on evidence, got %d", proofResp.StatusCode)
	}
}

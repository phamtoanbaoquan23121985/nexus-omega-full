package auth

import (
	"bytes"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestBearerAuth(t *testing.T) {
	okHandler := http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
	})
	h := BearerAuth("secret-token", okHandler)

	// Health & ready endpoints are exempt.
	for _, path := range []string{"/v1/health", "/v1/ready"} {
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, path, nil))
		if rec.Code != http.StatusOK {
			t.Fatalf("expected 200 on %s, got %d", path, rec.Code)
		}
	}

	// Missing token -> 401.
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/executions", nil))
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 for missing token, got %d", rec.Code)
	}

	// Invalid token -> 401.
	req := httptest.NewRequest(http.MethodGet, "/v1/executions", nil)
	req.Header.Set("Authorization", "Bearer wrong-token")
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 for invalid token, got %d", rec.Code)
	}

	// Valid token -> 200.
	req = httptest.NewRequest(http.MethodGet, "/v1/executions", nil)
	req.Header.Set("Authorization", "Bearer secret-token")
	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200 for valid token, got %d", rec.Code)
	}

	// Empty configured token MUST fail closed (401) on protected routes,
	// while keeping /v1/health and /v1/ready exempt.
	emptyAuth := BearerAuth("", okHandler)
	rec = httptest.NewRecorder()
	emptyAuth.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/executions", nil))
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 when token is empty (fail-closed), got %d", rec.Code)
	}
	rec = httptest.NewRecorder()
	emptyAuth.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/health", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200 on /v1/health with empty token, got %d", rec.Code)
	}
}

func TestRateLimiterMiddleware(t *testing.T) {
	okHandler := http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
	})
	rl := NewRateLimiter(1, 2)
	h := rl.Middleware(okHandler)

	// First 2 requests succeed (burst=2).
	for i := 0; i < 2; i++ {
		req := httptest.NewRequest(http.MethodGet, "/v1/capabilities", nil)
		req.RemoteAddr = "127.0.0.1:12345"
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("request %d expected 200, got %d", i+1, rec.Code)
		}
	}

	// 3rd immediate request is rate-limited -> 429.
	req := httptest.NewRequest(http.MethodGet, "/v1/capabilities", nil)
	req.RemoteAddr = "127.0.0.1:12345"
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusTooManyRequests {
		t.Fatalf("expected 429 when burst exhausted, got %d", rec.Code)
	}
}

func TestAuditLogRecordsRequest(t *testing.T) {
	var buf bytes.Buffer
	logger := slog.New(slog.NewJSONHandler(&buf, nil))
	h := AuditLog(logger, http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusCreated)
	}))

	req := httptest.NewRequest(http.MethodPost, "/v1/keys", nil)
	req.RemoteAddr = "127.0.0.1:9999"
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)

	out := buf.String()
	if !strings.Contains(out, `"msg":"http_request"`) || !strings.Contains(out, `"status":201`) {
		t.Fatalf("unexpected audit log output: %s", out)
	}
}

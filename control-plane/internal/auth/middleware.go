package auth

import (
	"context"
	"crypto/subtle"
	"encoding/json"
	"log/slog"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"
)

// ErrorResponse is the structured JSON error payload returned by the API.
type ErrorResponse struct {
	Error   string `json:"error"`
	Code    string `json:"code"`
	Details string `json:"details,omitempty"`
}

// WriteError writes a structured JSON error response.
func WriteError(w http.ResponseWriter, status int, code, msg, details string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(ErrorResponse{
		Error:   msg,
		Code:    code,
		Details: details,
	})
}

// BearerAuth returns middleware enforcing a static bearer token when token is non-empty.
// Liveness and readiness endpoints (/v1/health, /v1/ready) are exempt.
func BearerAuth(token string, next http.Handler) http.Handler {
	expected := []byte(token)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/v1/health" || r.URL.Path == "/v1/ready" {
			next.ServeHTTP(w, r)
			return
		}
		if len(expected) == 0 {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "authentication not configured", "")
			return
		}
		hdr := r.Header.Get("Authorization")
		if hdr == "" || !strings.HasPrefix(hdr, "Bearer ") {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "missing bearer token", "")
			return
		}
		provided := []byte(strings.TrimPrefix(hdr, "Bearer "))
		if subtle.ConstantTimeCompare(provided, expected) != 1 {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "invalid bearer token", "")
			return
		}
		next.ServeHTTP(w, r)
	})
}

// Principal identifies an authenticated caller (either admin or scoped to a single tenant).
type Principal struct {
	Kind     string // "admin" or "tenant"
	TenantID string
	KeyID    string
}

// IsAdmin returns true only for the global admin principal.
func (p Principal) IsAdmin() bool {
	return p.Kind == "admin"
}

type principalCtxKey struct{}

// PrincipalFromContext retrieves the authenticated Principal attached by TenantOrAdminAuth.
func PrincipalFromContext(ctx context.Context) (Principal, bool) {
	p, ok := ctx.Value(principalCtxKey{}).(Principal)
	return p, ok
}

// CanAccessTenant returns true if p is an admin or strictly owns targetTenant.
// Fails closed on empty tenant IDs or unknown principal kinds.
func CanAccessTenant(p Principal, targetTenant string) bool {
	if p.IsAdmin() {
		return true
	}
	return p.Kind == "tenant" && p.TenantID != "" && targetTenant != "" && p.TenantID == targetTenant
}

// KeyAuthenticator resolves a plaintext tenant API key into a Principal.
type KeyAuthenticator interface {
	AuthenticateKey(plaintext string) (Principal, error)
}

// TenantOrAdminAuth authenticates requests using either the static admin bearer token
// or a tenant API key verified via keys. Fails closed with 401 when unconfigured or invalid.
func TenantOrAdminAuth(adminToken string, keys KeyAuthenticator, next http.Handler) http.Handler {
	expectedAdmin := []byte(adminToken)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/v1/health" || r.URL.Path == "/v1/ready" {
			next.ServeHTTP(w, r)
			return
		}
		hdr := r.Header.Get("Authorization")
		if hdr == "" || !strings.HasPrefix(hdr, "Bearer ") {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "missing bearer token", "")
			return
		}
		provided := strings.TrimPrefix(hdr, "Bearer ")
		if provided == "" {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "empty bearer token", "")
			return
		}
		if len(expectedAdmin) > 0 && subtle.ConstantTimeCompare([]byte(provided), expectedAdmin) == 1 {
			ctx := context.WithValue(r.Context(), principalCtxKey{}, Principal{Kind: "admin"})
			next.ServeHTTP(w, r.WithContext(ctx))
			return
		}
		if keys != nil {
			if p, err := keys.AuthenticateKey(provided); err == nil && p.Kind == "tenant" && p.TenantID != "" {
				ctx := context.WithValue(r.Context(), principalCtxKey{}, p)
				next.ServeHTTP(w, r.WithContext(ctx))
				return
			}
		}
		WriteError(w, http.StatusUnauthorized, "unauthorized", "invalid or revoked credentials", "")
	})
}

type bucket struct {
	tokens float64
	last   time.Time
}

// RateLimiter implements a per-IP token-bucket rate limiter.
type RateLimiter struct {
	mu      sync.Mutex
	rate    float64 // tokens per second
	burst   float64
	buckets map[string]*bucket
}

// NewRateLimiter creates a per-IP token-bucket limiter.
func NewRateLimiter(requestsPerSecond, burst float64) *RateLimiter {
	if requestsPerSecond <= 0 {
		requestsPerSecond = 20
	}
	if burst <= 0 {
		burst = 40
	}
	return &RateLimiter{
		rate:    requestsPerSecond,
		burst:   burst,
		buckets: make(map[string]*bucket),
	}
}

// Allow reports whether ip is permitted to make a request right now.
func (rl *RateLimiter) Allow(ip string) bool {
	now := time.Now()
	rl.mu.Lock()
	defer rl.mu.Unlock()

	b, ok := rl.buckets[ip]
	if !ok {
		rl.buckets[ip] = &bucket{tokens: rl.burst - 1, last: now}
		return true
	}
	elapsed := now.Sub(b.last).Seconds()
	b.last = now
	b.tokens += elapsed * rl.rate
	if b.tokens > rl.burst {
		b.tokens = rl.burst
	}
	if b.tokens < 1 {
		return false
	}
	b.tokens--
	return true
}

// Middleware wraps an http.Handler with per-IP rate limiting.
func (rl *RateLimiter) Middleware(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ip := clientIP(r)
		if !rl.Allow(ip) {
			WriteError(w, http.StatusTooManyRequests, "rate_limited", "rate limit exceeded", "")
			return
		}
		next.ServeHTTP(w, r)
	})
}

func clientIP(r *http.Request) string {
	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		return r.RemoteAddr
	}
	return host
}

type statusRecorder struct {
	http.ResponseWriter
	status int
}

func (sr *statusRecorder) WriteHeader(code int) {
	sr.status = code
	sr.ResponseWriter.WriteHeader(code)
}

// AuditLog emits a structured JSON audit log entry for every HTTP request.
func AuditLog(logger *slog.Logger, next http.Handler) http.Handler {
	if logger == nil {
		logger = slog.Default()
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		start := time.Now()
		rec := &statusRecorder{ResponseWriter: w, status: http.StatusOK}
		next.ServeHTTP(rec, r)
		logger.Info("http_request",
			slog.String("method", r.Method),
			slog.String("path", r.URL.Path),
			slog.Int("status", rec.status),
			slog.String("remote_ip", clientIP(r)),
			slog.Duration("duration", time.Since(start)),
		)
	})
}

// Identity represents the authenticated caller attached to the request context.
type Identity struct {
	TenantID string
	KeyID    string
	IsAdmin  bool
}

type identityContextKey struct{}

// ContextWithIdentity returns a copy of ctx with id attached.
func ContextWithIdentity(ctx context.Context, id Identity) context.Context {
	return context.WithValue(ctx, identityContextKey{}, id)
}

// IdentityFromContext extracts the authenticated Identity from ctx, if any.
func IdentityFromContext(ctx context.Context) (Identity, bool) {
	id, ok := ctx.Value(identityContextKey{}).(Identity)
	return id, ok
}

// KeyVerifier validates a plaintext API key and returns its owning tenant and key IDs.
type KeyVerifier func(plaintext string) (tenantID string, keyID string, ok bool)

// TenantAuth enforces either the static admin bearer token or a per-tenant API key.
// Liveness and readiness endpoints (/v1/health, /v1/ready) are exempt.
func TenantAuth(adminToken string, verifyKey KeyVerifier, next http.Handler) http.Handler {
	expectedAdmin := []byte(adminToken)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/v1/health" || r.URL.Path == "/v1/ready" {
			next.ServeHTTP(w, r)
			return
		}
		if len(expectedAdmin) == 0 && verifyKey == nil {
			next.ServeHTTP(w, r)
			return
		}
		hdr := r.Header.Get("Authorization")
		if hdr == "" || !strings.HasPrefix(hdr, "Bearer ") {
			WriteError(w, http.StatusUnauthorized, "unauthorized", "missing bearer token", "")
			return
		}
		provided := strings.TrimPrefix(hdr, "Bearer ")
		if len(expectedAdmin) > 0 && subtle.ConstantTimeCompare([]byte(provided), expectedAdmin) == 1 {
			next.ServeHTTP(w, r.WithContext(ContextWithIdentity(r.Context(), Identity{IsAdmin: true})))
			return
		}
		if verifyKey != nil {
			if tenantID, keyID, ok := verifyKey(provided); ok {
				next.ServeHTTP(w, r.WithContext(ContextWithIdentity(r.Context(), Identity{
					TenantID: tenantID,
					KeyID:    keyID,
					IsAdmin:  false,
				})))
				return
			}
		}
		WriteError(w, http.StatusUnauthorized, "unauthorized", "invalid bearer token", "")
	})
}


package api

import (
	"encoding/json"
	"errors"
	"io"
	"log/slog"
	"net/http"
	"runtime"
	"strings"
	"time"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/auth"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/billing"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/evidence"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/memory"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

const (
	// MaxBodyBytes caps incoming JSON request payloads at 1 MiB.
	MaxBodyBytes = 1 << 20
	// APIVersion matches schemas/openapi.yaml.
	APIVersion = "1.0.0"
)

// Config configures the HTTP control plane server.
type Config struct {
	Store       *store.Store
	Ledger      *billing.Ledger
	Memory      *memory.Client
	Signer      *evidence.Signer
	APIToken    string
	RateLimiter *auth.RateLimiter
	Logger      *slog.Logger
}

// Server serves the NEXUS Ω versioned REST API.
type Server struct {
	store    *store.Store
	ledger   *billing.Ledger
	memory   *memory.Client
	signer   *evidence.Signer
	apiToken string
	handler  http.Handler
}

// NewServer builds the HTTP router and wraps it with audit logging, rate limiting, and auth.
func NewServer(cfg Config) *Server {
	ledger := cfg.Ledger
	if ledger == nil {
		ledger = billing.NewLedger()
	}
	signer := cfg.Signer
	if signer == nil {
		signer, _ = evidence.NewEphemeralSigner()
	}
	s := &Server{
		store:    cfg.Store,
		ledger:   ledger,
		memory:   cfg.Memory,
		signer:   signer,
		apiToken: cfg.APIToken,
	}

	mux := http.NewServeMux()
	mux.HandleFunc("GET /v1/health", s.handleHealth)
	mux.HandleFunc("GET /v1/ready", s.handleReady)
	mux.HandleFunc("GET /v1/capabilities", s.handleCapabilities)
	mux.HandleFunc("POST /v1/executions", s.handleCreateExecution)
	mux.HandleFunc("GET /v1/executions", s.handleListExecutions)
	mux.HandleFunc("GET /v1/executions/{id}", s.handleGetExecution)
	mux.HandleFunc("POST /v1/executions/{id}/start", s.handleStartExecution)
	mux.HandleFunc("POST /v1/executions/{id}/terminate", s.handleTerminateExecution)
	mux.HandleFunc("POST /v1/executions/{id}/kill", s.handleKillExecution)
	mux.HandleFunc("DELETE /v1/executions/{id}", s.handleDeleteExecution)
	mux.HandleFunc("GET /v1/executions/{id}/events", s.handleGetEvents)
	mux.HandleFunc("GET /v1/executions/{id}/stats", s.handleGetStats)
	mux.HandleFunc("GET /v1/executions/{id}/evidence", s.handleGetEvidence)
	mux.HandleFunc("POST /v1/keys", s.handleIssueKey)
	mux.HandleFunc("POST /v1/keys/{id}/revoke", s.handleRevokeKey)
	mux.HandleFunc("GET /v1/usage/{tenant}", s.handleGetUsage)
	mux.HandleFunc("POST /v1/usage/{tenant}/record", s.handleRecordUsage)
	mux.HandleFunc("POST /v1/memory/{namespace}/document", s.handleMemoryAdd)
	mux.HandleFunc("POST /v1/memory/{namespace}/search", s.handleMemorySearch)
	mux.HandleFunc("GET /v1/memory/{namespace}/profile", s.handleMemoryProfile)

	rl := cfg.RateLimiter
	if rl == nil {
		rl = auth.NewRateLimiter(100, 200)
	}

	var h http.Handler = mux
	h = auth.TenantOrAdminAuth(cfg.APIToken, ledgerAuthAdapter{ledger: ledger}, h)
	h = rl.Middleware(h)
	h = auth.AuditLog(cfg.Logger, h)
	s.handler = h
	return s
}

type ledgerAuthAdapter struct {
	ledger *billing.Ledger
}

func (a ledgerAuthAdapter) AuthenticateKey(plaintext string) (auth.Principal, error) {
	rec, err := a.ledger.Authenticate(plaintext)
	if err != nil {
		return auth.Principal{}, err
	}
	return auth.Principal{
		Kind:     "tenant",
		TenantID: rec.TenantID,
		KeyID:    rec.ID,
	}, nil
}

// Handler returns the fully wrapped http.Handler.
func (s *Server) Handler() http.Handler {
	return s.handler
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func (s *Server) handleHealth(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"status":    "ok",
		"timestamp": time.Now().UTC(),
	})
}

func (s *Server) handleReady(w http.ResponseWriter, _ *http.Request) {
	ready := s.store != nil && s.store.Ready()
	if !ready {
		auth.WriteError(w, http.StatusServiceUnavailable, "not_ready", "store is not ready", "")
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"status":         "ready",
		"store_ready":    true,
		"schema_version": store.SchemaVersion,
		"timestamp":      time.Now().UTC(),
	})
}

func (s *Server) handleCapabilities(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"api_version":  APIVersion,
		"platform":     runtime.GOOS,
		"arch":         runtime.GOARCH,
		"backends":     []string{"linux-native", "oci", "wasm", "ternis-24"},
		"auth_enabled": s.apiToken != "",
	})
}

type createExecutionRequest struct {
	Name           string            `json:"name"`
	Backend        string            `json:"backend"`
	Command        []string          `json:"command"`
	Env            map[string]string `json:"env"`
	Labels         map[string]string `json:"labels"`
	IdempotencyKey string            `json:"idempotency_key"`
}

func (s *Server) handleCreateExecution(w http.ResponseWriter, r *http.Request) {
	r.Body = http.MaxBytesReader(w, r.Body, MaxBodyBytes)
	dec := json.NewDecoder(r.Body)
	dec.DisallowUnknownFields()

	var req createExecutionRequest
	if err := dec.Decode(&req); err != nil {
		var maxErr *http.MaxBytesError
		if errors.As(err, &maxErr) {
			auth.WriteError(w, http.StatusRequestEntityTooLarge, "payload_too_large", "request body exceeds limit", "")
			return
		}
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "invalid JSON payload", err.Error())
		return
	}
	if err := dec.Decode(&struct{}{}); err != io.EOF {
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "unexpected trailing JSON data", "")
		return
	}

	if len(req.Command) == 0 || strings.TrimSpace(req.Command[0]) == "" {
		auth.WriteError(w, http.StatusBadRequest, "invalid_input", "command must contain at least one non-empty element", "")
		return
	}
	idempKey := strings.TrimSpace(req.IdempotencyKey)
	if hdrKey := strings.TrimSpace(r.Header.Get("Idempotency-Key")); hdrKey != "" {
		idempKey = hdrKey
	}

	u, created, err := s.store.Create(req.Name, req.Backend, req.Command, req.Env, req.Labels, idempKey)
	if err != nil {
		auth.WriteError(w, http.StatusInternalServerError, "store_error", "failed to persist execution", err.Error())
		return
	}
	status := http.StatusOK
	if created {
		status = http.StatusCreated
	}
	writeJSON(w, status, u)
}

func (s *Server) handleListExecutions(w http.ResponseWriter, _ *http.Request) {
	list := s.store.List()
	writeJSON(w, http.StatusOK, map[string]any{
		"executions": list,
		"count":      len(list),
	})
}

func (s *Server) handleGetExecution(w http.ResponseWriter, r *http.Request) {
	u, err := s.store.Get(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, u)
}

func (s *Server) handleStartExecution(w http.ResponseWriter, r *http.Request) {
	u, err := s.store.Start(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, u)
}

func (s *Server) handleTerminateExecution(w http.ResponseWriter, r *http.Request) {
	u, err := s.store.Terminate(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, u)
}

func (s *Server) handleKillExecution(w http.ResponseWriter, r *http.Request) {
	u, err := s.store.Kill(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, u)
}

func (s *Server) handleDeleteExecution(w http.ResponseWriter, r *http.Request) {
	u, err := s.store.Destroy(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, u)
}

func (s *Server) handleGetEvents(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	events, err := s.store.Events(id)
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"execution_id": id,
		"events":       events,
	})
}

func (s *Server) handleGetStats(w http.ResponseWriter, r *http.Request) {
	stats, err := s.store.Stats(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	writeJSON(w, http.StatusOK, stats)
}

func (s *Server) handleGetEvidence(w http.ResponseWriter, r *http.Request) {
	ev, err := s.store.Evidence(r.PathValue("id"))
	if err != nil {
		s.writeStoreError(w, err)
		return
	}
	if s.signer != nil {
		if signed, err := s.signer.Sign(ev); err == nil {
			writeJSON(w, http.StatusOK, map[string]any{
				"evidence":        ev,
				"signed_evidence": signed,
			})
			return
		}
	}
	writeJSON(w, http.StatusOK, ev)
}

func (s *Server) writeStoreError(w http.ResponseWriter, err error) {
	switch {
	case errors.Is(err, store.ErrNotFound):
		auth.WriteError(w, http.StatusNotFound, "not_found", err.Error(), "")
	case errors.Is(err, store.ErrInvalidTransition):
		auth.WriteError(w, http.StatusConflict, "invalid_transition", err.Error(), "")
	default:
		auth.WriteError(w, http.StatusInternalServerError, "store_error", "internal store error", err.Error())
	}
}

type issueKeyRequest struct {
	TenantID string        `json:"tenant_id"`
	Quota    billing.Quota `json:"quota"`
}

func (s *Server) handleIssueKey(w http.ResponseWriter, r *http.Request) {
	p, ok := auth.PrincipalFromContext(r.Context())
	if !ok || !p.IsAdmin() {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "admin privileges required to issue api keys", "")
		return
	}
	var req issueKeyRequest
	dec := json.NewDecoder(io.LimitReader(r.Body, MaxBodyBytes))
	if err := dec.Decode(&req); err != nil {
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "invalid request body", err.Error())
		return
	}
	if id, ok := auth.IdentityFromContext(r.Context()); ok && !id.IsAdmin && id.TenantID != req.TenantID {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "cannot issue key for another tenant", "")
		return
	}
	rec, secret, err := s.ledger.IssueKey(req.TenantID, req.Quota)
	if err != nil {
		auth.WriteError(w, http.StatusBadRequest, "invalid_request", err.Error(), "")
		return
	}
	writeJSON(w, http.StatusCreated, map[string]any{
		"key_id":     rec.ID,
		"tenant_id":  rec.TenantID,
		"quota":      rec.Quota,
		"api_key":    secret,
		"created_at": rec.CreatedAt,
	})
}

func (s *Server) handleRevokeKey(w http.ResponseWriter, r *http.Request) {
	p, ok := auth.PrincipalFromContext(r.Context())
	if !ok {
		auth.WriteError(w, http.StatusUnauthorized, "unauthorized", "missing principal", "")
		return
	}
	id := r.PathValue("id")
	owner, exists := s.ledger.KeyOwner(id)
	if !exists {
		auth.WriteError(w, http.StatusNotFound, "not_found", billing.ErrInvalidKey.Error(), "")
		return
	}
	if !auth.CanAccessTenant(p, owner) {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "cannot revoke key owned by another tenant", "")
		return
	}
	if err := s.ledger.RevokeKey(id); err != nil {
		auth.WriteError(w, http.StatusNotFound, "not_found", err.Error(), "")
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"key_id":  id,
		"revoked": true,
	})
}

func (s *Server) handleGetUsage(w http.ResponseWriter, r *http.Request) {
	p, ok := auth.PrincipalFromContext(r.Context())
	if !ok {
		auth.WriteError(w, http.StatusUnauthorized, "unauthorized", "missing principal", "")
		return
	}
	tenant := r.PathValue("tenant")
	if !auth.CanAccessTenant(p, tenant) {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "cannot read usage for another tenant", "")
		return
	}
	writeJSON(w, http.StatusOK, s.ledger.Snapshot(tenant))
}

type recordUsageRequest struct {
	Executions        int64 `json:"executions"`
	CPUMicros         int64 `json:"cpu_micros"`
	MemoryByteSeconds int64 `json:"memory_byte_seconds"`
}

func (s *Server) handleRecordUsage(w http.ResponseWriter, r *http.Request) {
	p, ok := auth.PrincipalFromContext(r.Context())
	if !ok {
		auth.WriteError(w, http.StatusUnauthorized, "unauthorized", "missing principal", "")
		return
	}
	tenant := r.PathValue("tenant")
	if !auth.CanAccessTenant(p, tenant) {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "cannot record usage for another tenant", "")
		return
	}
	var req recordUsageRequest
	dec := json.NewDecoder(io.LimitReader(r.Body, MaxBodyBytes))
	if err := dec.Decode(&req); err != nil {
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "invalid request body", err.Error())
		return
	}
	idemKey := r.Header.Get("Idempotency-Key")
	duplicate, err := s.ledger.RecordIdempotent(tenant, idemKey, req.Executions, req.CPUMicros, req.MemoryByteSeconds)
	if err != nil {
		if errors.Is(err, billing.ErrIdempotencyConflict) {
			auth.WriteError(w, http.StatusConflict, "idempotency_conflict", err.Error(), "")
			return
		}
		if errors.Is(err, billing.ErrQuotaExceeded) {
			auth.WriteError(w, http.StatusTooManyRequests, "quota_exceeded", err.Error(), "")
			return
		}
		auth.WriteError(w, http.StatusBadRequest, "invalid_request", err.Error(), "")
		return
	}
	if duplicate {
		w.Header().Set("X-Idempotent-Replay", "true")
	}
	writeJSON(w, http.StatusOK, s.ledger.Snapshot(tenant))
}

func (s *Server) checkMemoryAccess(w http.ResponseWriter, r *http.Request, ns string) bool {
	if s.memory == nil {
		auth.WriteError(w, http.StatusServiceUnavailable, "memory_unavailable", "memory gateway is not configured", "")
		return false
	}
	p, ok := auth.PrincipalFromContext(r.Context())
	if !ok {
		auth.WriteError(w, http.StatusUnauthorized, "unauthorized", "missing principal", "")
		return false
	}
	if !auth.CanAccessTenant(p, ns) {
		auth.WriteError(w, http.StatusForbidden, "forbidden", "cannot access another tenant's memory namespace", "")
		return false
	}
	return true
}

func (s *Server) handleMemoryAdd(w http.ResponseWriter, r *http.Request) {
	ns := r.PathValue("namespace")
	if !s.checkMemoryAccess(w, r, ns) {
		return
	}
	var req memory.AddDocumentRequest
	if err := json.NewDecoder(io.LimitReader(r.Body, MaxBodyBytes)).Decode(&req); err != nil {
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "invalid request body", err.Error())
		return
	}
	resp, err := s.memory.Add(r.Context(), ns, req)
	if err != nil {
		auth.WriteError(w, http.StatusBadGateway, "memory_error", err.Error(), "")
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

func (s *Server) handleMemorySearch(w http.ResponseWriter, r *http.Request) {
	ns := r.PathValue("namespace")
	if !s.checkMemoryAccess(w, r, ns) {
		return
	}
	var req memory.SearchRequest
	if err := json.NewDecoder(io.LimitReader(r.Body, MaxBodyBytes)).Decode(&req); err != nil {
		auth.WriteError(w, http.StatusBadRequest, "invalid_json", "invalid request body", err.Error())
		return
	}
	resp, err := s.memory.Search(r.Context(), ns, req)
	if err != nil {
		auth.WriteError(w, http.StatusBadGateway, "memory_error", err.Error(), "")
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

func (s *Server) handleMemoryProfile(w http.ResponseWriter, r *http.Request) {
	ns := r.PathValue("namespace")
	if !s.checkMemoryAccess(w, r, ns) {
		return
	}
	resp, err := s.memory.Profile(r.Context(), ns)
	if err != nil {
		auth.WriteError(w, http.StatusBadGateway, "memory_error", err.Error(), "")
		return
	}
	writeJSON(w, http.StatusOK, resp)
}


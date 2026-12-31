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
	APIToken    string
	RateLimiter *auth.RateLimiter
	Logger      *slog.Logger
}

// Server serves the NEXUS Ω versioned REST API.
type Server struct {
	store    *store.Store
	apiToken string
	handler  http.Handler
}

// NewServer builds the HTTP router and wraps it with audit logging, rate limiting, and auth.
func NewServer(cfg Config) *Server {
	s := &Server{
		store:    cfg.Store,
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

	rl := cfg.RateLimiter
	if rl == nil {
		rl = auth.NewRateLimiter(100, 200)
	}

	var h http.Handler = mux
	h = auth.BearerAuth(cfg.APIToken, h)
	h = rl.Middleware(h)
	h = auth.AuditLog(cfg.Logger, h)
	s.handler = h
	return s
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

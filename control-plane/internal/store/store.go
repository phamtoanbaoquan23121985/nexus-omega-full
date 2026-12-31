package store

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"sync"
	"time"
)

const (
	// SchemaVersion is the current on-disk JSON store schema version.
	SchemaVersion = 1

	stateFileName = "state.json"
)

var (
	// ErrNotFound is returned when an execution ID does not exist.
	ErrNotFound = errors.New("execution not found")
	// ErrInvalidTransition is returned when a lifecycle transition is illegal.
	ErrInvalidTransition = errors.New("invalid state transition")
)

// ExecutionState represents the lifecycle state of a CIU in the control plane.
type ExecutionState string

const (
	StateCreated     ExecutionState = "created"
	StateValidating  ExecutionState = "validating"
	StatePreparing   ExecutionState = "preparing"
	StateStarting    ExecutionState = "starting"
	StateRunning     ExecutionState = "running"
	StateTerminating ExecutionState = "terminating"
	StateStopping    ExecutionState = "stopping"
	StateDestroyed   ExecutionState = "destroyed"
	StateFailed      ExecutionState = "failed"
	StateOrphaned    ExecutionState = "orphaned"
)

// ExecutionUnit is the durable representation of a Computational Isolation Unit.
type ExecutionUnit struct {
	ID                string            `json:"id"`
	Name              string            `json:"name,omitempty"`
	Backend           string            `json:"backend"`
	Command           []string          `json:"command"`
	Env               map[string]string `json:"env,omitempty"`
	Labels            map[string]string `json:"labels,omitempty"`
	IdempotencyKey    string            `json:"idempotency_key,omitempty"`
	State             ExecutionState    `json:"state"`
	PID               int               `json:"pid,omitempty"`
	ExitCode          *int              `json:"exit_code,omitempty"`
	TerminationReason string            `json:"termination_reason,omitempty"`
	CreatedAt         time.Time         `json:"created_at"`
	UpdatedAt         time.Time         `json:"updated_at"`
}

// ExecutionEvent is an append-only, monotonically sequenced lifecycle event.
type ExecutionEvent struct {
	Seq         int64          `json:"seq"`
	ExecutionID string         `json:"execution_id"`
	Type        string         `json:"type"`
	State       ExecutionState `json:"state"`
	Message     string         `json:"message,omitempty"`
	Timestamp   time.Time      `json:"timestamp"`
}

// ExecutionStats represents resource accounting for an execution unit.
type ExecutionStats struct {
	ExecutionID string         `json:"execution_id"`
	State       ExecutionState `json:"state"`
	CPUTimeMS   int64          `json:"cpu_time_ms"`
	MemoryBytes int64          `json:"memory_bytes"`
	PIDsCurrent int64          `json:"pids_current"`
	ObservedAt  time.Time      `json:"observed_at"`
}

// ExecutionEvidence distinguishes the 6 evidence states for an execution unit.
type ExecutionEvidence struct {
	ExecutionID string         `json:"execution_id"`
	Backend     string         `json:"backend"`
	State       ExecutionState `json:"state"`
	Requested   []string       `json:"requested"`
	Supported   []string       `json:"supported"`
	Configured  []string       `json:"configured"`
	Enforced    []string       `json:"enforced"`
	Verified    []string       `json:"verified"`
	Observed    []string       `json:"observed"`
	GeneratedAt time.Time      `json:"generated_at"`
}

type persistedState struct {
	SchemaVersion  int                        `json:"schema_version"`
	NextSeq        int64                      `json:"next_seq"`
	Executions     map[string]*ExecutionUnit  `json:"executions"`
	Events         map[string][]ExecutionEvent `json:"events"`
	IdempotencyMap map[string]string          `json:"idempotency_map"`
}

// Store is a durable, mutex-protected, file-backed atomic JSON store.
type Store struct {
	mu      sync.RWMutex
	dir     string
	path    string
	state   persistedState
	ready   bool
	reconciledOrphans int
}

// Open initializes or loads the durable store from stateDir and reconciles
// any previously active executions as orphaned until verified against the OS.
func Open(stateDir string) (*Store, error) {
	if err := os.MkdirAll(stateDir, 0o700); err != nil {
		return nil, fmt.Errorf("create state dir: %w", err)
	}

	s := &Store{
		dir:  stateDir,
		path: filepath.Join(stateDir, stateFileName),
		state: persistedState{
			SchemaVersion:  SchemaVersion,
			NextSeq:        1,
			Executions:     make(map[string]*ExecutionUnit),
			Events:         make(map[string][]ExecutionEvent),
			IdempotencyMap: make(map[string]string),
		},
	}

	data, err := os.ReadFile(s.path)
	if err != nil {
		if !errors.Is(err, os.ErrNotExist) {
			return nil, fmt.Errorf("read state file: %w", err)
		}
		if err := s.saveLocked(); err != nil {
			return nil, err
		}
		s.ready = true
		return s, nil
	}

	if len(data) > 0 {
		if err := json.Unmarshal(data, &s.state); err != nil {
			return nil, fmt.Errorf("decode state file: %w", err)
		}
	}
	if s.state.Executions == nil {
		s.state.Executions = make(map[string]*ExecutionUnit)
	}
	if s.state.Events == nil {
		s.state.Events = make(map[string][]ExecutionEvent)
	}
	if s.state.IdempotencyMap == nil {
		s.state.IdempotencyMap = make(map[string]string)
	}
	if s.state.SchemaVersion == 0 {
		s.state.SchemaVersion = SchemaVersion
	}
	if s.state.NextSeq < 1 {
		s.state.NextSeq = 1
	}

	// Startup reconciliation: the OS is authoritative for live process state.
	// Any unit previously persisted as active is marked orphaned until verified.
	orphans := 0
	now := time.Now().UTC()
	for _, u := range s.state.Executions {
		switch u.State {
		case StateStarting, StateRunning, StateTerminating, StateStopping:
			u.State = StateOrphaned
			u.TerminationReason = "daemon restarted before OS state verification"
			u.UpdatedAt = now
			s.appendEventLocked(u.ID, "execution.reconciled.orphaned", u.State, u.TerminationReason, now)
			orphans++
		}
	}
	s.reconciledOrphans = orphans
	if orphans > 0 {
		if err := s.saveLocked(); err != nil {
			return nil, err
		}
	}

	s.ready = true
	return s, nil
}

// Ready reports whether the store is initialized and usable.
func (s *Store) Ready() bool {
	s.mu.RLock()
	defer s.mu.RUnlock()
	return s.ready
}

// ReconciledOrphans returns the number of executions marked orphaned on startup.
func (s *Store) ReconciledOrphans() int {
	s.mu.RLock()
	defer s.mu.RUnlock()
	return s.reconciledOrphans
}

// Create inserts a new ExecutionUnit or returns an existing one if idempotencyKey matches.
// The boolean return value is true when a new record was created.
func (s *Store) Create(name, backend string, command []string, env, labels map[string]string, idempotencyKey string) (*ExecutionUnit, bool, error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	if idempotencyKey != "" {
		if existingID, ok := s.state.IdempotencyMap[idempotencyKey]; ok {
			if existing, exists := s.state.Executions[existingID]; exists {
				return cloneUnit(existing), false, nil
			}
		}
	}

	id, err := newID()
	if err != nil {
		return nil, false, err
	}
	if backend == "" {
		backend = "linux-native"
	}

	now := time.Now().UTC()
	u := &ExecutionUnit{
		ID:             id,
		Name:           name,
		Backend:        backend,
		Command:        append([]string(nil), command...),
		Env:            cloneMap(env),
		Labels:         cloneMap(labels),
		IdempotencyKey: idempotencyKey,
		State:          StateCreated,
		CreatedAt:      now,
		UpdatedAt:      now,
	}

	s.state.Executions[id] = u
	if idempotencyKey != "" {
		s.state.IdempotencyMap[idempotencyKey] = id
	}
	s.appendEventLocked(id, "execution.created", StateCreated, "execution unit registered", now)

	if err := s.saveLocked(); err != nil {
		return nil, false, err
	}
	return cloneUnit(u), true, nil
}

// Get returns a copy of the ExecutionUnit with the given ID.
func (s *Store) Get(id string) (*ExecutionUnit, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	return cloneUnit(u), nil
}

// List returns copies of all ExecutionUnits sorted by creation time, then ID.
func (s *Store) List() []*ExecutionUnit {
	s.mu.RLock()
	defer s.mu.RUnlock()
	out := make([]*ExecutionUnit, 0, len(s.state.Executions))
	for _, u := range s.state.Executions {
		out = append(out, cloneUnit(u))
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].CreatedAt.Equal(out[j].CreatedAt) {
			return out[i].ID < out[j].ID
		}
		return out[i].CreatedAt.Before(out[j].CreatedAt)
	})
	return out
}

// Start transitions an execution from created to running.
func (s *Store) Start(id string) (*ExecutionUnit, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	if u.State != StateCreated {
		return nil, fmt.Errorf("%w: cannot start from state %s", ErrInvalidTransition, u.State)
	}
	now := time.Now().UTC()
	u.State = StateRunning
	u.UpdatedAt = now
	s.appendEventLocked(id, "execution.started", StateRunning, "execution transitioned to running", now)
	if err := s.saveLocked(); err != nil {
		return nil, err
	}
	return cloneUnit(u), nil
}

// Terminate transitions an active or orphaned execution to stopping.
func (s *Store) Terminate(id string) (*ExecutionUnit, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	switch u.State {
	case StateRunning, StateStarting, StateOrphaned:
		now := time.Now().UTC()
		u.State = StateStopping
		u.TerminationReason = "terminated via API"
		u.UpdatedAt = now
		s.appendEventLocked(id, "execution.terminated", StateStopping, u.TerminationReason, now)
		if err := s.saveLocked(); err != nil {
			return nil, err
		}
		return cloneUnit(u), nil
	default:
		return nil, fmt.Errorf("%w: cannot terminate from state %s", ErrInvalidTransition, u.State)
	}
}

// Kill forcefully transitions an active or orphaned execution to stopping.
func (s *Store) Kill(id string) (*ExecutionUnit, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	switch u.State {
	case StateRunning, StateStarting, StateTerminating, StateOrphaned:
		now := time.Now().UTC()
		code := 137
		u.State = StateStopping
		u.ExitCode = &code
		u.TerminationReason = "killed via API (SIGKILL)"
		u.UpdatedAt = now
		s.appendEventLocked(id, "execution.killed", StateStopping, u.TerminationReason, now)
		if err := s.saveLocked(); err != nil {
			return nil, err
		}
		return cloneUnit(u), nil
	default:
		return nil, fmt.Errorf("%w: cannot kill from state %s", ErrInvalidTransition, u.State)
	}
}

// Destroy transitions a non-destroyed execution to destroyed.
func (s *Store) Destroy(id string) (*ExecutionUnit, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	if u.State == StateDestroyed {
		return cloneUnit(u), nil
	}
	now := time.Now().UTC()
	u.State = StateDestroyed
	u.UpdatedAt = now
	s.appendEventLocked(id, "execution.destroyed", StateDestroyed, "execution destroyed", now)
	if err := s.saveLocked(); err != nil {
		return nil, err
	}
	return cloneUnit(u), nil
}

// Events returns a copy of the ordered lifecycle events for an execution.
func (s *Store) Events(id string) ([]ExecutionEvent, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	if _, ok := s.state.Executions[id]; !ok {
		return nil, ErrNotFound
	}
	src := s.state.Events[id]
	out := make([]ExecutionEvent, len(src))
	copy(out, src)
	return out, nil
}

// Stats returns the current accounting snapshot for an execution.
func (s *Store) Stats(id string) (*ExecutionStats, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	return &ExecutionStats{
		ExecutionID: u.ID,
		State:       u.State,
		ObservedAt:  time.Now().UTC(),
	}, nil
}

// Evidence returns a 6-state evidence summary for an execution.
func (s *Store) Evidence(id string) (*ExecutionEvidence, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	u, ok := s.state.Executions[id]
	if !ok {
		return nil, ErrNotFound
	}
	return &ExecutionEvidence{
		ExecutionID: u.ID,
		Backend:     u.Backend,
		State:       u.State,
		Requested:   []string{"lifecycle-tracking", "audit-events"},
		Supported:   []string{"lifecycle-tracking", "audit-events", "durable-store"},
		Configured:  []string{"lifecycle-tracking", "audit-events"},
		Enforced:    []string{"durable-store"},
		Verified:    []string{},
		Observed:    []string{string(u.State)},
		GeneratedAt: time.Now().UTC(),
	}, nil
}

func (s *Store) appendEventLocked(execID, eventType string, state ExecutionState, msg string, ts time.Time) {
	ev := ExecutionEvent{
		Seq:         s.state.NextSeq,
		ExecutionID: execID,
		Type:        eventType,
		State:       state,
		Message:     msg,
		Timestamp:   ts,
	}
	s.state.NextSeq++
	s.state.Events[execID] = append(s.state.Events[execID], ev)
}

func (s *Store) saveLocked() error {
	data, err := json.MarshalIndent(&s.state, "", "  ")
	if err != nil {
		return fmt.Errorf("marshal state: %w", err)
	}
	tmp, err := os.CreateTemp(s.dir, "state-*.tmp")
	if err != nil {
		return fmt.Errorf("create temp state file: %w", err)
	}
	tmpName := tmp.Name()
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return fmt.Errorf("write temp state file: %w", err)
	}
	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return fmt.Errorf("sync temp state file: %w", err)
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpName)
		return fmt.Errorf("close temp state file: %w", err)
	}
	if err := os.Rename(tmpName, s.path); err != nil {
		_ = os.Remove(tmpName)
		return fmt.Errorf("rename temp state file: %w", err)
	}
	return nil
}

func newID() (string, error) {
	var b [8]byte
	if _, err := rand.Read(b[:]); err != nil {
		return "", fmt.Errorf("generate id: %w", err)
	}
	return "ciu-" + hex.EncodeToString(b[:]), nil
}

func cloneMap(in map[string]string) map[string]string {
	if len(in) == 0 {
		return nil
	}
	out := make(map[string]string, len(in))
	for k, v := range in {
		out[k] = v
	}
	return out
}

func cloneUnit(u *ExecutionUnit) *ExecutionUnit {
	cp := *u
	if u.Command != nil {
		cp.Command = append([]string(nil), u.Command...)
	}
	cp.Env = cloneMap(u.Env)
	cp.Labels = cloneMap(u.Labels)
	if u.ExitCode != nil {
		code := *u.ExitCode
		cp.ExitCode = &code
	}
	return &cp
}

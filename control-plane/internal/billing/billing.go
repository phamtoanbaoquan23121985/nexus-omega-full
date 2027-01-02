// Package billing provides SHA-256 hashed API key management, fail-closed
// per-tenant quota enforcement, and thread-safe usage metering for nexusd.
package billing

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"
)

var (
	// ErrInvalidKey is returned when an API key is missing, unknown, or malformed.
	ErrInvalidKey = errors.New("invalid api key")
	// ErrKeyRevoked is returned when a revoked API key is presented.
	ErrKeyRevoked = errors.New("api key revoked")
	// ErrQuotaExceeded is returned when a tenant exceeds its configured quota.
	ErrQuotaExceeded = errors.New("tenant quota exceeded")
	// ErrIdempotencyConflict is returned when an Idempotency-Key is reused with a different payload.
	ErrIdempotencyConflict = errors.New("idempotency key reused with different payload")
)

const defaultUsageOperation = "usage.record"

// Quota defines hard per-tenant limits enforced before/during execution.
type Quota struct {
	MaxExecutions int64 `json:"max_executions"`
	MaxCPUMicros  int64 `json:"max_cpu_micros"`
}

// Usage records actual metered resource consumption for a tenant.
type Usage struct {
	TenantID          string `json:"tenant_id"`
	Executions        int64  `json:"executions"`
	CPUMicros         int64  `json:"cpu_micros"`
	MemoryByteSeconds int64  `json:"memory_byte_seconds"`
}

// KeyRecord stores only the SHA-256 hash of an API key (never plaintext).
type KeyRecord struct {
	ID        string    `json:"id"`
	TenantID  string    `json:"tenant_id"`
	KeyHash   [32]byte  `json:"key_hash"`
	Quota     Quota     `json:"quota"`
	Revoked   bool      `json:"revoked"`
	CreatedAt time.Time `json:"created_at"`
}

type persistedState struct {
	Keys     map[string]*KeyRecord `json:"keys"`
	Usage    map[string]*Usage     `json:"usage"`
	Quotas   map[string]Quota      `json:"quotas"`
	SeenKeys map[string]string     `json:"seen_keys"` // "tenantID\0op\0key" -> hex sha256 of payload
}

// Ledger manages API keys, quotas, and per-tenant usage metering.
// When created via OpenLedger, state and idempotency keys are persisted atomically to disk.
type Ledger struct {
	mu       sync.Mutex
	path     string // empty for in-memory-only NewLedger()
	keys     map[string]*KeyRecord
	usage    map[string]*Usage
	quotas   map[string]Quota
	seenKeys map[string]string // keyed by "tenantID\0operation\0idempotencyKey" -> payload sha256 hex
}

// NewLedger creates an empty in-memory billing ledger.
func NewLedger() *Ledger {
	return &Ledger{
		keys:     make(map[string]*KeyRecord),
		usage:    make(map[string]*Usage),
		quotas:   make(map[string]Quota),
		seenKeys: make(map[string]string),
	}
}

// OpenLedger opens (or creates) a durable billing ledger backed by a JSON file in dir.
// All mutations are persisted atomically via temp file + rename.
func OpenLedger(dir string) (*Ledger, error) {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, err
	}
	p := filepath.Join(dir, "billing_ledger.json")
	l := NewLedger()
	l.path = p
	data, err := os.ReadFile(p)
	if errors.Is(err, os.ErrNotExist) {
		return l, nil
	}
	if err != nil {
		return nil, err
	}
	var st persistedState
	if err := json.Unmarshal(data, &st); err != nil {
		return nil, err
	}
	if st.Keys != nil {
		l.keys = st.Keys
	}
	if st.Usage != nil {
		l.usage = st.Usage
	}
	if st.Quotas != nil {
		l.quotas = st.Quotas
	}
	if st.SeenKeys != nil {
		l.seenKeys = st.SeenKeys
	}
	return l, nil
}

// persistLocked writes the current ledger state atomically. Caller must hold l.mu.
func (l *Ledger) persistLocked() error {
	if l.path == "" {
		return nil
	}
	st := persistedState{
		Keys:     l.keys,
		Usage:    l.usage,
		Quotas:   l.quotas,
		SeenKeys: l.seenKeys,
	}
	data, err := json.Marshal(st)
	if err != nil {
		return err
	}
	tmp := l.path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, l.path)
}

func usagePayloadHash(executions, cpuMicros, memByteSeconds int64) string {
	h := sha256.Sum256([]byte(fmt.Sprintf("%d:%d:%d", executions, cpuMicros, memByteSeconds)))
	return hex.EncodeToString(h[:])
}

// IssueKey generates a random API key, stores only its SHA-256 hash,
// configures the tenant quota, and returns (record, plaintextKey, error).
// The plaintext key is returned once and MUST NOT be persisted by the caller in logs.
func (l *Ledger) IssueKey(tenantID string, quota Quota) (*KeyRecord, string, error) {
	if tenantID == "" {
		return nil, "", errors.New("tenant_id must not be empty")
	}
	rawID := make([]byte, 8)
	if _, err := rand.Read(rawID); err != nil {
		return nil, "", err
	}
	rawSecret := make([]byte, 24)
	if _, err := rand.Read(rawSecret); err != nil {
		return nil, "", err
	}
	keyID := "nxk_" + hex.EncodeToString(rawID)
	plaintext := keyID + "." + hex.EncodeToString(rawSecret)
	sum := sha256.Sum256([]byte(plaintext))

	rec := &KeyRecord{
		ID:        keyID,
		TenantID:  tenantID,
		KeyHash:   sum,
		Quota:     quota,
		Revoked:   false,
		CreatedAt: time.Now().UTC(),
	}

	l.mu.Lock()
	defer l.mu.Unlock()
	l.keys[keyID] = rec
	l.quotas[tenantID] = quota
	if _, ok := l.usage[tenantID]; !ok {
		l.usage[tenantID] = &Usage{TenantID: tenantID}
	}
	if err := l.persistLocked(); err != nil {
		return nil, "", err
	}
	cp := *rec
	return &cp, plaintext, nil
}

// Authenticate verifies a plaintext API key using constant-time hash comparison.
func (l *Ledger) Authenticate(plaintext string) (*KeyRecord, error) {
	if plaintext == "" {
		return nil, ErrInvalidKey
	}
	sum := sha256.Sum256([]byte(plaintext))

	l.mu.Lock()
	defer l.mu.Unlock()
	for _, rec := range l.keys {
		if subtle.ConstantTimeCompare(rec.KeyHash[:], sum[:]) == 1 {
			if rec.Revoked {
				return nil, ErrKeyRevoked
			}
			cp := *rec
			return &cp, nil
		}
	}
	return nil, ErrInvalidKey
}

// RevokeKey permanently revokes a key by ID.
func (l *Ledger) RevokeKey(keyID string) error {
	l.mu.Lock()
	defer l.mu.Unlock()
	rec, ok := l.keys[keyID]
	if !ok {
		return ErrInvalidKey
	}
	rec.Revoked = true
	return l.persistLocked()
}

// KeyOwner returns the tenantID that owns keyID, or false if the key does not exist.
func (l *Ledger) KeyOwner(keyID string) (string, bool) {
	l.mu.Lock()
	defer l.mu.Unlock()
	rec, ok := l.keys[keyID]
	if !ok {
		return "", false
	}
	return rec.TenantID, true
}

// Record atomically checks the tenant quota and records usage.
// Fails closed with ErrQuotaExceeded if the delta would exceed configured limits.
func (l *Ledger) Record(tenantID string, executions, cpuMicros, memByteSeconds int64) error {
	if executions < 0 || cpuMicros < 0 || memByteSeconds < 0 {
		return errors.New("usage deltas must be non-negative")
	}

	l.mu.Lock()
	defer l.mu.Unlock()
	u, ok := l.usage[tenantID]
	if !ok {
		u = &Usage{TenantID: tenantID}
		l.usage[tenantID] = u
	}
	q := l.quotas[tenantID]
	if q.MaxExecutions > 0 && u.Executions+executions > q.MaxExecutions {
		return ErrQuotaExceeded
	}
	if q.MaxCPUMicros > 0 && u.CPUMicros+cpuMicros > q.MaxCPUMicros {
		return ErrQuotaExceeded
	}
	u.Executions += executions
	u.CPUMicros += cpuMicros
	u.MemoryByteSeconds += memByteSeconds
	return l.persistLocked()
}

// RecordIdempotent atomically checks idempotencyKey (namespaced by tenantID and operation),
// verifies the payload hash on replay (returning ErrIdempotencyConflict on mismatch),
// checks tenant quota, records usage, and persists durably when backed by OpenLedger.
func (l *Ledger) RecordIdempotent(tenantID, idempotencyKey string, executions, cpuMicros, memByteSeconds int64) (bool, error) {
	return l.RecordIdempotentForOp(tenantID, defaultUsageOperation, idempotencyKey, executions, cpuMicros, memByteSeconds)
}

// RecordIdempotentForOp is like RecordIdempotent with an explicit operation namespace.
func (l *Ledger) RecordIdempotentForOp(tenantID, operation, idempotencyKey string, executions, cpuMicros, memByteSeconds int64) (bool, error) {
	if executions < 0 || cpuMicros < 0 || memByteSeconds < 0 {
		return false, errors.New("usage deltas must be non-negative")
	}

	l.mu.Lock()
	defer l.mu.Unlock()
	if idempotencyKey != "" {
		if operation == "" {
			operation = defaultUsageOperation
		}
		ck := tenantID + "\x00" + operation + "\x00" + idempotencyKey
		payloadHash := usagePayloadHash(executions, cpuMicros, memByteSeconds)
		if prevHash, exists := l.seenKeys[ck]; exists {
			if prevHash != payloadHash {
				return false, ErrIdempotencyConflict
			}
			return true, nil
		}
		u, ok := l.usage[tenantID]
		if !ok {
			u = &Usage{TenantID: tenantID}
			l.usage[tenantID] = u
		}
		q := l.quotas[tenantID]
		if q.MaxExecutions > 0 && u.Executions+executions > q.MaxExecutions {
			return false, ErrQuotaExceeded
		}
		if q.MaxCPUMicros > 0 && u.CPUMicros+cpuMicros > q.MaxCPUMicros {
			return false, ErrQuotaExceeded
		}
		u.Executions += executions
		u.CPUMicros += cpuMicros
		u.MemoryByteSeconds += memByteSeconds
		l.seenKeys[ck] = payloadHash
		if err := l.persistLocked(); err != nil {
			// Roll back in-memory mutation if durable write fails.
			u.Executions -= executions
			u.CPUMicros -= cpuMicros
			u.MemoryByteSeconds -= memByteSeconds
			delete(l.seenKeys, ck)
			return false, err
		}
		return false, nil
	}
	u, ok := l.usage[tenantID]
	if !ok {
		u = &Usage{TenantID: tenantID}
		l.usage[tenantID] = u
	}
	q := l.quotas[tenantID]
	if q.MaxExecutions > 0 && u.Executions+executions > q.MaxExecutions {
		return false, ErrQuotaExceeded
	}
	if q.MaxCPUMicros > 0 && u.CPUMicros+cpuMicros > q.MaxCPUMicros {
		return false, ErrQuotaExceeded
	}
	u.Executions += executions
	u.CPUMicros += cpuMicros
	u.MemoryByteSeconds += memByteSeconds
	if err := l.persistLocked(); err != nil {
		u.Executions -= executions
		u.CPUMicros -= cpuMicros
		u.MemoryByteSeconds -= memByteSeconds
		return false, err
	}
	return false, nil
}

// Snapshot returns a copy of the tenant's current metered usage.
func (l *Ledger) Snapshot(tenantID string) Usage {
	l.mu.Lock()
	defer l.mu.Unlock()
	if u, ok := l.usage[tenantID]; ok {
		return *u
	}
	return Usage{TenantID: tenantID}
}

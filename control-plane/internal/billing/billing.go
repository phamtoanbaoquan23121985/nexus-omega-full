// Package billing provides SHA-256 hashed API key management, fail-closed
// per-tenant quota enforcement, and thread-safe usage metering for nexusd.
package billing

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"errors"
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
)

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
	KeyHash   [32]byte  `json:"-"`
	Quota     Quota     `json:"quota"`
	Revoked   bool      `json:"revoked"`
	CreatedAt time.Time `json:"created_at"`
}

// Ledger manages API keys, quotas, and per-tenant usage metering.
// Note: state and idempotency keys are currently in-memory and reset on restart.
type Ledger struct {
	mu       sync.Mutex
	keys     map[string]*KeyRecord // keyed by key ID
	usage    map[string]*Usage     // keyed by tenant ID
	quotas   map[string]Quota      // keyed by tenant ID
	seenKeys map[string]struct{}   // keyed by "tenantID\0idempotencyKey"
}

// NewLedger creates an empty in-memory billing ledger.
func NewLedger() *Ledger {
	return &Ledger{
		keys:     make(map[string]*KeyRecord),
		usage:    make(map[string]*Usage),
		quotas:   make(map[string]Quota),
		seenKeys: make(map[string]struct{}),
	}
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
	return nil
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
	return nil
}

// RecordIdempotent atomically checks idempotencyKey, checks tenant quota, and
// records usage under a single mutex. If idempotencyKey was already applied for
// tenantID, it returns (duplicate=true, err=nil) without double-charging.
func (l *Ledger) RecordIdempotent(tenantID, idempotencyKey string, executions, cpuMicros, memByteSeconds int64) (bool, error) {
	if executions < 0 || cpuMicros < 0 || memByteSeconds < 0 {
		return false, errors.New("usage deltas must be non-negative")
	}

	l.mu.Lock()
	defer l.mu.Unlock()
	if idempotencyKey != "" {
		ck := tenantID + "\x00" + idempotencyKey
		if _, exists := l.seenKeys[ck]; exists {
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
		l.seenKeys[ck] = struct{}{}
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

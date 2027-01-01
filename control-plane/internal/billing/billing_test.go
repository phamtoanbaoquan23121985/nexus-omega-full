package billing

import (
	"errors"
	"sync"
	"testing"
)

func TestIssueAuthenticateAndRevokeKey(t *testing.T) {
	l := NewLedger()
	rec, secret, err := l.IssueKey("tenant-alpha", Quota{MaxExecutions: 10, MaxCPUMicros: 1000})
	if err != nil {
		t.Fatalf("IssueKey failed: %v", err)
	}
	if secret == "" || rec.ID == "" {
		t.Fatal("expected non-empty key ID and secret")
	}

	authed, err := l.Authenticate(secret)
	if err != nil {
		t.Fatalf("Authenticate failed: %v", err)
	}
	if authed.TenantID != "tenant-alpha" {
		t.Fatalf("unexpected tenant: %s", authed.TenantID)
	}

	if _, err := l.Authenticate("nxk_wrong.secret"); !errors.Is(err, ErrInvalidKey) {
		t.Fatalf("expected ErrInvalidKey, got %v", err)
	}

	if err := l.RevokeKey(rec.ID); err != nil {
		t.Fatalf("RevokeKey failed: %v", err)
	}
	if _, err := l.Authenticate(secret); !errors.Is(err, ErrKeyRevoked) {
		t.Fatalf("expected ErrKeyRevoked, got %v", err)
	}
}

func TestQuotaEnforcementFailClosed(t *testing.T) {
	l := NewLedger()
	if _, _, err := l.IssueKey("t1", Quota{MaxExecutions: 2, MaxCPUMicros: 500}); err != nil {
		t.Fatalf("IssueKey failed: %v", err)
	}
	if err := l.Record("t1", 1, 200, 1024); err != nil {
		t.Fatalf("first Record failed: %v", err)
	}
	if err := l.Record("t1", 1, 200, 1024); err != nil {
		t.Fatalf("second Record failed: %v", err)
	}
	if err := l.Record("t1", 1, 10, 0); !errors.Is(err, ErrQuotaExceeded) {
		t.Fatalf("expected ErrQuotaExceeded on 3rd execution, got %v", err)
	}
	snap := l.Snapshot("t1")
	if snap.Executions != 2 || snap.CPUMicros != 400 || snap.MemoryByteSeconds != 2048 {
		t.Fatalf("unexpected snapshot after rejected record: %+v", snap)
	}
}

func TestConcurrentMeteringRaceSafe(t *testing.T) {
	l := NewLedger()
	if _, _, err := l.IssueKey("t-race", Quota{MaxExecutions: 1000, MaxCPUMicros: 1_000_000}); err != nil {
		t.Fatalf("IssueKey failed: %v", err)
	}
	var wg sync.WaitGroup
	for i := 0; i < 50; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if err := l.Record("t-race", 1, 10, 64); err != nil {
				t.Errorf("Record failed: %v", err)
			}
		}()
	}
	wg.Wait()
	snap := l.Snapshot("t-race")
	if snap.Executions != 50 || snap.CPUMicros != 500 || snap.MemoryByteSeconds != 3200 {
		t.Fatalf("unexpected concurrent snapshot: %+v", snap)
	}
}

func TestConcurrentIdempotentRecord(t *testing.T) {
	l := NewLedger()
	if _, _, err := l.IssueKey("t-idem", Quota{MaxExecutions: 1, MaxCPUMicros: 100}); err != nil {
		t.Fatalf("IssueKey failed: %v", err)
	}
	var wg sync.WaitGroup
	for i := 0; i < 50; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := l.RecordIdempotent("t-idem", "evt-001", 1, 100, 1024); err != nil {
				t.Errorf("RecordIdempotent unexpected error: %v", err)
			}
		}()
	}
	wg.Wait()
	snap := l.Snapshot("t-idem")
	if snap.Executions != 1 || snap.CPUMicros != 100 || snap.MemoryByteSeconds != 1024 {
		t.Fatalf("expected exactly one charge for duplicate idempotency key, got %+v", snap)
	}
}

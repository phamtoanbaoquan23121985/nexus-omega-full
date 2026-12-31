package store

import (
	"errors"
	"testing"
)

func TestStoreCRUDAndMonotonicEvents(t *testing.T) {
	dir := t.TempDir()
	s, err := Open(dir)
	if err != nil {
		t.Fatalf("Open failed: %v", err)
	}
	if !s.Ready() {
		t.Fatalf("expected store to be ready")
	}

	u, created, err := s.Create("job-1", "linux-native", []string{"/bin/echo", "hi"}, map[string]string{"A": "1"}, map[string]string{"env": "test"}, "")
	if err != nil {
		t.Fatalf("Create failed: %v", err)
	}
	if !created {
		t.Fatalf("expected created=true")
	}
	if u.State != StateCreated {
		t.Fatalf("expected state created, got %s", u.State)
	}

	got, err := s.Get(u.ID)
	if err != nil {
		t.Fatalf("Get failed: %v", err)
	}
	if got.ID != u.ID || got.Name != "job-1" {
		t.Fatalf("unexpected execution returned: %+v", got)
	}

	if list := s.List(); len(list) != 1 {
		t.Fatalf("expected 1 execution, got %d", len(list))
	}

	u, err = s.Start(u.ID)
	if err != nil {
		t.Fatalf("Start failed: %v", err)
	}
	if u.State != StateRunning {
		t.Fatalf("expected state running, got %s", u.State)
	}

	// Illegal transition: cannot start twice.
	if _, err := s.Start(u.ID); !errors.Is(err, ErrInvalidTransition) {
		t.Fatalf("expected ErrInvalidTransition, got %v", err)
	}

	u, err = s.Terminate(u.ID)
	if err != nil {
		t.Fatalf("Terminate failed: %v", err)
	}
	if u.State != StateStopping {
		t.Fatalf("expected state stopping, got %s", u.State)
	}

	u, err = s.Destroy(u.ID)
	if err != nil {
		t.Fatalf("Destroy failed: %v", err)
	}
	if u.State != StateDestroyed {
		t.Fatalf("expected state destroyed, got %s", u.State)
	}

	events, err := s.Events(u.ID)
	if err != nil {
		t.Fatalf("Events failed: %v", err)
	}
	if len(events) != 4 {
		t.Fatalf("expected 4 events, got %d", len(events))
	}
	for i := 1; i < len(events); i++ {
		if events[i].Seq <= events[i-1].Seq {
			t.Fatalf("events not strictly monotonic: %d <= %d", events[i].Seq, events[i-1].Seq)
		}
	}
}

func TestStoreIdempotencyKey(t *testing.T) {
	dir := t.TempDir()
	s, err := Open(dir)
	if err != nil {
		t.Fatalf("Open failed: %v", err)
	}

	u1, created1, err := s.Create("a", "", []string{"/bin/true"}, nil, nil, "key-123")
	if err != nil || !created1 {
		t.Fatalf("first Create failed: created=%v err=%v", created1, err)
	}
	u2, created2, err := s.Create("b", "", []string{"/bin/false"}, nil, nil, "key-123")
	if err != nil || created2 {
		t.Fatalf("second Create should deduplicate: created=%v err=%v", created2, err)
	}
	if u1.ID != u2.ID {
		t.Fatalf("expected same ID %s, got %s", u1.ID, u2.ID)
	}
}

func TestStoreRestartReconciliationMarksOrphaned(t *testing.T) {
	dir := t.TempDir()
	s1, err := Open(dir)
	if err != nil {
		t.Fatalf("Open s1 failed: %v", err)
	}
	u, _, err := s1.Create("running-job", "linux-native", []string{"/bin/sleep", "60"}, nil, nil, "")
	if err != nil {
		t.Fatalf("Create failed: %v", err)
	}
	if _, err := s1.Start(u.ID); err != nil {
		t.Fatalf("Start failed: %v", err)
	}

	// Simulate daemon restart.
	s2, err := Open(dir)
	if err != nil {
		t.Fatalf("Open s2 failed: %v", err)
	}
	if s2.ReconciledOrphans() != 1 {
		t.Fatalf("expected 1 reconciled orphan, got %d", s2.ReconciledOrphans())
	}
	reloaded, err := s2.Get(u.ID)
	if err != nil {
		t.Fatalf("Get reloaded failed: %v", err)
	}
	if reloaded.State != StateOrphaned {
		t.Fatalf("expected state orphaned after restart, got %s", reloaded.State)
	}
	events, err := s2.Events(u.ID)
	if err != nil {
		t.Fatalf("Events failed: %v", err)
	}
	last := events[len(events)-1]
	if last.Type != "execution.reconciled.orphaned" {
		t.Fatalf("expected execution.reconciled.orphaned event, got %s", last.Type)
	}
}

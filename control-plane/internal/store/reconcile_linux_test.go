//go:build linux

package store

import (
	"os"
	"os/exec"
	"testing"
)

func TestVerifyProcessIdentityRealOSProcess(t *testing.T) {
	bootID, err := ReadBootID()
	if err != nil || bootID == "" {
		t.Fatalf("ReadBootID failed: %v", err)
	}

	// 1. Live process (current test process) -> StatusAlive
	pid := os.Getpid()
	startTime, err := ReadProcStartTime(pid)
	if err != nil || startTime == 0 {
		t.Fatalf("ReadProcStartTime(%d) failed: %v", pid, err)
	}
	if got := VerifyProcessIdentity(pid, bootID, startTime); got != StatusAlive {
		t.Fatalf("expected StatusAlive for self pid %d, got %s", pid, got)
	}

	// 2. PID reuse detection (mismatched startTime) -> StatusPIDReused
	if got := VerifyProcessIdentity(pid, bootID, startTime+99999); got != StatusPIDReused {
		t.Fatalf("expected StatusPIDReused, got %s", got)
	}

	// 3. Boot change detection -> StatusBootChanged
	if got := VerifyProcessIdentity(pid, "00000000-0000-0000-0000-000000000000", startTime); got != StatusBootChanged {
		t.Fatalf("expected StatusBootChanged, got %s", got)
	}

	// 4. Exited child process -> StatusExited
	cmd := exec.Command("true")
	if err := cmd.Start(); err != nil {
		t.Fatalf("start child: %v", err)
	}
	childPID := cmd.Process.Pid
	_ = cmd.Wait()
	if got := VerifyProcessIdentity(childPID, bootID, startTime); got != StatusExited {
		t.Fatalf("expected StatusExited for exited child %d, got %s", childPID, got)
	}

	// 5. Ambiguous input -> StatusAmbiguous
	if got := VerifyProcessIdentity(0, bootID, startTime); got != StatusAmbiguous {
		t.Fatalf("expected StatusAmbiguous for pid 0, got %s", got)
	}
}

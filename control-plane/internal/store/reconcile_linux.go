//go:build linux

package store

import (
	"errors"
	"fmt"
	"os"
	"strconv"
	"strings"
)

// ProcessStatus represents the verified OS-level identity state of a tracked process.
type ProcessStatus string

const (
	StatusAlive            ProcessStatus = "alive"
	StatusExited           ProcessStatus = "exited"
	StatusPIDReused        ProcessStatus = "pid_reused"
	StatusBootChanged      ProcessStatus = "boot_changed"
	StatusPermissionDenied ProcessStatus = "permission_denied"
	StatusAmbiguous        ProcessStatus = "ambiguous"
)

// ReadBootID reads the current Linux kernel boot_id from /proc/sys/kernel/random/boot_id.
func ReadBootID() (string, error) {
	b, err := os.ReadFile("/proc/sys/kernel/random/boot_id")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(b)), nil
}

// ReadProcStartTime reads field 22 (starttime in clock ticks) from /proc/<pid>/stat.
func ReadProcStartTime(pid int) (uint64, error) {
	if pid <= 0 {
		return 0, fmt.Errorf("invalid pid: %d", pid)
	}
	raw, err := os.ReadFile(fmt.Sprintf("/proc/%d/stat", pid))
	if err != nil {
		return 0, err
	}
	// Comm (field 2) is enclosed in parentheses and may contain spaces or ')'.
	idx := strings.LastIndexByte(string(raw), ')')
	if idx < 0 || idx+2 >= len(raw) {
		return 0, fmt.Errorf("malformed /proc/%d/stat", pid)
	}
	fields := strings.Fields(string(raw[idx+2:]))
	// After ')': index 0 is field 3 (state), so field 22 (starttime) is index 19.
	if len(fields) <= 19 {
		return 0, fmt.Errorf("truncated /proc/%d/stat", pid)
	}
	return strconv.ParseUint(fields[19], 10, 64)
}

// VerifyProcessIdentity verifies that pid still refers to the exact process instance
// recorded at spawn time (same boot_id and same /proc/<pid>/stat starttime).
// Ambiguous or permission-denied states are never treated as safe to relaunch.
func VerifyProcessIdentity(pid int, expectedBootID string, expectedStartTime uint64) ProcessStatus {
	if pid <= 0 || expectedBootID == "" || expectedStartTime == 0 {
		return StatusAmbiguous
	}
	curBoot, err := ReadBootID()
	if err != nil {
		return StatusAmbiguous
	}
	if curBoot != expectedBootID {
		return StatusBootChanged
	}
	curStart, err := ReadProcStartTime(pid)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return StatusExited
		}
		if errors.Is(err, os.ErrPermission) {
			return StatusPermissionDenied
		}
		return StatusAmbiguous
	}
	if curStart != expectedStartTime {
		return StatusPIDReused
	}
	return StatusAlive
}

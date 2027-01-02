//go:build windows

package store

import (
	"syscall"
	"unsafe"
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

// ReadProcCreationTime reads the Windows FILETIME CreationTime (100ns intervals since 1601-01-01)
// for the given pid using OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION) + GetProcessTimes.
func ReadProcCreationTime(pid uint32) (uint64, error) {
	if pid == 0 {
		return 0, syscall.EINVAL
	}
	const processQueryLimitedInfo = 0x1000
	h, err := syscall.OpenProcess(processQueryLimitedInfo, false, pid)
	if err != nil {
		return 0, err
	}
	defer syscall.CloseHandle(h)

	var creation, exit, kernel, user syscall.Filetime
	if err := syscall.GetProcessTimes(h, &creation, &exit, &kernel, &user); err != nil {
		return 0, err
	}
	_ = unsafe.Sizeof(creation)
	return (uint64(creation.HighDateTime) << 32) | uint64(creation.LowDateTime), nil
}

// VerifyProcessIdentity verifies that pid still refers to the exact Windows process instance
// recorded at spawn time (matching CreationTime).
func VerifyProcessIdentity(pid uint32, expectedCreationTime uint64) ProcessStatus {
	if pid == 0 || expectedCreationTime == 0 {
		return StatusAmbiguous
	}
	cur, err := ReadProcCreationTime(pid)
	if err != nil {
		if err == syscall.ERROR_ACCESS_DENIED {
			return StatusPermissionDenied
		}
		if err == syscall.Errno(87) {
			return StatusExited
		}
		return StatusAmbiguous
	}
	if cur != expectedCreationTime {
		return StatusPIDReused
	}
	return StatusAlive
}

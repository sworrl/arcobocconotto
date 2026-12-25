//go:build windows

package tray

import (
	"os"
	"syscall"
	"unsafe"
)

var (
	modKernel32    = syscall.NewLazyDLL("kernel32.dll")
	procLockFileEx = modKernel32.NewProc("LockFileEx")
	procUnlockFileEx = modKernel32.NewProc("UnlockFileEx")
)

func lockFileNonBlocking(f *os.File) error {
	var ol syscall.Overlapped
	// LOCKFILE_EXCLUSIVE_LOCK (0x02) | LOCKFILE_FAIL_IMMEDIATELY (0x01) = 0x03
	r, _, err := procLockFileEx.Call(f.Fd(), 0x03, 0, 1, 0, uintptr(unsafe.Pointer(&ol)))
	if r == 0 {
		return err
	}
	return nil
}

func unlockFile(f *os.File) error {
	var ol syscall.Overlapped
	r, _, err := procUnlockFileEx.Call(f.Fd(), 0, 1, 0, uintptr(unsafe.Pointer(&ol)))
	if r == 0 {
		return err
	}
	return nil
}

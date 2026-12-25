//go:build windows

package tray

import (
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows/registry"
)

var (
	modUser32 = syscall.NewLazyDLL("user32.dll")
	modDwmapi = syscall.NewLazyDLL("dwmapi.dll")

	procGetProcAddress           = modKernel32.NewProc("GetProcAddress")
	procGetTickCount64           = modKernel32.NewProc("GetTickCount64")
	procGetConsoleWindow         = modKernel32.NewProc("GetConsoleWindow")
	procFreeConsole              = modKernel32.NewProc("FreeConsole")
	procFindWindowExW            = modUser32.NewProc("FindWindowExW")
	procGetWindowThreadProcessId = modUser32.NewProc("GetWindowThreadProcessId")
	procPostMessageW             = modUser32.NewProc("PostMessageW")
	procRegisterWindowMessageW   = modUser32.NewProc("RegisterWindowMessageW")
	procSetForegroundWindow      = modUser32.NewProc("SetForegroundWindow")
	procShowWindow               = modUser32.NewProc("ShowWindow")
	procDwmSetWindowAttribute    = modDwmapi.NewProc("DwmSetWindowAttribute")

	uxthemeHandle              syscall.Handle
	addrSetPreferredAppMode    uintptr
	addrAllowDarkModeForWindow uintptr
	addrFlushMenuThemes        uintptr
	addrShouldSystemUseDark    uintptr

	themeInitOnce bool
	lastThemeDark int = -1
)

const (
	// Win10 1903+ / Win11 PreferredAppMode enum (uxtheme.dll ordinal 135)
	preferredAppModeDefault    uintptr = 0
	preferredAppModeAllowDark  uintptr = 1
	preferredAppModeForceDark  uintptr = 2
	preferredAppModeForceLight uintptr = 3

	dwmwaUseImmersiveDarkMode uintptr = 20

	wmSystrayCallback uintptr = 0x0401 // WM_USER + 1 in fyne.io/systray
	wmRButtonUp       uintptr = 0x0205
)

func getUxthemeOrdinal(h syscall.Handle, ordinal uintptr) uintptr {
	addr, _, _ := procGetProcAddress.Call(uintptr(h), ordinal)
	return addr
}

func ensureUxthemeOrdinals() {
	if themeInitOnce {
		return
	}
	themeInitOnce = true
	h, err := syscall.LoadLibrary("uxtheme.dll")
	if err != nil {
		return
	}
	uxthemeHandle = h
	// Undocumented Windows 10 1903+ / Windows 11 dark-mode ordinals in uxtheme.dll
	// must be resolved via MAKEINTRESOURCEA(ordinal) (integer uintptr), NOT "#135" string:
	//   133: AllowDarkModeForWindow(HWND, bool)
	//   135: SetPreferredAppMode(PreferredAppMode)
	//   136: FlushMenuThemes()
	//   138: ShouldSystemUseDarkMode()
	addrAllowDarkModeForWindow = getUxthemeOrdinal(h, 133)
	addrSetPreferredAppMode = getUxthemeOrdinal(h, 135)
	addrFlushMenuThemes = getUxthemeOrdinal(h, 136)
	addrShouldSystemUseDark = getUxthemeOrdinal(h, 138)
}

// isWindowsDarkTheme queries the Windows Personalize registry key for the user's
// system/app dark theme setting, falling back to uxtheme ShouldSystemUseDarkMode.
func isWindowsDarkTheme() bool {
	k, err := registry.OpenKey(
		registry.CURRENT_USER,
		`Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`,
		registry.QUERY_VALUE,
	)
	if err == nil {
		defer k.Close()
		if val, _, err := k.GetIntegerValue("SystemUsesLightTheme"); err == nil {
			return val == 0
		}
		if val, _, err := k.GetIntegerValue("AppsUseLightTheme"); err == nil {
			return val == 0
		}
	}
	ensureUxthemeOrdinals()
	if addrShouldSystemUseDark != 0 {
		r, _, _ := syscall.SyscallN(addrShouldSystemUseDark)
		return byte(r) != 0
	}
	return true
}

func findSystrayWindowByPID(targetPID uint32) uintptr {
	className, err := syscall.UTF16PtrFromString("SystrayClass")
	if err != nil {
		return 0
	}
	var hwnd uintptr
	for {
		ret, _, _ := procFindWindowExW.Call(0, hwnd, uintptr(unsafe.Pointer(className)), 0)
		if ret == 0 {
			break
		}
		hwnd = ret
		var pid uint32
		procGetWindowThreadProcessId.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
		if targetPID == 0 || pid == targetPID {
			return hwnd
		}
	}
	return 0
}

// findOwnSystrayWindow locates the hidden "SystrayClass" window created by fyne.io/systray
// in the current process so AllowDarkModeForWindow and DWM immersive dark mode can be applied.
func findOwnSystrayWindow() uintptr {
	return findSystrayWindowByPID(uint32(os.Getpid()))
}

// popupExistingTrayMenu finds an already-running rgb-tray SystrayClass window and posts
// WM_RBUTTONUP to its tray callback so launching from the Start Menu immediately pops open the menu.
func popupExistingTrayMenu() bool {
	lockPath := filepath.Join(os.TempDir(), "arcobocconotto-tray.lock")
	var targetPID uint32
	if data, err := os.ReadFile(lockPath); err == nil {
		if p, err := strconv.Atoi(strings.TrimSpace(string(data))); err == nil && p > 0 {
			targetPID = uint32(p)
		}
	}
	hwnd := findSystrayWindowByPID(targetPID)
	if hwnd == 0 && targetPID != 0 {
		hwnd = findSystrayWindowByPID(0)
	}
	if hwnd == 0 {
		return false
	}
	procSetForegroundWindow.Call(hwnd)
	procPostMessageW.Call(hwnd, wmSystrayCallback, 0, wmRButtonUp)
	return true
}

// popupOwnTrayMenu pops open the current process's tray menu shortly after startup
// when launched with --show from the Windows Start Menu.
func popupOwnTrayMenu() {
	time.Sleep(250 * time.Millisecond)
	hwnd := findOwnSystrayWindow()
	if hwnd != 0 {
		procSetForegroundWindow.Call(hwnd)
		procPostMessageW.Call(hwnd, wmSystrayCallback, 0, wmRButtonUp)
	}
}

// ensureDaemonRunning ensures arcobocconotto.exe (HTTP API & effects engine on 127.0.0.1:8000)
// is running alongside rgb-tray.exe when launched from the Start Menu or watchdog.
func ensureDaemonRunning() {
	conn, err := net.DialTimeout("tcp", "127.0.0.1:8000", 250*time.Millisecond)
	if err == nil {
		_ = conn.Close()
		return
	}
	exePath, err := os.Executable()
	if err != nil {
		return
	}
	dir := filepath.Dir(exePath)
	candidates := []string{
		filepath.Join(dir, "arcobocconotto.exe"),
	}
	if localAppData := os.Getenv("LOCALAPPDATA"); localAppData != "" {
		candidates = append(candidates, filepath.Join(localAppData, "Arcobocconotto", "arcobocconotto.exe"))
	}
	for _, c := range candidates {
		if _, err := os.Stat(c); err == nil {
			cmd := exec.Command(c)
			cmd.Dir = filepath.Dir(c)
			cmd.SysProcAttr = &syscall.SysProcAttr{CreationFlags: 0x08000000} // CREATE_NO_WINDOW
			_ = cmd.Start()
			return
		}
	}
}

func isExplorerTrayReady() bool {
	shellClass, err := syscall.UTF16PtrFromString("Shell_TrayWnd")
	if err != nil {
		return false
	}
	shellHwnd, _, _ := procFindWindowExW.Call(0, 0, uintptr(unsafe.Pointer(shellClass)), 0)
	if shellHwnd == 0 {
		return false
	}
	notifyClass, err := syscall.UTF16PtrFromString("TrayNotifyWnd")
	if err != nil {
		return true
	}
	notifyHwnd, _, _ := procFindWindowExW.Call(shellHwnd, 0, uintptr(unsafe.Pointer(notifyClass)), 0)
	return notifyHwnd != 0
}

// waitForSystemTrayReady waits for Windows Explorer (Shell_TrayWnd + TrayNotifyWnd) to finish
// initializing on boot/logon before fyne.io/systray calls Shell_NotifyIconW(NIM_ADD).
// Without this wait, launching rgb-tray.exe via TaskLogonTrigger 1s before explorer.exe starts
// causes Shell_NotifyIconW(NIM_ADD) to fail and fyne.io/systray to abort registerSystray().
func waitForSystemTrayReady() {
	waited := false
	deadline := time.Now().Add(45 * time.Second)
	for !isExplorerTrayReady() && time.Now().Before(deadline) {
		waited = true
		time.Sleep(250 * time.Millisecond)
	}
	uptimeMs, _, _ := procGetTickCount64.Call()
	if waited {
		time.Sleep(2500 * time.Millisecond)
	} else if uptimeMs > 0 && uptimeMs < 90000 {
		time.Sleep(1500 * time.Millisecond)
	}
}

// reassertSystemTrayIcon posts TaskbarCreated to our SystrayClass window so fyne.io/systray
// re-issues Shell_NotifyIconW(NIM_ADD) in case Windows 11 Explorer recreated the taskbar during logon.
func reassertSystemTrayIcon() {
	hwnd := findOwnSystrayWindow()
	if hwnd == 0 {
		return
	}
	msgName, err := syscall.UTF16PtrFromString("TaskbarCreated")
	if err != nil {
		return
	}
	wmTaskbarCreated, _, _ := procRegisterWindowMessageW.Call(uintptr(unsafe.Pointer(msgName)))
	if wmTaskbarCreated != 0 {
		procPostMessageW.Call(hwnd, wmTaskbarCreated, 0, 0)
	}
}

// respawnSelfTray spawns a fresh rgb-tray.exe process if fyne.io/systray failed early logon registration.
func respawnSelfTray() {
	exePath, err := os.Executable()
	if err != nil {
		return
	}
	args := os.Args[1:]
	if len(args) == 0 {
		args = []string{"tray", "--foreground"}
	}
	cmd := exec.Command(exePath, args...)
	cmd.Dir = filepath.Dir(exePath)
	cmd.SysProcAttr = &syscall.SysProcAttr{CreationFlags: 0x08000000} // CREATE_NO_WINDOW
	_ = cmd.Start()
}

func openURLOrFile(target string) {
	cmd := exec.Command("rundll32", "url.dll,FileProtocolHandler", target)
	cmd.SysProcAttr = &syscall.SysProcAttr{CreationFlags: 0x08000000}
	_ = cmd.Start()
}

// initSystemTheme hides any inherited console window for tray mode and initializes Win32 popup theming.
func initSystemTheme() {
	if os.Getenv("ARCO_SHOW_CONSOLE") == "" {
		if hwnd, _, _ := procGetConsoleWindow.Call(); hwnd != 0 {
			procShowWindow.Call(hwnd, 0)
			procFreeConsole.Call()
		}
	}
	ensureUxthemeOrdinals()
	syncSystemTheme(true)
}

// syncSystemTheme synchronizes the Win32 popup menu theme (TrackPopupMenu / #32768)
// with the current Windows system dark/light theme.
func syncSystemTheme(force bool) {
	ensureUxthemeOrdinals()
	dark := isWindowsDarkTheme()
	darkInt := 0
	if dark {
		darkInt = 1
	}
	if !force && darkInt == lastThemeDark {
		return
	}

	if addrSetPreferredAppMode != 0 {
		mode := preferredAppModeForceLight
		if dark {
			mode = preferredAppModeForceDark
		}
		syscall.SyscallN(addrSetPreferredAppMode, mode)
	}

	hwnd := findOwnSystrayWindow()
	if hwnd != 0 {
		if addrAllowDarkModeForWindow != 0 {
			var allow uintptr
			if dark {
				allow = 1
			}
			syscall.SyscallN(addrAllowDarkModeForWindow, hwnd, allow)
		}
		val := int32(darkInt)
		procDwmSetWindowAttribute.Call(hwnd, dwmwaUseImmersiveDarkMode, uintptr(unsafe.Pointer(&val)), 4)
	}

	if addrFlushMenuThemes != 0 {
		syscall.SyscallN(addrFlushMenuThemes)
	}

	if hwnd != 0 || force {
		lastThemeDark = darkInt
		fmt.Printf("[tray] Windows popup menu theme synced (dark=%v, hwnd=0x%x, fn135=0x%x, fn133=0x%x, fn136=0x%x)\n",
			dark, hwnd, addrSetPreferredAppMode, addrAllowDarkModeForWindow, addrFlushMenuThemes)
	}
}

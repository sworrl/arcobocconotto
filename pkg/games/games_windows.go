//go:build windows

package games

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"unicode/utf16"
	"unsafe"
)

var (
	modAdvapi32                  = syscall.NewLazyDLL("advapi32.dll")
	procRegOpenKeyExW            = modAdvapi32.NewProc("RegOpenKeyExW")
	procRegEnumKeyExW            = modAdvapi32.NewProc("RegEnumKeyExW")
	procRegQueryValueExW         = modAdvapi32.NewProc("RegQueryValueExW")
	procRegCloseKey              = modAdvapi32.NewProc("RegCloseKey")
	modKernel32                  = syscall.NewLazyDLL("kernel32.dll")
	procGetLogicalDrives         = modKernel32.NewProc("GetLogicalDrives")
	procGetDriveTypeW            = modKernel32.NewProc("GetDriveTypeW")
	procCreateToolhelp32Snapshot = modKernel32.NewProc("CreateToolhelp32Snapshot")
	procProcess32FirstW          = modKernel32.NewProc("Process32FirstW")
	procProcess32NextW           = modKernel32.NewProc("Process32NextW")
	procOpenProcess              = modKernel32.NewProc("OpenProcess")
	procQueryFullProcessImageW   = modKernel32.NewProc("QueryFullProcessImageNameW")
	procReadProcessMemory        = modKernel32.NewProc("ReadProcessMemory")
	procCloseHandle              = modKernel32.NewProc("CloseHandle")
	modNtdll                     = syscall.NewLazyDLL("ntdll.dll")
	procNtQueryInformationProc   = modNtdll.NewProc("NtQueryInformationProcess")
	modUser32                    = syscall.NewLazyDLL("user32.dll")
	procGetForegroundWindow      = modUser32.NewProc("GetForegroundWindow")
	procGetWindowThreadProcessId = modUser32.NewProc("GetWindowThreadProcessId")
	procGetWindowTextW           = modUser32.NewProc("GetWindowTextW")
	procIsWindowVisible          = modUser32.NewProc("IsWindowVisible")
	procEnumWindows              = modUser32.NewProc("EnumWindows")
)

const (
	hkeyClassesRoot                = uintptr(0x80000000)
	hkeyCurrentUser                = uintptr(0x80000001)
	hkeyLocalMachine               = uintptr(0x80000002)
	keyRead                        = 0x20019
	th32csSnapProcess              = 0x00000002
	processQueryLimitedInformation = 0x1000
	processVMRead                  = 0x0010
	driveRemovable                 = 2
	driveFixed                     = 3
	driveRemote                    = 4
)

type processEntry32W struct {
	Size            uint32
	CntUsage        uint32
	ProcessID       uint32
	DefaultHeapID   uintptr
	ModuleID        uint32
	Threads         uint32
	ParentProcessID uint32
	PriClassBase    int32
	Flags           uint32
	ExeFile         [260]uint16
}

func listAvailableDrives() []string {
	mask, _, _ := procGetLogicalDrives.Call()
	var drives []string
	for i := 2; i < 26; i++ { // Skip A:\ and B:\ floppy slots
		if (mask & (1 << uint(i))) != 0 {
			root := string(rune('A'+i)) + `:\`
			p, _ := syscall.UTF16PtrFromString(root)
			dt, _, _ := procGetDriveTypeW.Call(uintptr(unsafe.Pointer(p)))
			if dt == driveFixed || dt == driveRemote || dt == driveRemovable {
				drives = append(drives, root)
			}
		}
	}
	return drives
}

func regReadString(hKey uintptr, name string) string {
	valName, err := syscall.UTF16PtrFromString(name)
	if err != nil {
		return ""
	}
	var valType uint32
	var buf [1024]uint16
	dataLen := uint32(len(buf) * 2)
	r0, _, _ := procRegQueryValueExW.Call(
		hKey,
		uintptr(unsafe.Pointer(valName)),
		0,
		uintptr(unsafe.Pointer(&valType)),
		uintptr(unsafe.Pointer(&buf[0])),
		uintptr(unsafe.Pointer(&dataLen)),
	)
	if r0 != 0 || (valType != 1 && valType != 2) || dataLen < 2 {
		return ""
	}
	n := int(dataLen / 2)
	if n > len(buf) {
		n = len(buf)
	}
	return strings.TrimRight(syscall.UTF16ToString(buf[:n]), "\x00 ")
}

func regReadDWORD(hKey uintptr, name string) (uint32, bool) {
	valName, err := syscall.UTF16PtrFromString(name)
	if err != nil {
		return 0, false
	}
	var valType uint32
	var val uint32
	dataLen := uint32(4)
	r0, _, _ := procRegQueryValueExW.Call(
		hKey,
		uintptr(unsafe.Pointer(valName)),
		0,
		uintptr(unsafe.Pointer(&valType)),
		uintptr(unsafe.Pointer(&val)),
		uintptr(unsafe.Pointer(&dataLen)),
	)
	return val, r0 == 0 && valType == 4
}

func readSteamRunningAppIDRegistry() string {
	subKey, _ := syscall.UTF16PtrFromString(`Software\Valve\Steam`)
	var hKey uintptr
	r0, _, _ := procRegOpenKeyExW.Call(hkeyCurrentUser, uintptr(unsafe.Pointer(subKey)), 0, keyRead, uintptr(unsafe.Pointer(&hKey)))
	if r0 != 0 || hKey == 0 {
		return ""
	}
	defer procRegCloseKey.Call(hKey)

	appID, ok := regReadDWORD(hKey, "RunningAppID")
	if !ok || appID == 0 {
		return ""
	}
	appIDStr := strconv.FormatUint(uint64(appID), 10)
	if ignoredSteamAppIDs[appIDStr] {
		return ""
	}
	return appIDStr
}

func queryProcessFullImagePath(pid uint32) string {
	hProc, _, _ := procOpenProcess.Call(processQueryLimitedInformation, 0, uintptr(pid))
	if hProc == 0 {
		return ""
	}
	defer procCloseHandle.Call(hProc)

	var buf [1024]uint16
	size := uint32(len(buf))
	r0, _, _ := procQueryFullProcessImageW.Call(hProc, 0, uintptr(unsafe.Pointer(&buf[0])), uintptr(unsafe.Pointer(&size)))
	if r0 == 0 || size == 0 {
		return ""
	}
	return syscall.UTF16ToString(buf[:size])
}

type processBasicInformation64 struct {
	Reserved1       uintptr
	PebBaseAddress  uintptr
	Reserved2       [2]uintptr
	UniqueProcessId uintptr
	Reserved3       uintptr
}

type unicodeString64 struct {
	Length        uint16
	MaximumLength uint16
	Pad           uint32
	Buffer        uint64
}

// queryProcessCommandLineWindows reads another process's PEB CommandLine via NtQueryInformationProcess + ReadProcessMemory.
// Safe and fast for matching active ROM paths passed to RetroArch, Dolphin, PCSX2, ES-DE, or DOSBox.
func queryProcessCommandLineWindows(pid uint32) string {
	hProc, _, _ := procOpenProcess.Call(processQueryLimitedInformation|processVMRead, 0, uintptr(pid))
	if hProc == 0 {
		return ""
	}
	defer procCloseHandle.Call(hProc)

	var pbi processBasicInformation64
	var retLen uint32
	status, _, _ := procNtQueryInformationProc.Call(
		hProc,
		0,
		uintptr(unsafe.Pointer(&pbi)),
		unsafe.Sizeof(pbi),
		uintptr(unsafe.Pointer(&retLen)),
	)
	if status != 0 || pbi.PebBaseAddress == 0 {
		return ""
	}

	var procParamsPtr uint64
	var readBytes uintptr
	r0, _, _ := procReadProcessMemory.Call(
		hProc,
		pbi.PebBaseAddress+0x20, // PEB.ProcessParameters on x64 Windows
		uintptr(unsafe.Pointer(&procParamsPtr)),
		8,
		uintptr(unsafe.Pointer(&readBytes)),
	)
	if r0 == 0 || procParamsPtr == 0 {
		return ""
	}

	var cmdUS unicodeString64
	r1, _, _ := procReadProcessMemory.Call(
		hProc,
		uintptr(procParamsPtr+0x70), // RTL_USER_PROCESS_PARAMETERS.CommandLine
		uintptr(unsafe.Pointer(&cmdUS)),
		unsafe.Sizeof(cmdUS),
		uintptr(unsafe.Pointer(&readBytes)),
	)
	if r1 == 0 || cmdUS.Length == 0 || cmdUS.Buffer == 0 || cmdUS.Length > 4096 {
		return ""
	}

	u16 := make([]uint16, cmdUS.Length/2)
	r2, _, _ := procReadProcessMemory.Call(
		hProc,
		uintptr(cmdUS.Buffer),
		uintptr(unsafe.Pointer(&u16[0])),
		uintptr(cmdUS.Length),
		uintptr(unsafe.Pointer(&readBytes)),
	)
	if r2 == 0 {
		return ""
	}
	return syscall.UTF16ToString(u16)
}

type winWindowInfo struct {
	hwnd  uintptr
	pid   uint32
	title string
}

func getWindowTitleText(hwnd uintptr) string {
	var buf [512]uint16
	n, _, _ := procGetWindowTextW.Call(hwnd, uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)))
	if n == 0 {
		return ""
	}
	return strings.TrimSpace(syscall.UTF16ToString(buf[:n]))
}

func enumerateVisibleWindows() []winWindowInfo {
	var list []winWindowInfo
	cb := syscall.NewCallback(func(hwnd uintptr, _ uintptr) uintptr {
		vis, _, _ := procIsWindowVisible.Call(hwnd)
		if vis == 0 {
			return 1
		}
		title := getWindowTitleText(hwnd)
		if title == "" {
			return 1
		}
		var pid uint32
		_, _, _ = procGetWindowThreadProcessId.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
		if pid > 4 {
			list = append(list, winWindowInfo{hwnd: hwnd, pid: pid, title: title})
		}
		return 1
	})
	_, _, _ = procEnumWindows.Call(cb, 0)
	return list
}

func extractROMPathFromCommandLine(cmd string) string {
	lower := strings.ToLower(cmd)
	romExts := []string{
		".rvz", ".gcz", ".gcm", ".wbfs", ".iso", ".chd", ".cso", ".pbp",
		".nsp", ".xci", ".wux", ".wud", ".rpx", ".3ds", ".cia", ".cxi",
		".nds", ".gba", ".gbc", ".gb", ".n64", ".z64", ".v64", ".sfc",
		".smc", ".nes", ".unf", ".smd", ".gen", ".md", ".gg", ".sms",
		".a26", ".a78", ".cue", ".bin", ".zip", ".7z", ".wad", ".pk3",
	}
	// Check quoted arguments first, then space-separated tokens
	for _, seg := range strings.Split(cmd, `"`) {
		trim := strings.TrimSpace(seg)
		trimLower := strings.ToLower(trim)
		for _, ext := range romExts {
			if strings.HasSuffix(trimLower, ext) {
				return trim
			}
		}
	}
	for _, tok := range strings.Fields(cmd) {
		tokLower := strings.ToLower(tok)
		for _, ext := range romExts {
			if strings.HasSuffix(tokLower, ext) && !strings.Contains(lower, "--help") {
				return tok
			}
		}
	}
	return ""
}

func extractCoreFromCommandLine(cmd string) string {
	for _, seg := range strings.Fields(strings.ReplaceAll(cmd, `"`, " ")) {
		low := strings.ToLower(seg)
		if strings.Contains(low, "_libretro") {
			return seg
		}
	}
	return ""
}

func parseEmulatorWindowTitle(emu *emulatorSpec, title string) (romTitle, systemHint string) {
	systemHint = emu.SystemHint
	// Common emulator title formats:
	// - "RetroArch mGBA 0.10.3 - Pokemon - Emerald Version (USA, Europe)"
	// - "RetroArch Beetle PSX HW 0.9.44.1 | Castlevania - Symphony of the Night"
	// - "Dolphin 2409 | GZLE01 | The Legend of Zelda: The Wind Waker (USA)"
	// - "PCSX2 v2.0.0 | Armored Core: Last Raven"
	// - "FPS: 60.0 | Vulkan | Gran Turismo 6 [BCUS98296]"
	// - "Cemu 2.0-90 [Title: Mario Kart 8]"
	// - "PPSSPP v1.17.1 - ULUS10272 : Crisis Core - Final Fantasy VII"
	// - "ES-DE 3.1.0"
	clean := strings.TrimSpace(title)
	if clean == "" {
		return "", systemHint
	}
	lower := strings.ToLower(clean)

	// Skip menus/launchers when no game is loaded
	if lower == "emulationstation-de" || strings.HasPrefix(lower, "es-de") ||
		lower == "retroarch" || lower == "rpcs3" || lower == "pcsx2" ||
		lower == "dolphin" || strings.HasPrefix(lower, "dolphin ") && !strings.Contains(clean, "|") ||
		strings.Contains(lower, "no game loaded") || strings.Contains(lower, "settings") {
		if strings.HasPrefix(lower, "retroarch ") && (strings.Contains(lower, " - ") || strings.Contains(lower, "|")) {
			// Fall through to parse RetroArch game title
		} else {
			return "", systemHint
		}
	}

	if strings.Contains(lower, "[title:") {
		idx := strings.Index(lower, "[title:")
		rest := clean[idx+7:]
		if end := strings.Index(rest, "]"); end > 0 {
			return cleanROMTitle(rest[:end]), systemHint
		}
	}

	if strings.Contains(clean, "|") {
		parts := strings.Split(clean, "|")
		// Look at the right-most substantive part (ignore FPS/API/Region tags or tiny ID codes)
		for i := len(parts) - 1; i >= 0; i-- {
			p := strings.TrimSpace(parts[i])
			pLow := strings.ToLower(p)
			if p == "" || strings.HasPrefix(pLow, "fps:") || pLow == "vulkan" || pLow == "opengl" ||
				pLow == "d3d11" || pLow == "d3d12" || pLow == "jit" || strings.HasPrefix(pLow, "dolphin") ||
				strings.HasPrefix(pLow, "duckstation") || strings.HasPrefix(pLow, "pcsx2") || strings.HasPrefix(pLow, "rpcs3") {
				continue
			}
			// Skip bare 6-char GameID like "GZLE01" or "SLUS-21240" if a longer name exists
			if len(p) <= 10 && !strings.Contains(p, " ") && i > 0 {
				continue
			}
			return cleanROMTitle(p), systemHint
		}
	}

	if strings.HasPrefix(lower, "retroarch ") {
		if idx := strings.Index(clean, " - "); idx > 0 {
			left := strings.TrimSpace(clean[len("retroarch "):idx])
			right := strings.TrimSpace(clean[idx+3:])
			if left != "" {
				sys := inferSystemFromCoreOrPath(left, right, systemHint)
				if sys != "" {
					systemHint = sys
				}
			}
			if right != "" && !strings.EqualFold(right, "no core") {
				return cleanROMTitle(right), systemHint
			}
		}
	}

	if emu.ID == "emu_ppsspp" || emu.ID == "emu_rpcs3" {
		if idx := strings.Index(clean, " : "); idx > 0 {
			return cleanROMTitle(clean[idx+3:]), systemHint
		}
	}
	return "", systemHint
}

func (m *Manager) detectActiveGameProcessWindows() *detectedProc {
	m.mu.RLock()
	profiles := make([]GameProfile, 0, len(m.cfg.Profiles))
	byID := make(map[string]GameProfile, len(m.cfg.Profiles))
	for id, p := range m.cfg.Profiles {
		profiles = append(profiles, p)
		byID[id] = p
	}
	m.mu.RUnlock()

	snap, _, _ := procCreateToolhelp32Snapshot.Call(th32csSnapProcess, 0)
	if snap == 0 || snap == ^uintptr(0) {
		return nil
	}
	defer procCloseHandle.Call(snap)

	type procRec struct {
		pid  uint32
		exe  string
		path string
	}
	var runningProcs []procRec
	var pe processEntry32W
	pe.Size = uint32(unsafe.Sizeof(pe))
	if r0, _, _ := procProcess32FirstW.Call(snap, uintptr(unsafe.Pointer(&pe))); r0 != 0 {
		for {
			if pe.ProcessID > 4 {
				exeName := syscall.UTF16ToString(pe.ExeFile[:])
				if exeName != "" {
					runningProcs = append(runningProcs, procRec{
						pid: pe.ProcessID,
						exe: exeName,
					})
				}
			}
			pe.Size = uint32(unsafe.Sizeof(pe))
			if rN, _, _ := procProcess32NextW.Call(snap, uintptr(unsafe.Pointer(&pe))); rN == 0 {
				break
			}
		}
	}

	winByPID := make(map[uint32]string)
	for _, w := range enumerateVisibleWindows() {
		if _, exists := winByPID[w.pid]; !exists || len(w.title) > len(winByPID[w.pid]) {
			winByPID[w.pid] = w.title
		}
	}

	// 1. Check active standalone / libretro Emulators FIRST (except ES-DE frontend checked right after)
	var esdeProc *procRec
	for i := range runningProcs {
		pr := &runningProcs[i]
		emu := findEmulatorByExe(pr.exe)
		if emu == nil {
			continue
		}
		if emu.ID == "emu_esde" {
			esdeProc = pr
			continue
		}
		cmd := queryProcessCommandLineWindows(pr.pid)
		romPath := extractROMPathFromCommandLine(cmd)
		corePath := extractCoreFromCommandLine(cmd)
		winTitle := winByPID[pr.pid]

		var romTitle, sysHint string
		if romPath != "" {
			sysHint = inferSystemFromCoreOrPath(corePath, romPath, emu.SystemHint)
			stem := strings.TrimSuffix(filepath.Base(strings.ReplaceAll(romPath, "\\", "/")), filepath.Ext(romPath))
			if matched := m.lookupROMByStem(stem, sysHint); matched != nil {
				return &detectedProc{
					pid:           int(pr.pid),
					procName:      pr.exe,
					platform:      matched.System,
					kind:          "game",
					category:      "Retro & Emulation",
					gameTitle:     matched.Name,
					exeBase:       pr.exe,
					consoleSystem: matched.SystemName,
					emulatorName:  emu.Name,
					romName:       matched.Name,
				}
			}
			romTitle = cleanROMTitle(romPath)
		}
		if romTitle == "" && winTitle != "" {
			romTitle, sysHint = parseEmulatorWindowTitle(emu, winTitle)
			if sysHint == "" {
				sysHint = inferSystemFromCoreOrPath(corePath, romTitle, emu.Platform)
			}
			if romTitle != "" {
				if matched := m.lookupROMByStem(romTitle, sysHint); matched != nil {
					return &detectedProc{
						pid:           int(pr.pid),
						procName:      pr.exe,
						platform:      matched.System,
						kind:          "game",
						category:      "Retro & Emulation",
						gameTitle:     matched.Name,
						exeBase:       pr.exe,
						consoleSystem: matched.SystemName,
						emulatorName:  emu.Name,
						romName:       matched.Name,
					}
				}
			}
		}
		if romTitle != "" {
			if sysHint == "" {
				sysHint = emu.Platform
			}
			return &detectedProc{
				pid:           int(pr.pid),
				procName:      pr.exe,
				platform:      sysHint,
				kind:          "game",
				category:      "Retro & Emulation",
				gameTitle:     romTitle,
				exeBase:       pr.exe,
				consoleSystem: displayNameForEmuSystem(sysHint),
				emulatorName:  emu.Name,
				romName:       romTitle,
			}
		}

		// Emulator open at menu without a game loaded yet -> return the emulator's own bespoke profile
		if prof, ok := byID[emu.ID]; ok {
			if !prof.Enabled {
				continue
			}
			pCopy := prof
			return &detectedProc{
				pid:          int(pr.pid),
				procName:     pr.exe,
				platform:     prof.Platform,
				kind:         "emulator",
				category:     "Retro & Emulation",
				gameTitle:    prof.Name,
				exeBase:      pr.exe,
				emulatorName: emu.Name,
				matchedProf:  &pCopy,
			}
		}
	}

	// 2. Check ES-DE Frontend if running (while browsing your retro collection!)
	if esdeProc != nil {
		if prof, ok := byID["emu_esde"]; ok && prof.Enabled {
			pCopy := prof
			return &detectedProc{
				pid:          int(esdeProc.pid),
				procName:     esdeProc.exe,
				platform:     "esde",
				kind:         "emulator",
				category:     "Retro & Emulation",
				gameTitle:    prof.Name,
				exeBase:      esdeProc.exe,
				emulatorName: prof.Name,
				matchedProf:  &pCopy,
			}
		}
	}

	// 3. Check Steam's live HKCU\Software\Valve\Steam\RunningAppID registry key
	if appID := readSteamRunningAppIDRegistry(); appID != "" {
		id := "steam_" + appID
		if p, ok := byID[id]; ok {
			if p.Enabled && p.Kind != "app" {
				pCopy := p
				return &detectedProc{
					pid:         0,
					procName:    "steam_app_" + appID,
					platform:    "steam",
					kind:        "game",
					category:    p.Category,
					steamAppID:  appID,
					gameTitle:   p.Name,
					installDir:  p.InstallDir,
					matchedProf: &pCopy,
				}
			}
		} else {
			title, installDir := m.lookupSteamGameInfo(appID, "")
			return &detectedProc{
				pid:        0,
				procName:   "steam_app_" + appID,
				platform:   "steam",
				kind:       "game",
				steamAppID: appID,
				gameTitle:  title,
				installDir: installDir,
			}
		}
	}

	// 4. Match explicit Game profiles (EA Games, Standalone Ship of Harkinian, Epic, GOG, Steam .exes)
	for i := range runningProcs {
		pr := &runningProcs[i]
		exeLower := strings.ToLower(pr.exe)
		if exeLower == "" || isCommonSystemProcess(strings.TrimSuffix(exeLower, ".exe")) || ignoredWineProcesses[exeLower] || isBackgroundWallpaperExe(exeLower) {
			continue
		}
		for j := range profiles {
			p := &profiles[j]
			if !p.Enabled || (p.Kind != "game" && p.Kind != "" && p.Kind != "emulator") {
				continue
			}
			for _, profExe := range p.Executables {
				profExeLower := strings.ToLower(profExe)
				if profExeLower != "" && (exeLower == profExeLower || strings.TrimSuffix(exeLower, ".exe") == strings.TrimSuffix(profExeLower, ".exe")) {
					pCopy := *p
					return &detectedProc{
						pid:         int(pr.pid),
						procName:    pr.exe,
						platform:    p.Platform,
						kind:        "game",
						category:    p.Category,
						steamAppID:  p.SteamAppID,
						gameTitle:   p.Name,
						exeBase:     pr.exe,
						installDir:  p.InstallDir,
						matchedProf: &pCopy,
					}
				}
			}
		}

		fullPath := queryProcessFullImagePath(pr.pid)
		if fullPath != "" {
			fullLower := strings.ToLower(filepath.ToSlash(fullPath))
			if strings.Contains(fullLower, "/steamapps/common/") || strings.Contains(fullLower, "/ea games/") {
				for j := range profiles {
					p := &profiles[j]
					if !p.Enabled || p.InstallDir == "" {
						continue
					}
					instNorm := strings.ToLower(filepath.ToSlash(p.InstallDir))
					if strings.HasPrefix(fullLower, instNorm+"/") {
						pCopy := *p
						return &detectedProc{
							pid:         int(pr.pid),
							procName:    pr.exe,
							platform:    p.Platform,
							kind:        p.Kind,
							category:    p.Category,
							steamAppID:  p.SteamAppID,
							gameTitle:   p.Name,
							exeBase:     pr.exe,
							installDir:  p.InstallDir,
							matchedProf: &pCopy,
						}
					}
				}
			}
		}
	}
	return nil
}

func isBackgroundWallpaperExe(exeLower string) bool {
	switch exeLower {
	case "wallpaper32.exe", "wallpaper64.exe", "webwallpaper32.exe", "ui32.exe":
		return true
	default:
		return false
	}
}

// detectForegroundWindowWindows returns the currently focused desktop application (browser, IDE, CAD, terminal, chat, etc.).
func (m *Manager) detectForegroundWindowWindows() *detectedProc {
	hwnd, _, _ := procGetForegroundWindow.Call()
	if hwnd == 0 {
		return nil
	}
	var pid uint32
	_, _, _ = procGetWindowThreadProcessId.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
	if pid <= 4 {
		return nil
	}
	fullPath := queryProcessFullImagePath(pid)
	if fullPath == "" {
		return nil
	}
	exeBase := filepath.Base(fullPath)
	exeLower := strings.ToLower(exeBase)
	winTitle := getWindowTitleText(hwnd)
	winLower := strings.ToLower(winTitle)

	// Skip Arcobocconotto itself & Windows shell chrome overlays so tray/UI focus doesn't flicker
	switch exeLower {
	case "arcobocconotto.exe", "rgb-tray.exe", "rgbctl.exe", "redragon-bridge.exe",
		"shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe",
		"lockapp.exe", "dwm.exe", "TextInputHost.exe", "textinputhost.exe",
		"applicationframehost.exe", "pickerhost.exe", "runtimebroker.exe":
		if exeLower != "applicationframehost.exe" {
			return nil
		}
	}
	if exeLower == "explorer.exe" && (winTitle == "" || strings.EqualFold(winTitle, "Program Manager")) {
		return nil
	}

	// Skip wallpaper / helper background tools
	if isBackgroundWallpaperExe(exeLower) {
		return nil
	}

	m.mu.RLock()
	profiles := make([]GameProfile, 0, len(m.cfg.Profiles))
	for _, p := range m.cfg.Profiles {
		profiles = append(profiles, p)
	}
	m.mu.RUnlock()

	// 1. Check WindowMatch rules FIRST (handles PWAs like GeoGuessr, Google Photos, Messages inside Chrome/Brave/Edge,
	// and UWP apps hosted inside ApplicationFrameHost.exe)
	if winLower != "" {
		for i := range profiles {
			p := &profiles[i]
			if !p.Enabled || len(p.WindowMatch) == 0 {
				continue
			}
			for _, wm := range p.WindowMatch {
				if wm != "" && strings.Contains(winLower, strings.ToLower(wm)) {
					pCopy := *p
					return &detectedProc{
						pid:         int(pid),
						procName:    exeBase,
						platform:    p.Platform,
						kind:        p.Kind,
						category:    p.Category,
						gameTitle:   p.Name,
						exeBase:     exeBase,
						windowTitle: winTitle,
						matchedProf: &pCopy,
					}
				}
			}
		}
	}

	// 2. Match exact Executable against configured profiles (Antigravity, Discord, Brave, Chrome, Spotify, QGIS, OrcaSlicer, etc.)
	for i := range profiles {
		p := &profiles[i]
		if !p.Enabled {
			continue
		}
		for _, profExe := range p.Executables {
			if strings.EqualFold(profExe, exeBase) {
				pCopy := *p
				return &detectedProc{
					pid:         int(pid),
					procName:    exeBase,
					platform:    p.Platform,
					kind:        p.Kind,
					category:    p.Category,
					gameTitle:   p.Name,
					exeBase:     exeBase,
					windowTitle: winTitle,
					matchedProf: &pCopy,
				}
			}
		}
	}

	// 3. Any other active visible desktop application -> dynamically build a bespoke app profile
	stem := strings.TrimSuffix(exeBase, filepath.Ext(exeBase))
	if stem == "" || exeLower == "applicationframehost.exe" {
		if winTitle == "" {
			return nil
		}
		stem = winTitle
	}
	return &detectedProc{
		pid:         int(pid),
		procName:    exeBase,
		platform:    "app",
		kind:        "app",
		gameTitle:   prettifySlug(stem),
		exeBase:     exeBase,
		windowTitle: winTitle,
	}
}

// ============================================================================
// Exhaustive Windows Installed Software Discovery (Games, Launchers, Apps, Emulators)
// ============================================================================

var noisyUninstallSubstrings = []string{
	"redistributable", "visual c++", ".net ", "desktop runtime", "windows sdk",
	"webview2", "directx", "vulkan", "nvidia ", "realtek", "intel(r)",
	"aura ", "ene ", "hal", "framework", "update ", "security update",
	"compatibility", "hotfix", "installer", "sdk", "documentation", "manuals",
	"uninstall", "release notes", "error reporter", "app recovery", "updater",
}

func isNoisySoftwareName(name string) bool {
	lower := strings.ToLower(strings.TrimSpace(name))
	if lower == "" || len(lower) < 2 {
		return true
	}
	for _, s := range noisyUninstallSubstrings {
		if strings.Contains(lower, s) {
			return true
		}
	}
	return false
}

func scanUninstallRegistryWindows() []GameProfile {
	roots := []struct {
		hive uintptr
		path string
	}{
		{hkeyLocalMachine, `SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`},
		{hkeyLocalMachine, `SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall`},
		{hkeyCurrentUser, `SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`},
	}

	var results []GameProfile
	seen := make(map[string]bool)

	for _, r := range roots {
		subPtr, _ := syscall.UTF16PtrFromString(r.path)
		var hKey uintptr
		if r0, _, _ := procRegOpenKeyExW.Call(r.hive, uintptr(unsafe.Pointer(subPtr)), 0, keyRead, uintptr(unsafe.Pointer(&hKey))); r0 != 0 || hKey == 0 {
			continue
		}

		for idx := uint32(0); ; idx++ {
			var nameBuf [260]uint16
			nameLen := uint32(len(nameBuf))
			r1, _, _ := procRegEnumKeyExW.Call(hKey, uintptr(idx), uintptr(unsafe.Pointer(&nameBuf[0])), uintptr(unsafe.Pointer(&nameLen)), 0, 0, 0, 0)
			if r1 != 0 {
				break
			}
			childName := syscall.UTF16ToString(nameBuf[:nameLen])
			childPtr, _ := syscall.UTF16PtrFromString(childName)
			var hSub uintptr
			if r2, _, _ := procRegOpenKeyExW.Call(hKey, uintptr(unsafe.Pointer(childPtr)), 0, keyRead, uintptr(unsafe.Pointer(&hSub))); r2 != 0 || hSub == 0 {
				continue
			}

			sysComp, hasSC := regReadDWORD(hSub, "SystemComponent")
			dispName := regReadString(hSub, "DisplayName")
			instLoc := regReadString(hSub, "InstallLocation")
			dispIcon := regReadString(hSub, "DisplayIcon")
			procRegCloseKey.Call(hSub)

			if hasSC && sysComp == 1 {
				continue
			}
			if isNoisySoftwareName(dispName) {
				continue
			}
			// Skip bare Steam App entries that already come cleanly from ACF manifests
			if strings.HasPrefix(childName, "Steam App ") {
				continue
			}

			exeBase := extractExeFromIconString(dispIcon)
			if exeBase != "" {
				exeLower := strings.ToLower(exeBase)
				if strings.Contains(exeLower, "unins") || strings.Contains(exeLower, "setup") || strings.Contains(exeLower, "msiexec") {
					exeBase = ""
				}
			}

			key := strings.ToLower(dispName)
			if seen[key] {
				continue
			}
			seen[key] = true

			kind := "app"
			source := "registry"
			plat := "app"
			if strings.Contains(strings.ToLower(instLoc), `\ea games\`) || strings.Contains(strings.ToLower(dispName), "command & conquer") || strings.Contains(strings.ToLower(dispName), "command and conquer") {
				kind = "game"
				source = "ea"
				plat = "ea"
			} else if strings.Contains(strings.ToLower(instLoc), `\steamapps\`) {
				kind = "game"
				source = "steam"
				plat = "steam"
			}

			results = append(results, GameProfile{
				ID:           sanitizeID(source + "_" + dispName),
				Name:         dispName,
				Platform:     plat,
				Kind:         kind,
				Source:       source,
				Installed:    true,
				InstallDir:   instLoc,
				Executables:  nonEmptySlice(exeBase),
				Effect:       InferDefaultEffectForContext(dispName, plat, exeBase, kind),
				Enabled:      true,
				AutoDetected: true,
			})
		}
		procRegCloseKey.Call(hKey)
	}
	return results
}

func extractExeFromIconString(icon string) string {
	icon = strings.TrimSpace(icon)
	if icon == "" {
		return ""
	}
	// DisplayIcon is often `"C:\Path\app.exe",0`
	icon = strings.TrimPrefix(icon, `"`)
	if comma := strings.LastIndex(icon, ","); comma > 0 {
		icon = icon[:comma]
	}
	icon = strings.TrimSuffix(icon, `"`)
	if strings.HasSuffix(strings.ToLower(icon), ".exe") {
		return filepath.Base(icon)
	}
	return ""
}

// extractExePathFromLNK extracts `[A-Z]:\...\*.exe` from raw Windows .lnk bytes in pure Go (both ANSI and UTF-16LE).
func extractExePathFromLNK(data []byte) string {
	// 1. Scan ASCII runs for `X:\...\foo.exe`
	for i := 0; i+7 < len(data); i++ {
		if ((data[i] >= 'A' && data[i] <= 'Z') || (data[i] >= 'a' && data[i] <= 'z')) && data[i+1] == ':' && data[i+2] == '\\' {
			end := i + 3
			for end < len(data) && data[end] >= 32 && data[end] < 127 {
				end++
			}
			cand := string(data[i:end])
			if idx := strings.Index(strings.ToLower(cand), ".exe"); idx > 0 {
				return cand[:idx+4]
			}
		}
	}
	// 2. Scan UTF-16LE runs for `X:\...\foo.exe`
	if len(data) >= 16 {
		for off := 0; off+12 < len(data); off += 2 {
			c0 := uint16(data[off]) | (uint16(data[off+1]) << 8)
			c1 := uint16(data[off+2]) | (uint16(data[off+3]) << 8)
			c2 := uint16(data[off+4]) | (uint16(data[off+5]) << 8)
			if ((c0 >= 'A' && c0 <= 'Z') || (c0 >= 'a' && c0 <= 'z')) && c1 == ':' && c2 == '\\' {
				var u []uint16
				for p := off; p+1 < len(data) && len(u) < 260; p += 2 {
					ch := uint16(data[p]) | (uint16(data[p+1]) << 8)
					if ch < 32 {
						break
					}
					u = append(u, ch)
				}
				cand := string(utf16.Decode(u))
				if idx := strings.Index(strings.ToLower(cand), ".exe"); idx > 0 {
					return cand[:idx+4]
				}
			}
		}
	}
	return ""
}

func scanWindowsShortcutsAndLaunchers(installedExes map[string]string) []GameProfile {
	var results []GameProfile
	seenName := make(map[string]bool)

	// 1. Scan Start Menu Programs (.lnk & .url) across Machine and User Start Menu
	var startDirs []string
	if pd := os.Getenv("ProgramData"); pd != "" {
		startDirs = append(startDirs, filepath.Join(pd, "Microsoft", "Windows", "Start Menu", "Programs"))
	}
	if ad := os.Getenv("APPDATA"); ad != "" {
		startDirs = append(startDirs, filepath.Join(ad, "Microsoft", "Windows", "Start Menu", "Programs"))
	}

	for _, dir := range startDirs {
		_ = filepath.WalkDir(dir, func(path string, d os.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return nil
			}
			ext := strings.ToLower(filepath.Ext(d.Name()))
			name := strings.TrimSuffix(d.Name(), filepath.Ext(d.Name()))
			nameLower := strings.ToLower(name)
			if isNoisySoftwareName(name) || strings.Contains(nameLower, "arcobocconotto") || strings.Contains(nameLower, "rgb tray") || strings.Contains(nameLower, "rgb controller") {
				return nil
			}

			if ext == ".url" {
				if data, err := os.ReadFile(path); err == nil {
					if m := steamRunGameRegex.FindStringSubmatch(string(data)); len(m) >= 2 {
						appID := m[1]
						if !isIgnoredSteamApp(appID, name) {
							results = append(results, GameProfile{
								ID:           "steam_" + appID,
								Name:         name,
								Platform:     "steam",
								Kind:         "game",
								Source:       "steam",
								Installed:    true,
								SteamAppID:   appID,
								LaunchURI:    "steam://rungameid/" + appID,
								Effect:       InferDefaultEffectForContext(name, "steam", "", "game"),
								Enabled:      true,
								AutoDetected: true,
							})
						}
					}
				}
				return nil
			}

			if ext != ".lnk" {
				return nil
			}
			if seenName[nameLower] {
				return nil
			}

			data, err := os.ReadFile(path)
			if err != nil {
				return nil
			}
			exePath := extractExePathFromLNK(data)
			exeBase := ""
			if exePath != "" {
				exeBase = filepath.Base(exePath)
				installedExes[strings.ToLower(exeBase)] = exePath
			}

			// Detect Chrome PWAs (Google Photos, Messages, GeoGuessr, etc.)
			if strings.Contains(strings.ToLower(filepath.ToSlash(path)), "/chrome apps/") {
				seenName[nameLower] = true
				kind := "app"
				if strings.Contains(nameLower, "geoguessr") {
					kind = "game"
				}
				results = append(results, GameProfile{
					ID:           sanitizeID("pwa_" + name),
					Name:         name,
					Platform:     "pwa",
					Kind:         kind,
					Source:       "pwa",
					Installed:    true,
					WindowMatch:  []string{name},
					Effect:       InferDefaultEffectForContext(name, "pwa", exeBase, kind),
					Enabled:      true,
					AutoDetected: true,
				})
				return nil
			}

			if exeBase != "" {
				lowerExe := strings.ToLower(exeBase)
				if strings.Contains(lowerExe, "unins") || strings.Contains(lowerExe, "setup") || strings.Contains(lowerExe, "updater") {
					return nil
				}
			}

			seenName[nameLower] = true
			// Skip duplicate Start Menu EmuDeck emulator shortcuts since knownEmulators already covers them cleanly
			if strings.Contains(strings.ToLower(filepath.ToSlash(path)), "/emudeck/") || findEmulatorByExe(exeBase) != nil {
				if !strings.Contains(nameLower, "steam rom manager") {
					return nil
				}
			}
			kind := "app"
			source := "start_menu"
			if strings.Contains(nameLower, "harkinian") || strings.Contains(strings.ToLower(exePath), `\games\`) {
				kind = "game"
				source = "standalone"
			}

			results = append(results, GameProfile{
				ID:           sanitizeID(source + "_" + name),
				Name:         name,
				Platform:     source,
				Kind:         kind,
				Source:       source,
				Installed:    true,
				InstallDir:   filepath.Dir(exePath),
				Executables:  nonEmptySlice(exeBase),
				Effect:       InferDefaultEffectForContext(name, source, exeBase, kind),
				Enabled:      true,
				AutoDetected: true,
			})
			return nil
		})
	}

	// 2. Scan EmuDeck Emulators folder directly (%APPDATA%\emudeck\Emulators\*)
	if ad := os.Getenv("APPDATA"); ad != "" {
		emuRoot := filepath.Join(ad, "emudeck", "Emulators")
		_ = filepath.WalkDir(emuRoot, func(path string, d os.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return nil
			}
			if strings.EqualFold(filepath.Ext(d.Name()), ".exe") {
				installedExes[strings.ToLower(d.Name())] = path
			}
			return nil
		})
		esdeExe := filepath.Join(ad, "emudeck", "EmulationStation-DE", "ES-DE.exe")
		if _, err := os.Stat(esdeExe); err == nil {
			installedExes["es-de.exe"] = esdeExe
		}
	}

	// 3. Scan Epic Games Manifests (C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item)
	epicDir := `C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests`
	if items, _ := filepath.Glob(filepath.Join(epicDir, "*.item")); len(items) > 0 {
		for _, itemPath := range items {
			data, err := os.ReadFile(itemPath)
			if err != nil {
				continue
			}
			var parsed struct {
				DisplayName      string `json:"DisplayName"`
				InstallLocation  string `json:"InstallLocation"`
				LaunchExecutable string `json:"LaunchExecutable"`
				AppName          string `json:"AppName"`
			}
			if json.Unmarshal(data, &parsed) == nil && parsed.DisplayName != "" {
				exeBase := filepath.Base(parsed.LaunchExecutable)
				results = append(results, GameProfile{
					ID:           sanitizeID("epic_" + parsed.DisplayName),
					Name:         parsed.DisplayName,
					Platform:     "epic",
					Kind:         "game",
					Source:       "epic",
					Installed:    true,
					InstallDir:   parsed.InstallLocation,
					Executables:  nonEmptySlice(exeBase),
					MatchTokens:  nonEmptySlice(parsed.AppName),
					Effect:       InferDefaultEffectForContext(parsed.DisplayName, "epic", exeBase, "game"),
					Enabled:      true,
					AutoDetected: true,
				})
			}
		}
	}

	// 4. Scan EA Games & Standalone <Drive>:\Games folders across ALL mounted drives
	for _, drive := range listAvailableDrives() {
		// EA Games
		if dirs, err := os.ReadDir(filepath.Join(drive, "EA Games")); err == nil {
			for _, d := range dirs {
				if !d.IsDir() {
					continue
				}
				fullDir := filepath.Join(drive, "EA Games", d.Name())
				exes := collectTopGameExes(fullDir)
				results = append(results, GameProfile{
					ID:           sanitizeID("ea_" + d.Name()),
					Name:         d.Name(),
					Platform:     "ea",
					Kind:         "game",
					Source:       "ea",
					Installed:    true,
					InstallDir:   fullDir,
					Executables:  exes,
					Effect:       InferDefaultEffectForContext(d.Name(), "ea", strings.Join(exes, " "), "game"),
					Enabled:      true,
					AutoDetected: true,
				})
			}
		}
		// Standalone Games folder (<Drive>:\Games\ShipOfHarkinian etc.)
		if dirs, err := os.ReadDir(filepath.Join(drive, "Games")); err == nil {
			for _, d := range dirs {
				if !d.IsDir() || strings.EqualFold(d.Name(), "SteamLibrary") {
					continue
				}
				fullDir := filepath.Join(drive, "Games", d.Name())
				exes := collectTopGameExes(fullDir)
				results = append(results, GameProfile{
					ID:           sanitizeID("standalone_" + d.Name()),
					Name:         prettifySlug(d.Name()),
					Platform:     "native",
					Kind:         "game",
					Source:       "standalone",
					Installed:    true,
					InstallDir:   fullDir,
					Executables:  exes,
					Effect:       InferDefaultEffectForContext(d.Name(), "native", strings.Join(exes, " "), "game"),
					Enabled:      true,
					AutoDetected: true,
				})
			}
		}
	}

	// 5. Well-known UWP / Built-in Windows Apps (Windows Terminal, Outlook, Teams, Paint, Notepad, Photos, OrcaSlicer, WinDirStat)
	if localApp := os.Getenv("LOCALAPPDATA"); localApp != "" {
		pkgEntries, _ := os.ReadDir(filepath.Join(localApp, "Packages"))
		uwpKnown := []struct {
			PkgPrefix string
			Name      string
			Exes      []string
			WinMatch  string
		}{
			{"Microsoft.WindowsTerminal", "Windows Terminal", []string{"WindowsTerminal.exe"}, "Windows PowerShell"},
			{"Microsoft.OutlookForWindows", "Microsoft Outlook", []string{"olk.exe"}, "Outlook"},
			{"MSTeams_", "Microsoft Teams", []string{"ms-teams.exe"}, "Microsoft Teams"},
			{"Microsoft.Paint", "Paint", []string{"mspaint.exe"}, "Paint"},
			{"Microsoft.WindowsNotepad", "Notepad", []string{"Notepad.exe"}, "Notepad"},
			{"Microsoft.WindowsCalculator", "Calculator", []string{"CalculatorApp.exe"}, "Calculator"},
			{"GIMP.", "GIMP", []string{"gimp-2.10.exe", "gimp-3.0.exe", "gimp.exe"}, "GNU Image Manipulation"},
			{"OrcaSlicer.", "OrcaSlicer", []string{"orca-slicer.exe", "OrcaSlicer.exe"}, "OrcaSlicer"},
			{"WinDirStatTeam.", "WinDirStat", []string{"WinDirStat.exe"}, "WinDirStat"},
			{"OpenCloudGmbH.", "OpenCloud", []string{"OpenCloud.exe"}, "OpenCloud"},
			{"B9ECED6F.ArmouryCrate", "Armoury Crate", []string{"ArmouryCrate.exe"}, "Armoury Crate"},
			{"RivetNetworks.KillerControlCenter", "Killer Intelligence Center", []string{"KillerControlCenter.exe"}, "Killer"},
		}
		for _, pk := range pkgEntries {
			pLow := strings.ToLower(pk.Name())
			for _, ku := range uwpKnown {
				if strings.HasPrefix(pLow, strings.ToLower(ku.PkgPrefix)) {
					results = append(results, GameProfile{
						ID:           sanitizeID("uwp_" + ku.Name),
						Name:         ku.Name,
						Platform:     "uwp",
						Kind:         "app",
						Source:       "uwp",
						Installed:    true,
						Executables:  ku.Exes,
						WindowMatch:  nonEmptySlice(ku.WinMatch),
						Effect:       InferDefaultEffectForContext(ku.Name, "uwp", ku.Exes[0], "app"),
						Enabled:      true,
						AutoDetected: true,
					})
				}
			}
		}
	}

	// Silence unused constant warning on hkeyClassesRoot if unused
	_ = hkeyClassesRoot
	_ = bytes.Contains

	return results
}

func collectTopGameExes(dir string) []string {
	var out []string
	_ = filepath.WalkDir(dir, func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		if d.IsDir() {
			rel, _ := filepath.Rel(dir, path)
			if strings.Count(rel, string(filepath.Separator)) >= 2 || strings.Contains(strings.ToLower(d.Name()), "__installer") {
				return filepath.SkipDir
			}
			return nil
		}
		if strings.EqualFold(filepath.Ext(d.Name()), ".exe") {
			low := strings.ToLower(d.Name())
			if !strings.Contains(low, "cleanup") && !strings.Contains(low, "touchup") &&
				!strings.Contains(low, "unins") && !strings.Contains(low, "crash") {
				out = append(out, d.Name())
			}
		}
		return nil
	})
	return out
}

func scanWindowsInstalledSoftware(installedExes map[string]string) []GameProfile {
	var out []GameProfile
	out = append(out, scanWindowsShortcutsAndLaunchers(installedExes)...)
	out = append(out, scanUninstallRegistryWindows()...)
	return out
}

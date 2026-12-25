//go:build windows

package redragon

import (
	"os"
	"path/filepath"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

var (
	winThermalMu sync.Mutex

	// InsydeDCHU (Clevo Embedded Controller ACPI Bridge) for exact Control Center CPU/GPU temperatures
	// and disabling the Clevo EC hardware hard-cut keyboard sleep timer (WMI 0x79, subcmd 0x18).
	dchuOnce              sync.Once
	dchuOK                bool
	procGetDCHUDataBuffer *syscall.Proc
	procSetDCHUData       *syscall.Proc
	procWriteAppSettings  *syscall.Proc
	lastDCHUSample        time.Time
	lastDCHUCPUTemp       float64
	lastDCHUGPUTemp       float64
	lastECSleepDisable    time.Time

	// User32 GetLastInputInfo + Kernel32 GetTickCount for session-wide keyboard/mouse idle duration
	modUser32Idle        = syscall.NewLazyDLL("user32.dll")
	procGetLastInputInfo = modUser32Idle.NewProc("GetLastInputInfo")
	procGetTickCount     = modKernel32Thermal.NewProc("GetTickCount")
	lastActivityMu       sync.Mutex
	lastManualActivity   = time.Now()
	prevLatchSnapshot    LatchState
	hasPrevLatch         bool

	// NVML (NVIDIA Management Library) for zero-subprocess GPU temperature fallback
	nvmlOnce                       sync.Once
	nvmlOK                         bool
	nvmlDevHandle                  uintptr
	procNvmlInit                   *syscall.LazyProc
	procNvmlDeviceGetHandleByIndex *syscall.LazyProc
	procNvmlDeviceGetTemperature   *syscall.LazyProc

	// PDH (Performance Data Helper) for zero-subprocess ACPI/EC CPU temperature fallback
	pdhInitialized                  bool
	pdhQuery                        uintptr
	pdhCounter                      uintptr
	pdhIsTenthsKelvin               bool
	modPDH                          = syscall.NewLazyDLL("pdh.dll")
	procPdhOpenQueryW               = modPDH.NewProc("PdhOpenQueryW")
	procPdhAddEnglishCounterW       = modPDH.NewProc("PdhAddEnglishCounterW")
	procPdhCollectQueryData         = modPDH.NewProc("PdhCollectQueryData")
	procPdhGetFormattedCounterValue = modPDH.NewProc("PdhGetFormattedCounterValue")

	// Kernel32 GetSystemTimes for zero-subprocess CPU load percentage
	modKernel32Thermal = syscall.NewLazyDLL("kernel32.dll")
	procGetSystemTimes = modKernel32Thermal.NewProc("GetSystemTimes")
	prevIdleTime       uint64
	prevTotalTime      uint64
	lastCPULoadPct     float64 = 10.0
	lastCPULoadSample  time.Time
)

type pdhFmtCounterValueDouble struct {
	CStatus     uint32
	Padding     uint32
	DoubleValue float64
}

func initInsydeDCHU() {
	dchuOnce.Do(func() {
		var candidates []string
		if exePath, err := os.Executable(); err == nil {
			candidates = append(candidates, filepath.Join(filepath.Dir(exePath), "InsydeDCHU.dll"))
		}
		if localAppData := os.Getenv("LOCALAPPDATA"); localAppData != "" {
			candidates = append(candidates, filepath.Join(localAppData, "Arcobocconotto", "InsydeDCHU.dll"))
		}
		if matches, err := filepath.Glob(`C:\Windows\System32\DriverStore\FileRepository\acpibridge*\InsydeDCHU.dll`); err == nil {
			candidates = append(candidates, matches...)
		}

		for _, path := range candidates {
			if _, err := os.Stat(path); err != nil {
				continue
			}
			dll, err := syscall.LoadDLL(path)
			if err != nil {
				continue
			}
			proc, err := dll.FindProc("GetDCHU_Data_Buffer")
			if err != nil {
				continue
			}
			procGetDCHUDataBuffer = proc
			if pSet, err := dll.FindProc("SetDCHU_Data"); err == nil {
				procSetDCHUData = pSet
			}
			if pWrite, err := dll.FindProc("WriteAppSettings"); err == nil {
				procWriteAppSettings = pWrite
			}
			dchuOK = true
			return
		}
	})
}

func readClevoECThermalLocked() (cpuTemp float64, gpuTemp float64, ok bool) {
	initInsydeDCHU()
	if !dchuOK || procGetDCHUDataBuffer == nil {
		return 0, 0, false
	}
	now := time.Now()
	if !lastDCHUSample.IsZero() && now.Sub(lastDCHUSample) < 1000*time.Millisecond && lastDCHUCPUTemp > 0 {
		return lastDCHUCPUTemp, lastDCHUGPUTemp, true
	}
	var buf [256]byte
	// Command 0x0C (12) queries the Clevo Embedded Controller thermal & fan table:
	//   buf[16] = CPU Fan Duty (0..255)
	//   buf[18] = CPU Temperature (°C) — exact value displayed in Clevo Control Center 4.0
	//   buf[19] = GPU Fan Duty (0..255)
	//   buf[21] = GPU Temperature (°C) — exact value displayed in Clevo Control Center 4.0
	_, _, _ = procGetDCHUDataBuffer.Call(0x0C, uintptr(unsafe.Pointer(&buf[0])))
	cpu := float64(buf[18])
	gpu := float64(buf[21])
	if cpu >= 20.0 && cpu <= 115.0 {
		lastDCHUCPUTemp = cpu
		if gpu >= 20.0 && gpu <= 115.0 {
			lastDCHUGPUTemp = gpu
		}
		lastDCHUSample = now
		return lastDCHUCPUTemp, lastDCHUGPUTemp, true
	}
	return 0, 0, false
}

func initNVML() {
	nvmlOnce.Do(func() {
		dllPath := "nvml.dll"
		sys32 := filepath.Join(os.Getenv("SystemRoot"), "System32", "nvml.dll")
		if _, err := os.Stat(sys32); err == nil {
			dllPath = sys32
		} else {
			nvsmi := `C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll`
			if _, err := os.Stat(nvsmi); err == nil {
				dllPath = nvsmi
			}
		}
		dll := syscall.NewLazyDLL(dllPath)
		procNvmlInit = dll.NewProc("nvmlInit_v2")
		procNvmlDeviceGetHandleByIndex = dll.NewProc("nvmlDeviceGetHandleByIndex_v2")
		procNvmlDeviceGetTemperature = dll.NewProc("nvmlDeviceGetTemperature")

		if err := procNvmlInit.Find(); err != nil {
			return
		}
		r, _, _ := procNvmlInit.Call()
		if r != 0 {
			return
		}
		var dev uintptr
		r, _, _ = procNvmlDeviceGetHandleByIndex.Call(0, uintptr(unsafe.Pointer(&dev)))
		if r != 0 || dev == 0 {
			return
		}
		nvmlDevHandle = dev
		nvmlOK = true
	})
}

func initPDHLocked() bool {
	if pdhInitialized && pdhQuery != 0 && pdhCounter != 0 {
		return true
	}
	if err := procPdhOpenQueryW.Find(); err != nil {
		return false
	}
	var q uintptr
	r, _, _ := procPdhOpenQueryW.Call(0, 0, uintptr(unsafe.Pointer(&q)))
	if r != 0 || q == 0 {
		return false
	}

	candidates := []struct {
		path   string
		tenths bool
	}{
		{`\Thermal Zone Information(\_TZ.TZ0)\High Precision Temperature`, true},
		{`\Thermal Zone Information(*)\High Precision Temperature`, true},
		{`\Thermal Zone Information(\_TZ.TZ0)\Temperature`, false},
		{`\Thermal Zone Information(*)\Temperature`, false},
	}

	for _, cand := range candidates {
		p16, err := syscall.UTF16PtrFromString(cand.path)
		if err != nil {
			continue
		}
		var ctr uintptr
		r2, _, _ := procPdhAddEnglishCounterW.Call(q, uintptr(unsafe.Pointer(p16)), 0, uintptr(unsafe.Pointer(&ctr)))
		if r2 == 0 && ctr != 0 {
			pdhQuery = q
			pdhCounter = ctr
			pdhIsTenthsKelvin = cand.tenths
			pdhInitialized = true
			return true
		}
	}
	return false
}

func readCPUTempC() float64 {
	winThermalMu.Lock()
	defer winThermalMu.Unlock()

	if cpu, _, ok := readClevoECThermalLocked(); ok && cpu >= 20.0 && cpu <= 115.0 {
		return cpu
	}

	if initPDHLocked() {
		r, _, _ := procPdhCollectQueryData.Call(pdhQuery)
		if r == 0 {
			var val pdhFmtCounterValueDouble
			var cType uint32
			// PDH_FMT_DOUBLE = 0x00000200
			r2, _, _ := procPdhGetFormattedCounterValue.Call(
				pdhCounter,
				0x00000200,
				uintptr(unsafe.Pointer(&cType)),
				uintptr(unsafe.Pointer(&val)),
			)
			if r2 == 0 && val.DoubleValue > 0 {
				var tempC float64
				if pdhIsTenthsKelvin || val.DoubleValue > 1000 {
					tempC = (val.DoubleValue / 10.0) - 273.15
				} else if val.DoubleValue > 200 {
					tempC = val.DoubleValue - 273.15
				} else {
					tempC = val.DoubleValue
				}
				if tempC >= 15.0 && tempC <= 115.0 {
					return tempC
				}
			}
		}
	}
	return 50.0
}

func readGPUTempC(fallback float64) float64 {
	winThermalMu.Lock()
	_, ecGPU, ok := readClevoECThermalLocked()
	winThermalMu.Unlock()
	if ok && ecGPU >= 20.0 && ecGPU <= 115.0 {
		return ecGPU
	}

	initNVML()
	if nvmlOK && nvmlDevHandle != 0 {
		var gpuTemp uint32
		// NVML_TEMPERATURE_GPU = 0
		r, _, _ := procNvmlDeviceGetTemperature.Call(
			nvmlDevHandle,
			0,
			uintptr(unsafe.Pointer(&gpuTemp)),
		)
		if r == 0 && gpuTemp >= 15 && gpuTemp <= 115 {
			return float64(gpuTemp)
		}
	}
	return fallback
}

func readCPULoadPct() float64 {
	winThermalMu.Lock()
	defer winThermalMu.Unlock()

	now := time.Now()
	if !lastCPULoadSample.IsZero() && now.Sub(lastCPULoadSample) < 250*time.Millisecond {
		return lastCPULoadPct
	}

	var idle, kern, user uint64
	r, _, _ := procGetSystemTimes.Call(
		uintptr(unsafe.Pointer(&idle)),
		uintptr(unsafe.Pointer(&kern)),
		uintptr(unsafe.Pointer(&user)),
	)
	if r == 0 {
		return lastCPULoadPct
	}

	total := kern + user
	if prevTotalTime > 0 && total > prevTotalTime && idle >= prevIdleTime {
		dTotal := total - prevTotalTime
		dIdle := idle - prevIdleTime
		if dTotal > 0 && dIdle <= dTotal {
			pct := (1.0 - float64(dIdle)/float64(dTotal)) * 100.0
			if pct < 1.0 {
				pct = 1.0
			} else if pct > 100.0 {
				pct = 100.0
			}
			lastCPULoadPct = pct
		}
	}
	prevIdleTime = idle
	prevTotalTime = total
	lastCPULoadSample = now
	return lastCPULoadPct
}

type winLastInputInfo struct {
	cbSize uint32
	dwTime uint32
}

// DisableClevoECKeyboardSleepTimer disables the Clevo Embedded Controller's hardware
// keyboard backlight sleep timer (WMI command 0x79, subcommand 0x18 -> 0) and persists
// SleepTimerTrigger = 0 in InsydeDCHU AppSettings (page 2, offset 0x24) so Clevo's
// FnKey.exe / EC never performs a hard instant cut to 0% off after 30s of inactivity.
func DisableClevoECKeyboardSleepTimer(force bool) {
	winThermalMu.Lock()
	defer winThermalMu.Unlock()

	initInsydeDCHU()
	if !dchuOK {
		return
	}
	now := time.Now()
	if !force && !lastECSleepDisable.IsZero() && now.Sub(lastECSleepDisable) < 12*time.Second {
		return
	}
	lastECSleepDisable = now

	if procSetDCHUData != nil {
		// CC.BaseKB.SetSleepTimerTriggerOff() -> SetWMI(0x79, 0x18, 0) -> SetDCHU_Data(0x79, [0, 0, 0, 0x18], 4)
		buf := [4]byte{0x00, 0x00, 0x00, 0x18}
		_, _, _ = procSetDCHUData.Call(0x79, uintptr(unsafe.Pointer(&buf[0])), 4)
	}
	if procWriteAppSettings != nil {
		var zero byte = 0
		_, _, _ = procWriteAppSettings.Call(2, 0x24, 1, uintptr(unsafe.Pointer(&zero)))
	}
}

// NoteUserActivity records an explicit user interaction so idle dimming immediately wakes.
func NoteUserActivity() {
	lastActivityMu.Lock()
	lastManualActivity = time.Now()
	lastActivityMu.Unlock()
}

// GetUserIdleDuration returns how long the user's keyboard and mouse have been idle.
func GetUserIdleDuration() time.Duration {
	now := time.Now()
	st := ReadLatchState()

	lastActivityMu.Lock()
	if !hasPrevLatch {
		prevLatchSnapshot = st
		hasPrevLatch = true
	} else if st.CapsLock != prevLatchSnapshot.CapsLock || st.NumLock != prevLatchSnapshot.NumLock || st.ScrollLock != prevLatchSnapshot.ScrollLock {
		prevLatchSnapshot = st
		lastManualActivity = now
	}
	manualIdle := now.Sub(lastManualActivity)
	lastActivityMu.Unlock()

	var lii winLastInputInfo
	lii.cbSize = uint32(unsafe.Sizeof(lii))
	r, _, _ := procGetLastInputInfo.Call(uintptr(unsafe.Pointer(&lii)))
	if r != 0 {
		tick, _, _ := procGetTickCount.Call()
		curTick := uint32(tick)
		elapsedMs := curTick - lii.dwTime
		// Guard against tick wrap edge cases
		if elapsedMs < 0x80000000 {
			winIdle := time.Duration(elapsedMs) * time.Millisecond
			if winIdle < manualIdle {
				return winIdle
			}
		}
	}
	return manualIdle
}

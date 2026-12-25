//go:build !windows

package redragon

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

func DisableClevoECKeyboardSleepTimer(force bool) {}

func NoteUserActivity() {}

func GetUserIdleDuration() time.Duration {
	return 0
}

func readCPUTempC() float64 {
	// 1. Prefer Intel coretemp sensors across all cores + package
	hwmons, _ := filepath.Glob("/sys/class/hwmon/hwmon*")
	for _, hw := range hwmons {
		nameBytes, err := os.ReadFile(filepath.Join(hw, "name"))
		if err != nil {
			continue
		}
		name := strings.TrimSpace(string(nameBytes))
		if name == "coretemp" || name == "k10temp" || name == "zenpower" {
			inputs, _ := filepath.Glob(filepath.Join(hw, "temp*_input"))
			var sum float64
			var count int
			for _, inp := range inputs {
				b, err := os.ReadFile(inp)
				if err != nil {
					continue
				}
				milli, err := strconv.ParseFloat(strings.TrimSpace(string(b)), 64)
				if err == nil && milli > 5000 && milli < 130000 {
					sum += milli / 1000.0
					count++
				}
			}
			if count > 0 {
				return sum / float64(count)
			}
		}
	}

	// 2. Fallback to acpitz / thermal_zone0
	for _, hw := range hwmons {
		b, err := os.ReadFile(filepath.Join(hw, "temp1_input"))
		if err == nil {
			if milli, err := strconv.ParseFloat(strings.TrimSpace(string(b)), 64); err == nil && milli > 5000 && milli < 130000 {
				return milli / 1000.0
			}
		}
	}
	return 50.0
}

func readGPUTempC(fallback float64) float64 {
	// 1. Check sysfs drm/hwmon for GPU temperature if exposed
	hwmons, _ := filepath.Glob("/sys/class/hwmon/hwmon*")
	for _, hw := range hwmons {
		nameBytes, err := os.ReadFile(filepath.Join(hw, "name"))
		if err != nil {
			continue
		}
		name := strings.ToLower(strings.TrimSpace(string(nameBytes)))
		if strings.Contains(name, "nvidia") || strings.Contains(name, "amdgpu") {
			b, err := os.ReadFile(filepath.Join(hw, "temp1_input"))
			if err == nil {
				if milli, err := strconv.ParseFloat(strings.TrimSpace(string(b)), 64); err == nil && milli > 5000 && milli < 130000 {
					return milli / 1000.0
				}
			}
		}
	}

	// 2. Read Clevo EC GPU thermal zones (SEN2 / SEN3 in /sys/class/thermal) directly via sysfs
	// without spawning nvidia-smi (which wakes the dGPU from D3cold and stalls kernel workqueues).
	for _, tz := range []string{"/sys/class/thermal/thermal_zone4/temp", "/sys/class/thermal/thermal_zone3/temp"} {
		if b, err := os.ReadFile(tz); err == nil {
			if milli, err := strconv.ParseFloat(strings.TrimSpace(string(b)), 64); err == nil && milli > 10000 && milli < 120000 {
				return milli / 1000.0
			}
		}
	}
	return fallback
}

func readCPULoadPct() float64 {
	data, err := os.ReadFile("/proc/loadavg")
	if err != nil {
		return 10.0
	}
	fields := strings.Fields(string(data))
	if len(fields) == 0 {
		return 10.0
	}
	load1, err := strconv.ParseFloat(fields[0], 64)
	if err != nil {
		return 10.0
	}
	// Normalize against ~24 threads on Arrow Lake
	pct := (load1 / 16.0) * 100.0
	if pct < 2.0 {
		pct = 2.0
	} else if pct > 100.0 {
		pct = 100.0
	}
	return pct
}

//go:build windows

package redragon

import (
	"encoding/json"
	"math"
	"os"
	"strings"
	"syscall"
	"time"
	"unsafe"

	"arcobocconotto/pkg/openrgb"
)

var (
	modXInput14    = syscall.NewLazyDLL("xinput1_4.dll")
	modXInput910   = syscall.NewLazyDLL("xinput9_1_0.dll")
	modKernel32Ctl = syscall.NewLazyDLL("kernel32.dll")

	procXInputGetState14  = modXInput14.NewProc("XInputGetState")
	procXInputGetState910 = modXInput910.NewProc("XInputGetState")
	procWriteFileCtl      = modKernel32Ctl.NewProc("WriteFile")
	procReadFileCtl       = modKernel32Ctl.NewProc("ReadFile")
)

type xinputGamepad struct {
	wButtons      uint16
	bLeftTrigger  uint8
	bRightTrigger uint8
	sThumbLX      int16
	sThumbLY      int16
	sThumbRX      int16
	sThumbRY      int16
}

type xinputState struct {
	dwPacketNumber uint32
	Gamepad        xinputGamepad
}

func pollXInputGamepad() (xinputGamepad, bool) {
	proc := procXInputGetState14
	if proc.Find() != nil {
		proc = procXInputGetState910
		if proc.Find() != nil {
			return xinputGamepad{}, false
		}
	}

	var best xinputGamepad
	found := false
	for slot := uintptr(0); slot < 4; slot++ {
		var st xinputState
		ret, _, _ := proc.Call(slot, uintptr(unsafe.Pointer(&st)))
		if ret == 0 {
			if !found {
				best = st.Gamepad
				found = true
			}
			// Prefer a slot that currently has non-zero activity if multiple XInput slots exist
			if st.Gamepad.wButtons != 0 || st.Gamepad.bLeftTrigger > 8 || st.Gamepad.bRightTrigger > 8 ||
				st.Gamepad.sThumbLX > 4000 || st.Gamepad.sThumbLX < -4000 ||
				st.Gamepad.sThumbLY > 4000 || st.Gamepad.sThumbLY < -4000 ||
				st.Gamepad.sThumbRX > 4000 || st.Gamepad.sThumbRX < -4000 ||
				st.Gamepad.sThumbRY > 4000 || st.Gamepad.sThumbRY < -4000 {
				return st.Gamepad, true
			}
		}
	}
	return best, found
}

type eightBitDoHIDEndpoints struct {
	connected      bool
	connType       string
	activePID      uint16
	vendorHIDPath  string
	vendorHIDPID   uint16
	gamepadHIDPath string
	gamepadHIDPID  uint16
}

func discover8BitDoEndpoints() eightBitDoHIDEndpoints {
	var hidGuid guid
	procHidDGetHidGuid.Call(uintptr(unsafe.Pointer(&hidGuid)))

	hDevInfo, _, _ := procSetupDiGetClassDevsW.Call(
		uintptr(unsafe.Pointer(&hidGuid)),
		0,
		0,
		0x12, // DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
	)
	if hDevInfo == 0 || hDevInfo == ^uintptr(0) {
		return eightBitDoHIDEndpoints{connType: "Disconnected"}
	}
	defer procSetupDiDestroyDeviceInfoList.Call(hDevInfo)

	var ep eightBitDoHIDEndpoints
	ep.connType = "Disconnected"

	for idx := uint32(0); idx < 256; idx++ {
		var ifData spDeviceInterfaceData
		ifData.cbSize = uint32(unsafe.Sizeof(ifData))
		r, _, _ := procSetupDiEnumDeviceInterfaces.Call(
			hDevInfo,
			0,
			uintptr(unsafe.Pointer(&hidGuid)),
			uintptr(idx),
			uintptr(unsafe.Pointer(&ifData)),
		)
		if r == 0 {
			break
		}

		var reqSize uint32
		procSetupDiGetDeviceInterfaceDetailW.Call(
			hDevInfo,
			uintptr(unsafe.Pointer(&ifData)),
			0,
			0,
			uintptr(unsafe.Pointer(&reqSize)),
			0,
		)
		if reqSize < 8 || reqSize > 4096 {
			continue
		}

		buf := make([]byte, reqSize)
		*(*uint32)(unsafe.Pointer(&buf[0])) = 8
		r2, _, _ := procSetupDiGetDeviceInterfaceDetailW.Call(
			hDevInfo,
			uintptr(unsafe.Pointer(&ifData)),
			uintptr(unsafe.Pointer(&buf[0])),
			uintptr(reqSize),
			0,
			0,
		)
		if r2 == 0 {
			continue
		}

		u16 := unsafe.Slice((*uint16)(unsafe.Pointer(&buf[4])), (reqSize-4)/2)
		devPath := syscall.UTF16ToString(u16)
		low := strings.ToLower(devPath)
		if !strings.Contains(low, "2dc8") {
			continue
		}

		var pid uint16
		switch {
		case strings.Contains(low, "310b"):
			pid = ProductIDUltimate2XIn
		case strings.Contains(low, "6013"):
			pid = ProductIDUltimate2Dock
		case strings.Contains(low, "6012"):
			pid = ProductIDUltimate2USB
		case strings.Contains(low, "600f"):
			pid = ProductIDUltimate2BT
		case strings.Contains(low, "6011"):
			pid = ProductIDUltimate2BTRR
		case strings.Contains(low, "310a"):
			pid = ProductIDUltimate2C
		case strings.Contains(low, "6009"):
			pid = ProductIDPro3
		case strings.Contains(low, "3012"):
			pid = ProductIDUltimate24G
		case strings.Contains(low, "3013"):
			pid = ProductIDUltimate24GRR
		case strings.Contains(low, "6006"):
			pid = ProductIDUltimateBT
		}

		// Inspect HID Capabilities (UsagePage / Usage)
		p16, err := syscall.UTF16PtrFromString(devPath)
		if err != nil {
			continue
		}
		h, err := syscall.CreateFile(
			p16,
			0,
			syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE,
			nil,
			syscall.OPEN_EXISTING,
			0,
			0,
		)
		if err != nil || h == syscall.InvalidHandle {
			continue
		}

		var ppData uintptr
		rCap, _, _ := procHidDGetPreparsedData.Call(uintptr(h), uintptr(unsafe.Pointer(&ppData)))
		var caps hidpCaps
		if rCap != 0 && ppData != 0 {
			procHidPGetCaps.Call(ppData, uintptr(unsafe.Pointer(&caps)))
			procHidDFreePreparsedData.Call(ppData)
		}
		syscall.CloseHandle(h)

		ep.connected = true
		isVendorInterface := (caps.UsagePage == 0xFFA0 && caps.OutputReportByteLength >= 64) ||
			(caps.UsagePage >= 0xFF00 && (caps.OutputReportByteLength >= 32 || caps.FeatureReportByteLength >= 32)) ||
			strings.Contains(low, "mi_02") || pid == ProductIDUltimate2Dock
		if isVendorInterface {
			// Prefer active 310B/6012 vendor interface over idle 6013 dock receiver if both are present
			if ep.vendorHIDPath == "" || pid == ProductIDUltimate2XIn || pid == ProductIDUltimate2USB || caps.UsagePage == 0xFFA0 {
				ep.vendorHIDPath = devPath
				ep.vendorHIDPID = pid
			}
		}
		if (caps.UsagePage == 0x0001 && (caps.Usage == 0x0005 || caps.Usage == 0x0004)) || strings.Contains(low, "00001812") {
			if ep.gamepadHIDPath == "" || pid == ProductIDUltimate2XIn || pid == ProductIDUltimate2USB {
				ep.gamepadHIDPath = devPath
				ep.gamepadHIDPID = pid
			}
		}

		// Priority connection label
		if pid == ProductIDUltimate2XIn {
			ep.activePID = pid
			ep.connType = "2.4G Wireless Active"
		} else if pid == ProductIDUltimate2USB && ep.activePID != ProductIDUltimate2XIn {
			ep.activePID = pid
			if strings.Contains(low, "00001812") || strings.Contains(low, "bthle") {
				ep.connType = "Bluetooth LE"
			} else {
				ep.connType = "USB Wired"
			}
		} else if pid == ProductIDUltimate2Dock && ep.activePID == 0 {
			ep.activePID = pid
			ep.connType = "2.4G Dock / Receiver"
		} else if ep.activePID == 0 && pid != 0 {
			ep.activePID = pid
			ep.connType = "Wireless Connected"
		}
	}

	return ep
}

// write8BitDoVendorPacket writes a 64-byte packet to the 8BitDo Ultimate 2's UsagePage 0xFFA0 interface.
func write8BitDoVendorPacket(h syscall.Handle, outReportLen uint16, featReportLen uint16, pkt []byte) bool {
	if h == 0 || h == syscall.InvalidHandle || len(pkt) == 0 {
		return false
	}
	var written uint32
	if outReportLen > 0 {
		buf := make([]byte, outReportLen)
		copy(buf, pkt)
		r, _, _ := procWriteFileCtl.Call(
			uintptr(h),
			uintptr(unsafe.Pointer(&buf[0])),
			uintptr(outReportLen),
			uintptr(unsafe.Pointer(&written)),
			0,
		)
		if r != 0 && written == uint32(outReportLen) {
			return true
		}
		// Try with leading 0x00 report ID if pkt[0] wasn't accepted as the report ID
		buf0 := make([]byte, outReportLen)
		buf0[0] = 0x00
		copy(buf0[1:], pkt)
		r0, _, _ := procWriteFileCtl.Call(
			uintptr(h),
			uintptr(unsafe.Pointer(&buf0[0])),
			uintptr(outReportLen),
			uintptr(unsafe.Pointer(&written)),
			0,
		)
		if r0 != 0 && written == uint32(outReportLen) {
			return true
		}
		rOut, _, _ := procHidDSetOutputReport.Call(
			uintptr(h),
			uintptr(unsafe.Pointer(&buf[0])),
			uintptr(outReportLen),
		)
		if rOut != 0 {
			return true
		}
	}
	if featReportLen > 0 {
		fbuf := make([]byte, featReportLen)
		copy(fbuf, pkt)
		rf, _, _ := procHidDSetFeature.Call(
			uintptr(h),
			uintptr(unsafe.Pointer(&fbuf[0])),
			uintptr(featReportLen),
		)
		if rf != 0 {
			return true
		}
	}
	// Standard 64-byte raw write (as 8BitDoAdvance.dll WriteHid does for UsagePage 0xFFA0)
	buf64 := make([]byte, 64)
	copy(buf64, pkt)
	r, _, _ := procWriteFileCtl.Call(
		uintptr(h),
		uintptr(unsafe.Pointer(&buf64[0])),
		64,
		uintptr(unsafe.Pointer(&written)),
		0,
	)
	return r != 0 && written == 64
}

// sync8BitDoHardwareLEDs transmits the configured Fire Ring / Light-Tracing / 24-LED Ring packets
// to the 8BitDo Ultimate 2 vendor HID interface (UsagePage 0xFFA0).
func sync8BitDoHardwareLEDs(vendorPath string, pid uint16, cfg ControllerConfig, fg, bg openrgb.Color) bool {
	if vendorPath == "" {
		return false
	}
	p16, err := syscall.UTF16PtrFromString(vendorPath)
	if err != nil {
		return false
	}
	hWrite, err := syscall.CreateFile(
		p16,
		syscall.GENERIC_WRITE,
		syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE,
		nil,
		syscall.OPEN_EXISTING,
		0,
		0,
	)
	if err != nil || hWrite == syscall.InvalidHandle {
		return false
	}
	defer syscall.CloseHandle(hWrite)

	var ppData uintptr
	var caps hidpCaps
	rCap, _, _ := procHidDGetPreparsedData.Call(uintptr(hWrite), uintptr(unsafe.Pointer(&ppData)))
	if rCap != 0 && ppData != 0 {
		procHidPGetCaps.Call(ppData, uintptr(unsafe.Pointer(&caps)))
		procHidDFreePreparsedData.Call(ppData)
	}
	sendPkt := func(pkt []byte) bool {
		return write8BitDoVendorPacket(hWrite, caps.OutputReportByteLength, caps.FeatureReportByteLength, pkt)
	}

	// Switch controller into config report mode (cmd 0x0007, 0x0001) as S_ReadKey.s_swichReport(true) does
	_ = sendPkt(buildUltimate2ShortCmd(pid, 0x0007, 0x0001))
	time.Sleep(15 * time.Millisecond)

	slots := []int{1, 2, 3}
	if cfg.ProfileSlot >= 1 && cfg.ProfileSlot <= 3 {
		slots = []int{cfg.ProfileSlot}
	}

	var themeVal uint16
	switch cfg.LEDMode {
	case ControllerLEDOff:
		themeVal = 0
	case ControllerLEDTracing:
		themeVal = 1
	case ControllerLEDFireRing:
		themeVal = 2
	case ControllerLEDRing, ControllerLEDSyncRig:
		themeVal = 3
	default:
		themeVal = 3
	}

	ok := true
	for _, slot := range slots {
		switch cfg.LEDMode {
		case ControllerLEDTracing:
			for _, pkt := range buildUltimate2DynamicPackets(pid, slot, fg, bg) {
				if !sendPkt(pkt) {
					ok = false
				}
				time.Sleep(12 * time.Millisecond)
			}
		case ControllerLEDFireRing:
			for _, pkt := range buildUltimate2HotwheelPackets(pid, slot, fg, bg, cfg.LEDSpeed) {
				if !sendPkt(pkt) {
					ok = false
				}
				time.Sleep(12 * time.Millisecond)
			}
		case ControllerLEDRing, ControllerLEDSyncRig:
			var ring [24]openrgb.Color
			for i := 0; i < 24; i++ {
				// Smooth dual-tone gradient around both 12-LED thumbstick Fire Rings
				angle := float64(i%12) / 12.0 * 2.0 * math.Pi
				w := 0.5 + 0.5*math.Cos(angle)
				ring[i] = openrgb.Color{
					R: uint8(math.Round(float64(fg.R)*w + float64(bg.R)*(1.0-w))),
					G: uint8(math.Round(float64(fg.G)*w + float64(bg.G)*(1.0-w))),
					B: uint8(math.Round(float64(fg.B)*w + float64(bg.B)*(1.0-w))),
				}
			}
			for _, pkt := range buildUltimate2SinglePackets(pid, slot, ring) {
				if !sendPkt(pkt) {
					ok = false
				}
				time.Sleep(12 * time.Millisecond)
			}
		case ControllerLEDOff:
			var darkRing [24]openrgb.Color
			for _, pkt := range buildUltimate2SinglePackets(pid, slot, darkRing) {
				_ = sendPkt(pkt)
				time.Sleep(10 * time.Millisecond)
			}
		}

		// Select active LED theme mode (0=Off, 1=Tracing, 2=Fire Ring, 3=Single/Ring)
		if !sendPkt(buildUltimate2ThemeSelectPacket(pid, themeVal)) {
			ok = false
		}
		time.Sleep(12 * time.Millisecond)
	}

	// Return controller to normal report mode (cmd 0x0007, 0x0000)
	_ = sendPkt(buildUltimate2ShortCmd(pid, 0x0007, 0x0000))
	return ok
}

func (ct *controllerTracker) runLoop() {
	var lastEndpointScan time.Time
	var ep eightBitDoHIDEndpoints
	var lastStateSave time.Time

	ticker := time.NewTicker(16 * time.Millisecond) // ~60 Hz input polling
	defer ticker.Stop()

	for now := range ticker.C {
		// Re-scan PnP HID endpoints every 1.5s
		if lastEndpointScan.IsZero() || now.Sub(lastEndpointScan) >= 1500*time.Millisecond {
			lastEndpointScan = now
			ep = discover8BitDoEndpoints()
		}

		// Poll XInput (covers 2.4G Wireless XInput mode & Wired XInput mode)
		gp, xinOK := pollXInputGamepad()

		ct.mu.Lock()
		ct.reloadConfigLocked()

		ct.connected = ep.connected || xinOK
		ct.vendorHIDPath = ep.vendorHIDPath
		ct.vendorHIDReady = ep.vendorHIDPath != ""
		ct.gamepadReady = xinOK || ep.gamepadHIDPath != ""
		if xinOK && (ep.activePID == ProductIDUltimate2XIn || ep.activePID == ProductIDUltimate2Dock || ep.activePID == 0) {
			ct.connType = "2.4G Wireless Active"
			if ep.activePID != 0 {
				ct.activePID = ep.activePID
			} else {
				ct.activePID = ProductIDUltimate2XIn
			}
		} else {
			ct.connType = ep.connType
			ct.activePID = ep.activePID
		}

		if xinOK {
			lt := float64(gp.bLeftTrigger) / 255.0
			rt := float64(gp.bRightTrigger) / 255.0
			lx := math.Max(-1.0, math.Min(1.0, float64(gp.sThumbLX)/32767.0))
			ly := math.Max(-1.0, math.Min(1.0, float64(gp.sThumbLY)/32767.0))
			rx := math.Max(-1.0, math.Min(1.0, float64(gp.sThumbRX)/32767.0))
			ry := math.Max(-1.0, math.Min(1.0, float64(gp.sThumbRY)/32767.0))
			ct.updateInputLocked(gp.wButtons, lt, rt, lx, ly, rx, ry, now)
		} else {
			ct.updateInputLocked(0, 0, 0, 0, 0, 0, 0, now)
		}

		// Determine if we should push a hardware Fire Ring update to the 8BitDo vendor HID interface
		fg, bg := ct.resolveTargetLEDColorLocked()
		cfg := ct.cfg
		vendorPath := ct.vendorHIDPath
		vendorPID := ep.vendorHIDPID
		colorDist := math.Abs(float64(fg.R)-float64(ct.lastHWColor.R)) +
			math.Abs(float64(fg.G)-float64(ct.lastHWColor.G)) +
			math.Abs(float64(fg.B)-float64(ct.lastHWColor.B))

		needHWSync := ct.vendorHIDReady && (ct.forceHWSync ||
			cfg.LEDMode != ct.lastHWMode ||
			cfg.LEDSpeed != ct.lastHWSpeed ||
			(colorDist >= 24.0 && now.Sub(ct.lastHWWriteAt) >= 2500*time.Millisecond) ||
			now.Sub(ct.lastHWWriteAt) >= 20*time.Second)

		if needHWSync {
			ct.forceHWSync = false
			ct.lastHWWriteAt = now
			ct.lastHWMode = cfg.LEDMode
			ct.lastHWColor = fg
			ct.lastHWSpeed = cfg.LEDSpeed
		}

		shouldWriteState := now.Sub(lastStateSave) >= 350*time.Millisecond
		var stSnapshot ControllerStatus
		if shouldWriteState {
			lastStateSave = now
			stSnapshot = ct.snapshotStatusLocked()
		}
		ct.mu.Unlock()

		if needHWSync && vendorPath != "" {
			synced := sync8BitDoHardwareLEDs(vendorPath, vendorPID, cfg, fg, bg)
			ct.mu.Lock()
			ct.hwLEDSynced = synced
			stSnapshot = ct.snapshotStatusLocked()
			ct.mu.Unlock()
			shouldWriteState = true
		}

		if shouldWriteState {
			if data, err := json.Marshal(stSnapshot); err == nil {
				_ = os.WriteFile(controllerLiveStateFilePath(), data, 0644)
			}
		}
	}
}

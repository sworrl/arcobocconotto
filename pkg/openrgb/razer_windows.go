//go:build windows

package openrgb

import (
	"fmt"
	"log"
	"os"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

const (
	RazerVendorID   = 0x1532
	RazerReportSize = 91 // 1-byte HID Report ID (0x00) + 90-byte struct razer_report
	RazerNumLEDs    = 11 // 0: Logo, 1: Scroll Wheel, 2..10: 9-LED Underglow Strip
)

var (
	razerHidDLL      = syscall.NewLazyDLL("hid.dll")
	razerSetupapiDLL = syscall.NewLazyDLL("setupapi.dll")

	procRazerHidDGetHidGuid                   = razerHidDLL.NewProc("HidD_GetHidGuid")
	procRazerHidDSetFeature                   = razerHidDLL.NewProc("HidD_SetFeature")
	procRazerHidDGetPreparsedData             = razerHidDLL.NewProc("HidD_GetPreparsedData")
	procRazerHidDFreePreparsedData            = razerHidDLL.NewProc("HidD_FreePreparsedData")
	procRazerHidPGetCaps                      = razerHidDLL.NewProc("HidP_GetCaps")
	procRazerSetupDiGetClassDevsW             = razerSetupapiDLL.NewProc("SetupDiGetClassDevsW")
	procRazerSetupDiEnumDeviceInterfaces      = razerSetupapiDLL.NewProc("SetupDiEnumDeviceInterfaces")
	procRazerSetupDiGetDeviceInterfaceDetailW = razerSetupapiDLL.NewProc("SetupDiGetDeviceInterfaceDetailW")
	procRazerSetupDiDestroyDeviceInfoList     = razerSetupapiDLL.NewProc("SetupDiDestroyDeviceInfoList")
)

type razerGUID struct {
	Data1 uint32
	Data2 uint16
	Data3 uint16
	Data4 [8]byte
}

type razerSpDeviceInterfaceData struct {
	cbSize             uint32
	InterfaceClassGuid razerGUID
	Flags              uint32
	Reserved           uintptr
}

type razerHidpCaps struct {
	Usage                     uint16
	UsagePage                 uint16
	InputReportByteLength     uint16
	OutputReportByteLength    uint16
	FeatureReportByteLength   uint16
	Reserved                  [17]uint16
	NumberLinkCollectionNodes uint16
	NumberInputButtonCaps     uint16
	NumberInputValueCaps      uint16
	NumberInputDataIndices    uint16
	NumberOutputButtonCaps    uint16
	NumberOutputValueCaps     uint16
	NumberOutputDataIndices   uint16
	NumberFeatureButtonCaps   uint16
	NumberFeatureValueCaps    uint16
	NumberFeatureDataIndices  uint16
}

// DirectRazerMouse drives Razer Chroma Extended Matrix mice (e.g., Razer Basilisk V3 1532:0099)
// directly via native Windows HID Feature Reports (91 bytes on MI_03) without needing OpenRGB.
type DirectRazerMouse struct {
	mu          sync.Mutex
	fd          *os.File
	path        string
	txID        byte
	lastProbe   time.Time
	lastWrite   time.Time
	lastBright  time.Time
	wasBlackout bool
	lastSent    [RazerNumLEDs]Color
	hasSent     bool
}

func NewDirectRazerMouse() *DirectRazerMouse {
	m := &DirectRazerMouse{
		txID: 0x1F,
	}
	m.openLocked()
	return m
}

func buildRazerPacket(txID, cmdClass, cmdID, dataSize byte, args []byte) [RazerReportSize]byte {
	var pkt [RazerReportSize]byte
	pkt[0] = 0x00 // Windows HID Report ID 0
	pkt[1] = 0x00 // status
	pkt[2] = txID // transaction_id (0x1F for Basilisk V3 / V2 / Ultimate)
	pkt[3] = 0x00 // remaining_packets hi
	pkt[4] = 0x00 // remaining_packets lo
	pkt[5] = 0x00 // protocol_type
	pkt[6] = dataSize
	pkt[7] = cmdClass
	pkt[8] = cmdID
	if len(args) > 0 {
		maxArgs := len(args)
		if maxArgs > 80 {
			maxArgs = 80
		}
		copy(pkt[9:9+maxArgs], args[:maxArgs])
	}
	var crc byte
	for i := 3; i < 89; i++ {
		crc ^= pkt[i]
	}
	pkt[89] = crc
	pkt[90] = 0x00
	return pkt
}

func (m *DirectRazerMouse) setFeatureLocked(pkt *[RazerReportSize]byte) error {
	if m.fd == nil {
		return fmt.Errorf("razer mouse handle closed")
	}
	r, _, err := procRazerHidDSetFeature.Call(
		m.fd.Fd(),
		uintptr(unsafe.Pointer(&pkt[0])),
		uintptr(RazerReportSize),
	)
	if r == 0 {
		time.Sleep(2 * time.Millisecond)
		r, _, err = procRazerHidDSetFeature.Call(
			m.fd.Fd(),
			uintptr(unsafe.Pointer(&pkt[0])),
			uintptr(RazerReportSize),
		)
		if r == 0 {
			return fmt.Errorf("HidD_SetFeature Razer: %v", err)
		}
	}
	return nil
}

func (m *DirectRazerMouse) openLocked() bool {
	if m.fd != nil {
		return true
	}
	now := time.Now()
	if !m.lastProbe.IsZero() && now.Sub(m.lastProbe) < 2*time.Second {
		return false
	}
	m.lastProbe = now

	var hidGuid razerGUID
	procRazerHidDGetHidGuid.Call(uintptr(unsafe.Pointer(&hidGuid)))

	hDevInfo, _, _ := procRazerSetupDiGetClassDevsW.Call(
		uintptr(unsafe.Pointer(&hidGuid)),
		0,
		0,
		0x12, // DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
	)
	if hDevInfo == 0 || hDevInfo == ^uintptr(0) {
		return false
	}
	defer procRazerSetupDiDestroyDeviceInfoList.Call(hDevInfo)

	// Priority PIDs: Basilisk V3 (0099), Basilisk V3 35K (00cb), Basilisk V3 Pro (00aa/00ab), Basilisk V2 (0084)
	for idx := uint32(0); idx < 256; idx++ {
		var ifData razerSpDeviceInterfaceData
		ifData.cbSize = uint32(unsafe.Sizeof(ifData))
		r, _, _ := procRazerSetupDiEnumDeviceInterfaces.Call(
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
		procRazerSetupDiGetDeviceInterfaceDetailW.Call(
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
		r2, _, _ := procRazerSetupDiGetDeviceInterfaceDetailW.Call(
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
		lowerPath := strings.ToLower(devPath)
		if !strings.Contains(lowerPath, "vid_1532&") {
			continue
		}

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
		matched := false
		r3, _, _ := procRazerHidDGetPreparsedData.Call(uintptr(h), uintptr(unsafe.Pointer(&ppData)))
		if r3 != 0 && ppData != 0 {
			var caps razerHidpCaps
			procRazerHidPGetCaps.Call(ppData, uintptr(unsafe.Pointer(&caps)))
			procRazerHidDFreePreparsedData.Call(ppData)
			if int(caps.FeatureReportByteLength) == RazerReportSize {
				// Probe by setting Extended Matrix Brightness to 255 (0xFF)
				brightPkt := buildRazerPacket(0x1F, 0x0F, 0x04, 0x03, []byte{0x01, 0x00, 0xFF})
				sr, _, _ := procRazerHidDSetFeature.Call(
					uintptr(h),
					uintptr(unsafe.Pointer(&brightPkt[0])),
					uintptr(RazerReportSize),
				)
				if sr != 0 {
					m.fd = os.NewFile(uintptr(h), devPath)
					m.path = devPath
					m.txID = 0x1F
					m.lastBright = now
					m.hasSent = false
					log.Printf("[razer-win] Bound to Razer Chroma mouse on %s (FeatureLen=%d)", devPath, caps.FeatureReportByteLength)
					matched = true
				}
			}
		}
		if matched {
			return true
		}
		syscall.CloseHandle(h)
	}
	return false
}

func (m *DirectRazerMouse) IsConnected() bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.fd != nil {
		return true
	}
	return m.openLocked()
}

func (m *DirectRazerMouse) UpdateLEDs(colors []Color, force bool) bool {
	m.mu.Lock()
	defer m.mu.Unlock()

	if m.fd == nil && !m.openLocked() {
		return false
	}

	var frame [RazerNumLEDs]Color
	allBlack := true
	for i := 0; i < RazerNumLEDs; i++ {
		if i < len(colors) {
			frame[i] = colors[i]
		}
		if frame[i].R > 0 || frame[i].G > 0 || frame[i].B > 0 {
			allBlack = false
		}
	}

	now := time.Now()
	needHeal := now.Sub(m.lastBright) >= 3*time.Second || (m.wasBlackout != allBlack)
	if !force && !needHeal && m.hasSent && frame == m.lastSent {
		return true
	}
	if !force && !needHeal && !m.lastWrite.IsZero() && now.Sub(m.lastWrite) < 28*time.Millisecond {
		return true
	}

	if needHeal {
		var targetBright byte = 0xFF
		if allBlack {
			targetBright = 0x00
		}
		brightPkt := buildRazerPacket(m.txID, 0x0F, 0x04, 0x03, []byte{0x01, 0x00, targetBright})
		if err := m.setFeatureLocked(&brightPkt); err != nil {
			_ = m.fd.Close()
			m.fd = nil
			m.hasSent = false
			return false
		}
		time.Sleep(800 * time.Microsecond)
		m.lastBright = now
		m.wasBlackout = allBlack
	}

	// Build 11-LED custom frame (row=0, start_col=0, stop_col=10)
	args := make([]byte, 5+RazerNumLEDs*3)
	args[0] = 0x00 // frame id hi
	args[1] = 0x00 // frame id lo
	args[2] = 0x00 // row_index = 0
	args[3] = 0x00 // start_col = 0
	args[4] = 0x0A // stop_col = 10 (11 LEDs inclusive)
	for i := 0; i < RazerNumLEDs; i++ {
		args[5+i*3+0] = frame[i].R
		args[5+i*3+1] = frame[i].G
		args[5+i*3+2] = frame[i].B
	}

	framePkt := buildRazerPacket(m.txID, 0x0F, 0x03, 0x47, args)
	if err := m.setFeatureLocked(&framePkt); err != nil {
		_ = m.fd.Close()
		m.fd = nil
		m.hasSent = false
		return false
	}

	time.Sleep(600 * time.Microsecond)

	// Commit / draw custom matrix frame (effect_id = 0x08)
	drawPkt := buildRazerPacket(m.txID, 0x0F, 0x02, 0x0C, []byte{0x00, 0x00, 0x08})
	if err := m.setFeatureLocked(&drawPkt); err != nil {
		_ = m.fd.Close()
		m.fd = nil
		m.hasSent = false
		return false
	}

	m.lastSent = frame
	m.hasSent = true
	m.lastWrite = time.Now()
	return true
}

func (m *DirectRazerMouse) Close() error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.fd != nil {
		err := m.fd.Close()
		m.fd = nil
		return err
	}
	return nil
}

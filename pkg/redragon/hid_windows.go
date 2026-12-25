//go:build windows

package redragon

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

var (
	modUser32   = syscall.NewLazyDLL("user32.dll")
	modHid      = syscall.NewLazyDLL("hid.dll")
	modSetupAPI = syscall.NewLazyDLL("setupapi.dll")

	procGetKeyState                      = modUser32.NewProc("GetKeyState")
	procHidDGetHidGuid                   = modHid.NewProc("HidD_GetHidGuid")
	procHidDSetFeature                   = modHid.NewProc("HidD_SetFeature")
	procHidDSetOutputReport              = modHid.NewProc("HidD_SetOutputReport")
	procHidDGetPreparsedData             = modHid.NewProc("HidD_GetPreparsedData")
	procHidDFreePreparsedData            = modHid.NewProc("HidD_FreePreparsedData")
	procHidPGetCaps                      = modHid.NewProc("HidP_GetCaps")
	procSetupDiGetClassDevsW             = modSetupAPI.NewProc("SetupDiGetClassDevsW")
	procSetupDiEnumDeviceInterfaces      = modSetupAPI.NewProc("SetupDiEnumDeviceInterfaces")
	procSetupDiGetDeviceInterfaceDetailW = modSetupAPI.NewProc("SetupDiGetDeviceInterfaceDetailW")
	procSetupDiDestroyDeviceInfoList     = modSetupAPI.NewProc("SetupDiDestroyDeviceInfoList")

	handleFeatureLen syncMap
)

type syncMap struct {
	mu sync.RWMutex
	m  map[uintptr]int
}

func setHandleFeatureLen(fd uintptr, flen int) {
	handleFeatureLen.mu.Lock()
	defer handleFeatureLen.mu.Unlock()
	if handleFeatureLen.m == nil {
		handleFeatureLen.m = make(map[uintptr]int)
	}
	handleFeatureLen.m[fd] = flen
}

func getHandleFeatureLen(fd uintptr, fallback int) int {
	handleFeatureLen.mu.RLock()
	defer handleFeatureLen.mu.RUnlock()
	if handleFeatureLen.m != nil {
		if v, ok := handleFeatureLen.m[fd]; ok && v > 0 {
			return v
		}
	}
	return fallback
}

type guid struct {
	Data1 uint32
	Data2 uint16
	Data3 uint16
	Data4 [8]byte
}

type spDeviceInterfaceData struct {
	cbSize             uint32
	InterfaceClassGuid guid
	Flags              uint32
	Reserved           uintptr
}

type hidpCaps struct {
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

func ReadLatchState() LatchState {
	keyOn := func(vk uintptr) bool {
		r, _, _ := procGetKeyState.Call(vk)
		return (r & 1) != 0
	}
	return LatchState{
		CapsLock:   keyOn(0x14),
		NumLock:    keyOn(0x90),
		ScrollLock: keyOn(0x91),
		Phase:      0,
	}
}

func enumHIDPaths(vid, pid uint16) []string {
	var hidGuid guid
	procHidDGetHidGuid.Call(uintptr(unsafe.Pointer(&hidGuid)))

	hDevInfo, _, _ := procSetupDiGetClassDevsW.Call(
		uintptr(unsafe.Pointer(&hidGuid)),
		0,
		0,
		0x12,
	)
	if hDevInfo == 0 || hDevInfo == ^uintptr(0) {
		return nil
	}
	defer procSetupDiDestroyDeviceInfoList.Call(hDevInfo)

	needle := fmt.Sprintf("vid_%04x&pid_%04x", vid, pid)
	var out []string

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
		if strings.Contains(strings.ToLower(devPath), needle) {
			out = append(out, devPath)
		}
	}
	return out
}

func openHIDFeatureHandle(vid, pid uint16, probePkt []byte) (*os.File, string) {
	paths := enumHIDPaths(vid, pid)
	for _, p := range paths {
		p16, err := syscall.UTF16PtrFromString(p)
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
		r, _, _ := procHidDGetPreparsedData.Call(uintptr(h), uintptr(unsafe.Pointer(&ppData)))
		if r != 0 && ppData != 0 {
			var caps hidpCaps
			procHidPGetCaps.Call(ppData, uintptr(unsafe.Pointer(&caps)))
			procHidDFreePreparsedData.Call(ppData)
			flen := int(caps.FeatureReportByteLength)
			if flen >= len(probePkt) && len(probePkt) > 0 {
				if len(probePkt) == PacketSize && flen != PacketSize {
					syscall.CloseHandle(h)
					continue
				}
				buf := make([]byte, flen)
				copy(buf, probePkt)
				sr, _, serr := procHidDSetFeature.Call(uintptr(h), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)))
				log.Printf("[hid-win] %04x:%04x path=%s UsagePage=0x%04x Usage=0x%04x FeatureLen=%d probe(0x%02x)=%d (%v)",
					vid, pid, p, caps.UsagePage, caps.Usage, caps.FeatureReportByteLength, probePkt[0], sr, serr)
				if sr != 0 {
					setHandleFeatureLen(uintptr(h), flen)
					return os.NewFile(uintptr(h), p), p
				}
			}
		}
		syscall.CloseHandle(h)
	}
	return nil, ""
}

func (d *Device) openLightBar8911() {
	if d.lightbarFD != nil {
		d.ensureLightBarBlenderStarted()
		return
	}
	probe := []byte{ITEReportID8911, ITECmdLightBar, ITELightBarSpeed, 0x03}
	fd, p := openHIDFeatureHandle(VendorIDITE, ProductIDITE8911, probe)
	if fd != nil {
		d.lightbarFD = fd
		d.lightbarPath = p
		d.ensureLightBarBlenderStarted()
	}
}

func (d *Device) openRedragon() bool {
	if d.redragonFD != nil {
		return true
	}
	pidPriority := []uint16{ProductIDUSB, ProductID24G, ProductIDBT}
	for _, targetPID := range pidPriority {
		repIDs := []byte{ReportIDVendorAlt, ReportIDVendorUSB}
		if targetPID == ProductID24G {
			repIDs = []byte{ReportIDVendorUSB, ReportIDVendorAlt}
		}
		for _, repID := range repIDs {
			probe := make([]byte, PacketSize)
			probe[0] = repID
			probe[1] = CmdAuth
			probe[4] = 0x01
			probe[6] = byte(len(password))
			probe[7] = byte(len(password) >> 8)
			copy(probe[8:], password)
			if fd, p := openHIDFeatureHandle(VendorID, targetPID, probe); fd != nil {
				time.Sleep(20 * time.Millisecond)
				d.redragonFD = fd
				d.redragonPath = p
				d.redragonRepID = repID
				d.redragonAuthed = true
				log.Printf("[redragon] Bound to external Redragon K762 PRO on %s (reportID=0x%02x)", p, repID)
				d.syncRedragonClockLocked(true)
				return true
			}
		}
	}
	return false
}

func FindDevice() (*Device, error) {
	probe8910 := []byte{ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0, 0, 0}
	if fd, p := openHIDFeatureHandle(VendorIDITE, ProductIDITE8910, probe8910); fd != nil {
		dev := &Device{
			fd:         fd,
			path:       p,
			reportID:   ITEReportID8910,
			isClevoITE: true,
		}
		dev.openLightBar8911()
		dev.openRedragon()
		_ = dev.Authenticate()
		_ = dev.SyncLatchLEDs(true)
		return dev, nil
	}

	dev := &Device{}
	if dev.openRedragon() {
		dev.fd = dev.redragonFD
		dev.path = dev.redragonPath
		dev.reportID = dev.redragonRepID
		dev.authed = true
		_ = dev.SyncLatchLEDs(true)
		return dev, nil
	}
	return nil, fmt.Errorf("neither Clevo ITE 8910 nor Redragon K762 PRO found on Windows HID")
}

func (d *Device) sendITE829x(fd *os.File, repID, cmd, d0, d1, d2, d3 byte) error {
	if fd == nil {
		return fmt.Errorf("nil HID handle")
	}
	flen := getHandleFeatureLen(fd.Fd(), ITEPacketSize)
	buf := make([]byte, flen)
	buf[0] = repID
	buf[1] = cmd
	buf[2] = d0
	buf[3] = d1
	buf[4] = d2
	buf[5] = d3
	r, _, err := procHidDSetFeature.Call(fd.Fd(), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)))
	if r == 0 {
		return fmt.Errorf("HidD_SetFeature ITE 8910 (len=%d): %v", len(buf), err)
	}
	return nil
}

func (d *Device) sendLightBar8911Raw(cmd, d0, d1 byte) error {
	if d.lightbarFD == nil {
		d.openLightBar8911()
		if d.lightbarFD == nil {
			return fmt.Errorf("lightbar 8911 not open")
		}
	}
	flen := getHandleFeatureLen(d.lightbarFD.Fd(), ITELightBarPacketSize)
	var stackBuf [32]byte
	var buf []byte
	if flen <= len(stackBuf) {
		buf = stackBuf[:flen]
	} else {
		buf = make([]byte, flen)
	}
	buf[0] = ITEReportID8911
	buf[1] = cmd
	buf[2] = d0
	buf[3] = d1
	r, _, err := procHidDSetFeature.Call(d.lightbarFD.Fd(), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)))
	if r == 0 {
		_ = d.lightbarFD.Close()
		d.lightbarFD = nil
		return fmt.Errorf("HidD_SetFeature LightBar 8911 (len=%d): %v", len(buf), err)
	}
	return nil
}

func (d *Device) sendLightBar8911(cmd, d0, d1 byte) error {
	if err := d.sendLightBar8911Raw(cmd, d0, d1); err != nil {
		return err
	}
	time.Sleep(4 * time.Millisecond)
	return nil
}

func (d *Device) setFeatureHandle(fd *os.File, pkt []byte) error {
	if fd == nil || len(pkt) == 0 {
		return fmt.Errorf("nil file descriptor")
	}
	flen := getHandleFeatureLen(fd.Fd(), len(pkt))
	buf := make([]byte, flen)
	copy(buf, pkt)
	r, _, err := procHidDSetFeature.Call(fd.Fd(), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)))
	if r == 0 {
		return fmt.Errorf("HidD_SetFeature: %v", err)
	}
	return nil
}

func (d *Device) setFeature(pkt []byte) error {
	return d.setFeatureHandle(d.fd, pkt)
}
//go:build linux

package redragon

import (
	"fmt"
	"log"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

var (
	sysfsLatchOnce sync.Once
	capsPaths      []string
	numPaths       []string
	scrollPaths    []string
)

func initSysfsLatchPaths() {
	resolve := func(ledName string) []string {
		// Prefer physical i8042 AT keyboard LEDs first if available
		matches, _ := filepath.Glob("/sys/devices/platform/i8042/serio*/input/input*/input*::" + ledName + "/brightness")
		if len(matches) > 0 {
			return matches
		}
		matches, _ = filepath.Glob("/sys/class/leds/input*::" + ledName + "/brightness")
		return matches
	}
	capsPaths = resolve("capslock")
	numPaths = resolve("numlock")
	scrollPaths = resolve("scrolllock")
}

// ReadLatchState reads the current ON/OFF state of Caps Lock, Num Lock, and Scroll Lock from sysfs.
func ReadLatchState() LatchState {
	sysfsLatchOnce.Do(initSysfsLatchPaths)
	readAny := func(paths []string) bool {
		for _, p := range paths {
			if data, err := os.ReadFile(p); err == nil {
				s := strings.TrimSpace(string(data))
				if s != "" && s != "0" {
					return true
				}
			}
		}
		return false
	}
	caps := readAny(capsPaths)
	num := readAny(numPaths)
	scroll := readAny(scrollPaths)
	return LatchState{
		CapsLock:   caps,
		NumLock:    num,
		ScrollLock: scroll,
		Phase:      0,
	}
}

func (d *Device) openLightBar8911() {
	if d.lightbarFD != nil {
		d.ensureLightBarBlenderStarted()
		return
	}
	for i := 0; i < 20; i++ {
		path := fmt.Sprintf("/dev/hidraw%d", i)
		fd, err := os.OpenFile(path, os.O_RDWR|syscall.O_NONBLOCK, 0)
		if err != nil {
			continue
		}
		vid, pid, err := getHIDRawInfo(fd)
		if err != nil {
			fd.Close()
			continue
		}
		if vid == VendorIDITE && pid == ProductIDITE8911 {
			d.lightbarFD = fd
			d.lightbarPath = path
			d.ensureLightBarBlenderStarted()
			return
		}
		fd.Close()
	}
}

func (d *Device) openRedragon() bool {
	if d.redragonFD != nil {
		return true
	}
	pidPriority := []uint16{ProductIDUSB, ProductID24G, ProductIDBT}
	for _, targetPID := range pidPriority {
		for i := 0; i < 20; i++ {
			path := fmt.Sprintf("/dev/hidraw%d", i)
			fd, err := os.OpenFile(path, os.O_RDWR|syscall.O_NONBLOCK, 0)
			if err != nil {
				continue
			}
			vid, pid, err := getHIDRawInfo(fd)
			if err != nil || vid != VendorID || pid != targetPID {
				fd.Close()
				continue
			}
			rdescSize, err := getReportDescSize(fd)
			if err != nil || rdescSize < 100 {
				fd.Close()
				continue
			}
			repIDs := []byte{ReportIDVendorAlt, ReportIDVendorUSB}
			if pid == ProductID24G {
				repIDs = []byte{ReportIDVendorUSB, ReportIDVendorAlt}
			}
			for _, repID := range repIDs {
				pkt := make([]byte, PacketSize)
				pkt[0] = repID
				pkt[1] = CmdAuth
				pkt[4] = 0x01
				pkt[6] = byte(len(password))
				pkt[7] = byte(len(password) >> 8)
				copy(pkt[8:], password)
				if err := d.setFeatureHandle(fd, pkt); err == nil {
					time.Sleep(20 * time.Millisecond)
					d.redragonFD = fd
					d.redragonPath = path
					d.redragonRepID = repID
					d.redragonAuthed = true
					log.Printf("[redragon] Bound to external Redragon K762 PRO on %s (reportID=0x%02x)", path, repID)
					d.syncRedragonClockLocked(true)
					return true
				}
			}
			fd.Close()
		}
	}
	return false
}

func FindDevice() (*Device, error) {
	// 1. Check for Clevo X580WNT-G ITE 829x (048d:8910) per-key RGB keyboard controller first
	for i := 0; i < 20; i++ {
		path := fmt.Sprintf("/dev/hidraw%d", i)
		fd, err := os.OpenFile(path, os.O_RDWR|syscall.O_NONBLOCK, 0)
		if err != nil {
			continue
		}
		vid, pid, err := getHIDRawInfo(fd)
		if err != nil {
			fd.Close()
			continue
		}
		if vid == VendorIDITE && pid == ProductIDITE8910 {
			dev := &Device{
				fd:         fd,
				path:       path,
				reportID:   ITEReportID8910,
				isClevoITE: true,
			}
			dev.openLightBar8911()
			dev.openRedragon()
			_ = dev.Authenticate()
			_ = dev.SyncLatchLEDs(true)
			return dev, nil
		}
		fd.Close()
	}

	// 2. Fallback to Redragon K762 PRO: wired USB (0x019d), 2.4G dongle (0x0150), BT (0x0040)
	dev := &Device{}
	if dev.openRedragon() {
		dev.fd = dev.redragonFD
		dev.path = dev.redragonPath
		dev.reportID = dev.redragonRepID
		dev.authed = true
		_ = dev.SyncLatchLEDs(true)
		return dev, nil
	}
	return nil, fmt.Errorf("neither Clevo ITE 8910 nor Redragon K762 PRO found on hidraw")
}


func (d *Device) sendITE829x(fd *os.File, repID, cmd, d0, d1, d2, d3 byte) error {
	pkt := []byte{repID, cmd, d0, d1, d2, d3}
	size := uintptr(len(pkt))
	request := uintptr(0xC0004806) | (size << 16)
	_, _, errno := syscall.Syscall(syscall.SYS_IOCTL, fd.Fd(), request, uintptr(unsafe.Pointer(&pkt[0])))
	if errno != 0 {
		return fmt.Errorf("SetFeature ITE: %w", errno)
	}
	return nil
}

// sendLightBar8911Raw sends a 17-byte Feature Report 0xCD to the Clevo X580WNT-G rear LED strips
// (ITE 048d:8911, FnKey.LightBar_X58) without artificial post-write sleep so the high-speed
// Sigma-Delta blender can modulate adjacent hardware palette colors flicker-free.
func (d *Device) sendLightBar8911Raw(cmd, d0, d1 byte) error {
	if d.lightbarFD == nil {
		d.openLightBar8911()
		if d.lightbarFD == nil {
			return fmt.Errorf("lightbar 8911 not open")
		}
	}
	var pkt [ITELightBarPacketSize]byte
	pkt[0] = ITEReportID8911
	pkt[1] = cmd
	pkt[2] = d0
	pkt[3] = d1
	size := uintptr(ITELightBarPacketSize)
	request := uintptr(0xC0004806) | (size << 16)
	_, _, errno := syscall.Syscall(syscall.SYS_IOCTL, d.lightbarFD.Fd(), request, uintptr(unsafe.Pointer(&pkt[0])))
	if errno != 0 {
		_ = d.lightbarFD.Close()
		d.lightbarFD = nil
		return fmt.Errorf("SetFeature LightBar 8911: %w", errno)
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
	if fd == nil {
		return fmt.Errorf("nil file descriptor")
	}
	size := uintptr(len(pkt))
	request := uintptr(0xC0004806) | (size << 16)
	_, _, errno := syscall.Syscall(syscall.SYS_IOCTL, fd.Fd(), request, uintptr(unsafe.Pointer(&pkt[0])))
	if errno != 0 {
		return fmt.Errorf("SetFeature: %w", errno)
	}
	return nil
}

func (d *Device) setFeature(pkt []byte) error {
	return d.setFeatureHandle(d.fd, pkt)
}

func getHIDRawInfo(f *os.File) (vid, pid uint16, err error) {
	buf := make([]byte, 8)
	_, _, errno := syscall.Syscall(syscall.SYS_IOCTL, f.Fd(), 0x80084803, uintptr(unsafe.Pointer(&buf[0])))
	if errno != 0 {
		return 0, 0, errno
	}
	vid = uint16(buf[4]) | uint16(buf[5])<<8
	pid = uint16(buf[6]) | uint16(buf[7])<<8
	return
}

func getReportDescSize(f *os.File) (int, error) {
	buf := make([]byte, 4)
	_, _, errno := syscall.Syscall(syscall.SYS_IOCTL, f.Fd(), 0x80044801, uintptr(unsafe.Pointer(&buf[0])))
	if errno != 0 {
		return 0, errno
	}
	return int(buf[0]) | int(buf[1])<<8 | int(buf[2])<<16 | int(buf[3])<<24, nil
}

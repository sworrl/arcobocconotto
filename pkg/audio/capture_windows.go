//go:build windows

package audio

import (
	"encoding/binary"
	"fmt"
	"math"
	"runtime"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

// AudioState holds normalized FFT frequency bands, drum transients, and rhythm energy.
type AudioState struct {
	Level      float64    `json:"level"`
	Beat       float64    `json:"beat"`
	Bands      [8]float64 `json:"bands"`
	LastUpdate time.Time  `json:"last_update"`
}

// TrackClockSnapshot provides cross-device playback state for silent BPM sync when loopback is idle.
type TrackClockSnapshot struct {
	Active     bool
	IsPlaying  bool
	Title      string
	Artist     string
	StyleHint  string
	BPM        float64
	Energy     float64
	PositionMs int64
	DurationMs int64
	UpdatedAt  time.Time
}

var (
	trackClockMu   sync.RWMutex
	trackClockSnap TrackClockSnapshot
)

// UpdateTrackClockSnapshot updates the live Spotify/Media Connect timeline used by silent BPM fallback.
func UpdateTrackClockSnapshot(snap TrackClockSnapshot) {
	trackClockMu.Lock()
	trackClockSnap = snap
	trackClockMu.Unlock()
}

func getTrackClockSnapshot() TrackClockSnapshot {
	trackClockMu.RLock()
	defer trackClockMu.RUnlock()
	return trackClockSnap
}

// Windows CoreAudio / WASAPI GUIDs & Constants
var (
	clsidMMDeviceEnumerator = windows.GUID{
		Data1: 0xBCDE0395, Data2: 0xE52F, Data3: 0x467C,
		Data4: [8]byte{0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E},
	}
	iidIMMDeviceEnumerator = windows.GUID{
		Data1: 0xA95664D2, Data2: 0x9614, Data3: 0x4F35,
		Data4: [8]byte{0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6},
	}
	iidIAudioClient = windows.GUID{
		Data1: 0x1CB9AD4C, Data2: 0xDBFA, Data3: 0x4C32,
		Data4: [8]byte{0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2},
	}
	iidIAudioCaptureClient = windows.GUID{
		Data1: 0xC8ADBD64, Data2: 0xE71E, Data3: 0x48A0,
		Data4: [8]byte{0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17},
	}
	iidIAudioMeterInformation = windows.GUID{
		Data1: 0xC02216F6, Data2: 0x8C67, Data3: 0x4B5B,
		Data4: [8]byte{0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64},
	}
	ksDataFormatSubtypeIEEEFloat = windows.GUID{
		Data1: 0x00000003, Data2: 0x0000, Data3: 0x0010,
		Data4: [8]byte{0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71},
	}
	ksDataFormatSubtypePCM = windows.GUID{
		Data1: 0x00000001, Data2: 0x0000, Data3: 0x0010,
		Data4: [8]byte{0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71},
	}
	pkeyDeviceFriendlyName = propertyKey{
		fmtid: windows.GUID{
			Data1: 0xA45C254E, Data2: 0xDF1C, Data3: 0x4EFD,
			Data4: [8]byte{0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0},
		},
		pid: 14,
	}
)

const (
	clsctxAll                 = 0x17
	coinitMultithreaded       = 0x0
	eRender                   = 0
	eCapture                  = 1
	eConsole                  = 0
	eMultimedia               = 1
	deviceStateActive         = 0x00000001
	audclntShareModeShared    = 0
	audclntStreamLoopback     = 0x00020000
	audclntBufferFlagsSilent  = 0x2
	audclntEDeviceInvalidated = 0x88890004
	stgmRead                  = 0
	vtLPWSTR                  = 31
	waveFormatPCM             = 0x0001
	waveFormatIEEEFloat       = 0x0003
	waveFormatExtensible      = 0xFFFE
)

type propertyKey struct {
	fmtid windows.GUID
	pid   uint32
}

var (
	ole32DLL           = windows.NewLazySystemDLL("ole32.dll")
	procCoInitializeEx = ole32DLL.NewProc("CoInitializeEx")
	procCoUninitialize = ole32DLL.NewProc("CoUninitialize")
	procCoCreateInst   = ole32DLL.NewProc("CoCreateInstance")
	procCoTaskMemFree  = ole32DLL.NewProc("CoTaskMemFree")
	procPropVarClear   = ole32DLL.NewProc("PropVariantClear")
)

func comCall(obj uintptr, slot int, args ...uintptr) uint32 {
	if obj == 0 {
		return 0x80004003 // E_POINTER
	}
	vtbl := *(*uintptr)(unsafe.Pointer(obj))
	fn := (*[64]uintptr)(unsafe.Pointer(vtbl))[slot]
	allArgs := make([]uintptr, 0, len(args)+1)
	allArgs = append(allArgs, obj)
	allArgs = append(allArgs, args...)
	ret, _, _ := syscall.SyscallN(fn, allArgs...)
	return uint32(ret)
}

func comRelease(obj uintptr) {
	if obj != 0 {
		comCall(obj, 2)
	}
}

func coInitThread() bool {
	hr, _, _ := procCoInitializeEx.Call(0, coinitMultithreaded)
	// S_OK (0) or S_FALSE (1) means CoUninitialize should be called on exit
	return uint32(hr) == 0 || uint32(hr) == 1
}

type waveFormatInfo struct {
	formatTag     uint16
	channels      uint16
	sampleRate    uint32
	blockAlign    uint16
	bitsPerSample uint16
	isFloat       bool
}

func parseWaveFormat(pWfx uintptr) (waveFormatInfo, error) {
	if pWfx == 0 {
		return waveFormatInfo{}, fmt.Errorf("nil WAVEFORMATEX pointer")
	}
	raw := *(*[40]byte)(unsafe.Pointer(pWfx))
	info := waveFormatInfo{
		formatTag:     binary.LittleEndian.Uint16(raw[0:2]),
		channels:      binary.LittleEndian.Uint16(raw[2:4]),
		sampleRate:    binary.LittleEndian.Uint32(raw[4:8]),
		blockAlign:    binary.LittleEndian.Uint16(raw[12:14]),
		bitsPerSample: binary.LittleEndian.Uint16(raw[14:16]),
	}
	cbSize := binary.LittleEndian.Uint16(raw[16:18])
	switch info.formatTag {
	case waveFormatIEEEFloat:
		info.isFloat = true
	case waveFormatPCM:
		info.isFloat = false
	case waveFormatExtensible:
		if cbSize >= 22 {
			sub := windows.GUID{
				Data1: binary.LittleEndian.Uint32(raw[24:28]),
				Data2: binary.LittleEndian.Uint16(raw[28:30]),
				Data3: binary.LittleEndian.Uint16(raw[30:32]),
			}
			copy(sub.Data4[:], raw[32:40])
			if sub == ksDataFormatSubtypeIEEEFloat {
				info.isFloat = true
			} else if sub == ksDataFormatSubtypePCM {
				info.isFloat = false
			} else {
				info.isFloat = info.bitsPerSample == 32
			}
		} else {
			info.isFloat = info.bitsPerSample == 32
		}
	}
	if info.channels == 0 || info.sampleRate == 0 || info.blockAlign == 0 {
		return info, fmt.Errorf("invalid WASAPI mix format: ch=%d sr=%d align=%d", info.channels, info.sampleRate, info.blockAlign)
	}
	return info, nil
}

func createMMDeviceEnumerator() (uintptr, error) {
	var pEnum uintptr
	hr, _, _ := procCoCreateInst.Call(
		uintptr(unsafe.Pointer(&clsidMMDeviceEnumerator)),
		0,
		clsctxAll,
		uintptr(unsafe.Pointer(&iidIMMDeviceEnumerator)),
		uintptr(unsafe.Pointer(&pEnum)),
	)
	if uint32(hr) != 0 || pEnum == 0 {
		return 0, fmt.Errorf("CoCreateInstance(MMDeviceEnumerator) failed: 0x%08x", uint32(hr))
	}
	return pEnum, nil
}

func readDeviceInfo(pDev uintptr, flowStr string, defaultID string) AudioEndpointInfo {
	info := AudioEndpointInfo{Flow: flowStr}
	if pDev == 0 {
		return info
	}
	var pwstrID uintptr
	if comCall(pDev, 5, uintptr(unsafe.Pointer(&pwstrID))) == 0 && pwstrID != 0 {
		info.ID = windows.UTF16PtrToString((*uint16)(unsafe.Pointer(pwstrID)))
		procCoTaskMemFree.Call(pwstrID)
		info.IsDefault = (defaultID != "" && strings.EqualFold(info.ID, defaultID))
	}

	var pStore uintptr
	if comCall(pDev, 4, stgmRead, uintptr(unsafe.Pointer(&pStore))) == 0 && pStore != 0 {
		var propVar [24]byte
		if comCall(pStore, 5, uintptr(unsafe.Pointer(&pkeyDeviceFriendlyName)), uintptr(unsafe.Pointer(&propVar[0]))) == 0 {
			vt := binary.LittleEndian.Uint16(propVar[0:2])
			if vt == vtLPWSTR {
				ptr := uintptr(binary.LittleEndian.Uint64(propVar[8:16]))
				if ptr != 0 {
					info.Name = windows.UTF16PtrToString((*uint16)(unsafe.Pointer(ptr)))
				}
			}
			procPropVarClear.Call(uintptr(unsafe.Pointer(&propVar[0])))
		}
		comRelease(pStore)
	}
	lower := strings.ToLower(info.Name)
	info.IsLineIn = strings.Contains(lower, "line in") || strings.Contains(lower, "line-in") ||
		strings.Contains(lower, "stereo mix") || strings.Contains(lower, "what u hear") ||
		strings.Contains(lower, "aux")
	return info
}

func getDefaultEndpointID(pEnum uintptr, flow uint32) string {
	var pDev uintptr
	if comCall(pEnum, 4, uintptr(flow), eMultimedia, uintptr(unsafe.Pointer(&pDev))) != 0 || pDev == 0 {
		return ""
	}
	defer comRelease(pDev)
	var pwstrID uintptr
	if comCall(pDev, 5, uintptr(unsafe.Pointer(&pwstrID))) == 0 && pwstrID != 0 {
		id := windows.UTF16PtrToString((*uint16)(unsafe.Pointer(pwstrID)))
		procCoTaskMemFree.Call(pwstrID)
		return id
	}
	return ""
}

// ListAudioEndpoints enumerates all active Windows playback and capture audio devices.
func ListAudioEndpoints() []AudioEndpointInfo {
	var result []AudioEndpointInfo
	done := make(chan struct{})
	go func() {
		defer close(done)
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		if coInitThread() {
			defer procCoUninitialize.Call()
		}
		pEnum, err := createMMDeviceEnumerator()
		if err != nil {
			return
		}
		defer comRelease(pEnum)

		for _, entry := range []struct {
			flow    uint32
			flowStr string
		}{
			{eRender, "render"},
			{eCapture, "capture"},
		} {
			defID := getDefaultEndpointID(pEnum, entry.flow)
			var pCol uintptr
			if comCall(pEnum, 3, uintptr(entry.flow), deviceStateActive, uintptr(unsafe.Pointer(&pCol))) != 0 || pCol == 0 {
				continue
			}
			var count uint32
			if comCall(pCol, 3, uintptr(unsafe.Pointer(&count))) == 0 {
				for i := uint32(0); i < count; i++ {
					var pDev uintptr
					if comCall(pCol, 4, uintptr(i), uintptr(unsafe.Pointer(&pDev))) == 0 && pDev != 0 {
						ep := readDeviceInfo(pDev, entry.flowStr, defID)
						if ep.Name != "" {
							result = append(result, ep)
						}
						comRelease(pDev)
					}
				}
			}
			comRelease(pCol)
		}
	}()
	<-done
	return result
}

func selectEndpoint(pEnum uintptr, flow uint32, wantLineIn bool, preferredName string) (uintptr, AudioEndpointInfo, error) {
	defID := getDefaultEndpointID(pEnum, flow)
	var pCol uintptr
	if preferredName != "" || wantLineIn {
		if comCall(pEnum, 3, uintptr(flow), deviceStateActive, uintptr(unsafe.Pointer(&pCol))) == 0 && pCol != 0 {
			defer comRelease(pCol)
			var count uint32
			if comCall(pCol, 3, uintptr(unsafe.Pointer(&count))) == 0 {
				var lineMatch uintptr
				var lineInfo AudioEndpointInfo
				for i := uint32(0); i < count; i++ {
					var pDev uintptr
					if comCall(pCol, 4, uintptr(i), uintptr(unsafe.Pointer(&pDev))) == 0 && pDev != 0 {
						info := readDeviceInfo(pDev, map[bool]string{true: "render", false: "capture"}[flow == eRender], defID)
						if preferredName != "" && strings.Contains(strings.ToLower(info.Name), strings.ToLower(preferredName)) {
							if lineMatch != 0 {
								comRelease(lineMatch)
							}
							return pDev, info, nil
						}
						if wantLineIn && info.IsLineIn && lineMatch == 0 {
							lineMatch = pDev
							lineInfo = info
							continue
						}
						comRelease(pDev)
					}
				}
				if lineMatch != 0 {
					return lineMatch, lineInfo, nil
				}
			}
		}
	}

	var pDev uintptr
	hr := comCall(pEnum, 4, uintptr(flow), eMultimedia, uintptr(unsafe.Pointer(&pDev)))
	if hr != 0 || pDev == 0 {
		hr = comCall(pEnum, 4, uintptr(flow), eConsole, uintptr(unsafe.Pointer(&pDev)))
		if hr != 0 || pDev == 0 {
			return 0, AudioEndpointInfo{}, fmt.Errorf("GetDefaultAudioEndpoint(flow=%d) failed: 0x%08x", flow, hr)
		}
	}
	info := readDeviceInfo(pDev, map[bool]string{true: "render", false: "capture"}[flow == eRender], defID)
	return pDev, info, nil
}

var (
	renderMeterMu    sync.Mutex
	lastActiveRender time.Time
)

func probeRenderPeak() float64 {
	var peak float32
	done := make(chan struct{})
	go func() {
		defer close(done)
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		if coInitThread() {
			defer procCoUninitialize.Call()
		}
		pEnum, err := createMMDeviceEnumerator()
		if err != nil {
			return
		}
		defer comRelease(pEnum)

		var pDev uintptr
		if comCall(pEnum, 4, eRender, eMultimedia, uintptr(unsafe.Pointer(&pDev))) != 0 || pDev == 0 {
			return
		}
		defer comRelease(pDev)

		var pMeter uintptr
		if comCall(pDev, 3, uintptr(unsafe.Pointer(&iidIAudioMeterInformation)), clsctxAll, 0, uintptr(unsafe.Pointer(&pMeter))) == 0 && pMeter != 0 {
			defer comRelease(pMeter)
			comCall(pMeter, 3, uintptr(unsafe.Pointer(&peak)))
		}
	}()
	<-done
	return float64(peak)
}

// HasActivePlaybackStream returns true when Windows has live loopback sound, explicit
// room_mic/line_in capture enabled, or active Spotify Connect cross-device playback.
func HasActivePlaybackStream() bool {
	cfg := GetAudioConfig()
	switch cfg.CaptureSource {
	case SourceRoomMic, SourceLineIn:
		return true
	case SourceSpotifyConnect:
		return getTrackClockSnapshot().IsPlaying
	}

	// Check fresh capture DSP signal first (avoids extra COM calls when stream is running)
	tel := GetAudioTelemetry()
	if time.Since(tel.UpdatedAt) < 1200*time.Millisecond && (tel.SignalDetected || tel.RawPeak > 0.0005) {
		renderMeterMu.Lock()
		lastActiveRender = time.Now()
		renderMeterMu.Unlock()
		return true
	}

	if cfg.CaptureSource == SourceAuto && getTrackClockSnapshot().IsPlaying {
		return true
	}

	peak := probeRenderPeak()
	renderMeterMu.Lock()
	defer renderMeterMu.Unlock()
	if peak > 0.0004 {
		lastActiveRender = time.Now()
		return true
	}
	return !lastActiveRender.IsZero() && time.Since(lastActiveRender) < 1500*time.Millisecond
}

// AudioCapture captures live Windows WASAPI loopback, room mic, or line-in audio at ~60Hz
// and seamlessly feeds real spectral flux & 8-band FFT analysis into the RGB engine.
type AudioCapture struct {
	mu       sync.Mutex
	running  bool
	stopCh   chan struct{}
	state    AudioState
	analyzer *Analyzer
}

func NewAudioCapture() *AudioCapture {
	return &AudioCapture{
		analyzer: NewAnalyzer(),
	}
}

func (ac *AudioCapture) Start() {
	ac.mu.Lock()
	if ac.running {
		ac.mu.Unlock()
		return
	}
	ac.running = true
	ac.stopCh = make(chan struct{})
	stopCh := ac.stopCh
	ac.mu.Unlock()

	go ac.captureLoop(stopCh)
}

func (ac *AudioCapture) Stop() {
	ac.mu.Lock()
	if !ac.running {
		ac.mu.Unlock()
		return
	}
	ac.running = false
	if ac.stopCh != nil {
		close(ac.stopCh)
		ac.stopCh = nil
	}
	ac.state = AudioState{LastUpdate: time.Now()}
	ac.mu.Unlock()
}

func (ac *AudioCapture) GetState() AudioState {
	ac.mu.Lock()
	defer ac.mu.Unlock()
	return ac.state
}

func (ac *AudioCapture) captureLoop(stopCh chan struct{}) {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	if coInitThread() {
		defer procCoUninitialize.Call()
	}

	lastSignalAt := time.Now().Add(-5 * time.Second)
	var cachedEndpoints []AudioEndpointInfo
	var lastEndpointsScan time.Time

	for {
		select {
		case <-stopCh:
			return
		default:
		}

		cfg := GetAudioConfig()
		if cfg.CaptureSource == SourceSpotifyConnect {
			ac.runSpotifyConnectClockTick(stopCh, cfg)
			continue
		}

		wantFlow := uint32(eRender)
		streamFlags := uint32(audclntStreamLoopback)
		wantLineIn := false
		isRoomOrMic := false
		backendLabel := "WASAPI Loopback (PC Audio)"

		switch cfg.CaptureSource {
		case SourceRoomMic:
			wantFlow = eCapture
			streamFlags = 0
			isRoomOrMic = true
			backendLabel = "WASAPI Room Mic (External Speaker)"
		case SourceLineIn:
			wantFlow = eCapture
			streamFlags = 0
			wantLineIn = true
			isRoomOrMic = true
			backendLabel = "WASAPI Line-In (AUX)"
		}

		pEnum, err := createMMDeviceEnumerator()
		if err != nil {
			ac.recordError(cfg, backendLabel, err.Error())
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}
		// Enumerator ready

		if time.Since(lastEndpointsScan) > 10*time.Second || len(cachedEndpoints) == 0 {
			cachedEndpoints = scanEndpointsWithEnum(pEnum)
			lastEndpointsScan = time.Now()
		}

		pDev, devInfo, err := selectEndpoint(pEnum, wantFlow, wantLineIn, cfg.PreferredDeviceName)
		comRelease(pEnum)
		if err != nil {
			ac.recordError(cfg, backendLabel, err.Error())
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}
		// Enumerator ready

		var pClient uintptr
		hr := comCall(pDev, 3, uintptr(unsafe.Pointer(&iidIAudioClient)), clsctxAll, 0, uintptr(unsafe.Pointer(&pClient)))
		comRelease(pDev)
		if hr != 0 || pClient == 0 {
			ac.recordError(cfg, backendLabel, fmt.Sprintf("IAudioClient activate failed: 0x%08x", hr))
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}

		var pWfx uintptr
		hr = comCall(pClient, 8, uintptr(unsafe.Pointer(&pWfx)))
		if hr != 0 || pWfx == 0 {
			comRelease(pClient)
			ac.recordError(cfg, backendLabel, fmt.Sprintf("GetMixFormat failed: 0x%08x", hr))
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}

		wfx, wfxErr := parseWaveFormat(pWfx)
		if wfxErr != nil {
			procCoTaskMemFree.Call(pWfx)
			comRelease(pClient)
			ac.recordError(cfg, backendLabel, wfxErr.Error())
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}

		// 100ms shared buffer accommodates high-rate (192kHz) Realtek loopback drivers cleanly
		const hnsBuffer = 1000000
		hr = comCall(pClient, 3, audclntShareModeShared, uintptr(streamFlags), hnsBuffer, 0, pWfx, 0)
		procCoTaskMemFree.Call(pWfx)
		if hr != 0 {
			comRelease(pClient)
			ac.recordError(cfg, backendLabel, fmt.Sprintf("IAudioClient::Initialize failed: 0x%08x", hr))
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}

		var pCapture uintptr
		hr = comCall(pClient, 14, uintptr(unsafe.Pointer(&iidIAudioCaptureClient)), uintptr(unsafe.Pointer(&pCapture)))
		if hr != 0 || pCapture == 0 {
			comRelease(pClient)
			ac.recordError(cfg, backendLabel, fmt.Sprintf("GetService(IAudioCaptureClient) failed: 0x%08x", hr))
			select {
			case <-stopCh:
				return
			case <-time.After(1 * time.Second):
			}
			continue
		}

		comCall(pClient, 10) // Start()
		ac.analyzer.Reset()
		ac.publishFrame(DSPFrame{Source: backendLabel, UpdatedAt: time.Now()}, cfg, backendLabel, devInfo.Name, int(wfx.sampleRate), ac.analyzer.EstimatedBPM(), cachedEndpoints, "")

		sourceAtStart := cfg.CaptureSource
		prefAtStart := cfg.PreferredDeviceName
		ticker := time.NewTicker(16 * time.Millisecond)
		var accumMono []float64
		reinitNeeded := false

		for !reinitNeeded {
			select {
			case <-stopCh:
				ticker.Stop()
				comCall(pClient, 11) // Stop()
				comRelease(pCapture)
				comRelease(pClient)
				return
			case <-ticker.C:
			}

			liveCfg := GetAudioConfig()
			if liveCfg.CaptureSource != sourceAtStart || liveCfg.PreferredDeviceName != prefAtStart {
				reinitNeeded = true
				break
			}

			accumMono = accumMono[:0]
			packetSilent := true
			for {
				var packetFrames uint32
				hr = comCall(pCapture, 5, uintptr(unsafe.Pointer(&packetFrames)))
				if hr == audclntEDeviceInvalidated {
					reinitNeeded = true
					break
				}
				if hr != 0 || packetFrames == 0 {
					break
				}

				var pData uintptr
				var numFrames uint32
				var flags uint32
				hr = comCall(pCapture, 3, uintptr(unsafe.Pointer(&pData)), uintptr(unsafe.Pointer(&numFrames)), uintptr(unsafe.Pointer(&flags)), 0, 0)
				if hr == audclntEDeviceInvalidated {
					reinitNeeded = true
					break
				}
				if hr != 0 {
					break
				}

				if numFrames > 0 && pData != 0 {
					if flags&audclntBufferFlagsSilent != 0 {
						for i := uint32(0); i < numFrames; i++ {
							accumMono = append(accumMono, 0)
						}
					} else {
						packetSilent = false
						accumMono = appendDownmixedFrames(accumMono, pData, numFrames, wfx)
					}
				}
				comCall(pCapture, 4, uintptr(numFrames))
			}

			if len(accumMono) > 0 && !packetSilent {
				frame := ac.analyzer.PushAndAnalyze(accumMono, int(wfx.sampleRate), isRoomOrMic, liveCfg, backendLabel)
				if frame.SignalDetected || frame.RawPeak >= 0.0005 {
					lastSignalAt = time.Now()
					ac.publishFrame(frame, liveCfg, backendLabel, devInfo.Name, int(wfx.sampleRate), ac.analyzer.EstimatedBPM(), cachedEndpoints, "")
					continue
				}
			}

			// If in SourceAuto and PC loopback is silent while Spotify Connect is playing externally,
			// seamlessly step in with precision BPM + album palette clock sync!
			if liveCfg.CaptureSource == SourceAuto && time.Since(lastSignalAt) > 1200*time.Millisecond {
				clockSnap := getTrackClockSnapshot()
				if clockSnap.IsPlaying {
					now := time.Now()
					posMs := clockSnap.PositionMs
					if (posMs > 0 || clockSnap.DurationMs > 0) && !clockSnap.UpdatedAt.IsZero() {
						posMs += now.Sub(clockSnap.UpdatedAt).Milliseconds()
					}
					syn := SynthesizeTrackDSP(clockSnap.BPM, clockSnap.Energy, posMs, clockSnap.DurationMs, clockSnap.StyleHint, clockSnap.Title, clockSnap.Artist, liveCfg.Sensitivity, now)
					ac.publishFrame(syn, liveCfg, "Spotify Connect BPM Clock (Remote Device)", devInfo.Name, int(wfx.sampleRate), clockSnap.BPM, cachedEndpoints, "")
					continue
				}
			}

			// Decay gracefully toward zero when audio genuinely stops
			decayFrame := ac.analyzer.PushAndAnalyze(nil, int(wfx.sampleRate), isRoomOrMic, liveCfg, backendLabel)
			ac.publishFrame(decayFrame, liveCfg, backendLabel, devInfo.Name, int(wfx.sampleRate), ac.analyzer.EstimatedBPM(), cachedEndpoints, "")
		}

		ticker.Stop()
		comCall(pClient, 11)
		comRelease(pCapture)
		comRelease(pClient)
	}
}

func (ac *AudioCapture) runSpotifyConnectClockTick(stopCh chan struct{}, cfg AudioConfig) {
	ticker := time.NewTicker(16 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case <-stopCh:
			return
		case now := <-ticker.C:
			liveCfg := GetAudioConfig()
			if liveCfg.CaptureSource != SourceSpotifyConnect {
				return
			}
			clockSnap := getTrackClockSnapshot()
			var frame DSPFrame
			backend := "Spotify Connect BPM Clock"
			if clockSnap.IsPlaying {
				posMs := clockSnap.PositionMs
				if (posMs > 0 || clockSnap.DurationMs > 0) && !clockSnap.UpdatedAt.IsZero() {
					posMs += now.Sub(clockSnap.UpdatedAt).Milliseconds()
				}
				frame = SynthesizeTrackDSP(clockSnap.BPM, clockSnap.Energy, posMs, clockSnap.DurationMs, clockSnap.StyleHint, clockSnap.Title, clockSnap.Artist, liveCfg.Sensitivity, now)
			} else {
				backend = "Spotify Connect Idle (Waiting for Playback)"
				frame = DSPFrame{Source: SourceSpotifyConnect, UpdatedAt: now}
			}
			ac.publishFrame(frame, liveCfg, backend, "Remote Spotify Connect Device", 48000, clockSnap.BPM, nil, "")
		}
	}
}

func (ac *AudioCapture) publishFrame(frame DSPFrame, cfg AudioConfig, backend, devName string, sampleRate int, bpm float64, devices []AudioEndpointInfo, errMsg string) {
	SetLatestDSPFrame(frame)
	SetAudioTelemetry(AudioTelemetry{
		CaptureSource:    cfg.CaptureSource,
		ActiveBackend:    backend,
		DeviceName:       devName,
		SampleRate:       sampleRate,
		SignalDetected:   frame.SignalDetected,
		RawPeak:          frame.RawPeak,
		Level:            frame.Level,
		Beat:             frame.Beat,
		Kick:             frame.Kick,
		Snare:            frame.Snare,
		HiHat:            frame.HiHat,
		Flux:             frame.Flux,
		BPM:              bpm,
		Bands:            frame.Bands,
		AvailableDevices: devices,
		LastError:        errMsg,
		UpdatedAt:        frame.UpdatedAt,
	})

	ac.mu.Lock()
	ac.state = AudioState{
		Level:      frame.Level,
		Beat:       frame.Beat,
		Bands:      frame.Bands,
		LastUpdate: frame.UpdatedAt,
	}
	ac.mu.Unlock()
}

func (ac *AudioCapture) recordError(cfg AudioConfig, backend, msg string) {
	SetAudioTelemetry(AudioTelemetry{
		CaptureSource: cfg.CaptureSource,
		ActiveBackend: backend,
		LastError:     msg,
		UpdatedAt:     time.Now(),
	})
}

func scanEndpointsWithEnum(pEnum uintptr) []AudioEndpointInfo {
	var list []AudioEndpointInfo
	for _, entry := range []struct {
		flow    uint32
		flowStr string
	}{
		{eRender, "render"},
		{eCapture, "capture"},
	} {
		defID := getDefaultEndpointID(pEnum, entry.flow)
		var pCol uintptr
		if comCall(pEnum, 3, uintptr(entry.flow), deviceStateActive, uintptr(unsafe.Pointer(&pCol))) != 0 || pCol == 0 {
			continue
		}
		var count uint32
		if comCall(pCol, 3, uintptr(unsafe.Pointer(&count))) == 0 {
			for i := uint32(0); i < count; i++ {
				var pDev uintptr
				if comCall(pCol, 4, uintptr(i), uintptr(unsafe.Pointer(&pDev))) == 0 && pDev != 0 {
					ep := readDeviceInfo(pDev, entry.flowStr, defID)
					if ep.Name != "" {
						list = append(list, ep)
					}
					comRelease(pDev)
				}
			}
		}
		comRelease(pCol)
	}
	return list
}

func appendDownmixedFrames(dst []float64, pData uintptr, numFrames uint32, wfx waveFormatInfo) []float64 {
	ch := int(wfx.channels)
	stride := int(wfx.blockAlign)
	totalBytes := int(numFrames) * stride
	if totalBytes <= 0 {
		return dst
	}
	buf := unsafe.Slice((*byte)(unsafe.Pointer(pData)), totalBytes)
	invCh := 1.0 / float64(ch)

	for f := 0; f < int(numFrames); f++ {
		frameOff := f * stride
		var sum float64
		if wfx.isFloat && wfx.bitsPerSample == 32 {
			for c := 0; c < ch; c++ {
				off := frameOff + c*4
				bits := binary.LittleEndian.Uint32(buf[off : off+4])
				v := float64(math.Float32frombits(bits))
				if !math.IsNaN(v) && !math.IsInf(v, 0) {
					sum += v
				}
			}
		} else if !wfx.isFloat && wfx.bitsPerSample == 16 {
			for c := 0; c < ch; c++ {
				off := frameOff + c*2
				v := int16(binary.LittleEndian.Uint16(buf[off : off+2]))
				sum += float64(v) / 32768.0
			}
		} else if !wfx.isFloat && wfx.bitsPerSample == 32 {
			for c := 0; c < ch; c++ {
				off := frameOff + c*4
				v := int32(binary.LittleEndian.Uint32(buf[off : off+4]))
				sum += float64(v) / 2147483648.0
			}
		} else if !wfx.isFloat && wfx.bitsPerSample == 24 {
			for c := 0; c < ch; c++ {
				off := frameOff + c*3
				raw := int32(buf[off]) | (int32(buf[off+1]) << 8) | (int32(int8(buf[off+2])) << 16)
				sum += float64(raw) / 8388608.0
			}
		}
		dst = append(dst, sum*invCh)
	}
	return dst
}

//go:build windows

package effects

import (
	"bufio"
	"context"
	"encoding/json"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

type winGSMTCPayload struct {
	App        string `json:"app"`
	Status     string `json:"status"`
	Title      string `json:"title"`
	Artist     string `json:"artist"`
	Album      string `json:"album"`
	PositionMs int64  `json:"pos_ms"`
	DurationMs int64  `json:"end_ms"`
}

const gsmtcWatcherScript = `
$ErrorActionPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager,Windows.Media.Control,ContentType=WindowsRuntime]
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation' + [char]96 + '1' })[0]
$op = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()
$mgr = $asTask.MakeGenericMethod([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]).Invoke($null, @($op)).GetAwaiter().GetResult()
$lastEmit = [DateTime]::MinValue
$lastSig = ""
while ($true) {
  try {
    $sessions = $mgr.GetSessions()
    $best = $null
    foreach ($s in $sessions) {
      $app = $s.SourceAppUserModelId
      $pb = $s.GetPlaybackInfo()
      if ($app -match 'spotify') {
        $best = $s
        break
      }
      if ($null -eq $best -or $pb.PlaybackStatus.ToString() -eq 'Playing') {
        $best = $s
      }
    }
    if ($null -ne $best) {
      $pb = $best.GetPlaybackInfo()
      $tl = $best.GetTimelineProperties()
      $mpOp = $best.TryGetMediaPropertiesAsync()
      $mp = $asTask.MakeGenericMethod([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties]).Invoke($null, @($mpOp)).GetAwaiter().GetResult()
      $obj = @{
        app    = [string]$best.SourceAppUserModelId
        status = $pb.PlaybackStatus.ToString()
        title  = [string]$mp.Title
        artist = [string]$mp.Artist
        album  = [string]$mp.AlbumTitle
        pos_ms = [int64]$tl.Position.TotalMilliseconds
        end_ms = [int64]$tl.EndTime.TotalMilliseconds
      }
      $sig = "$($obj.app)|$($obj.status)|$($obj.title)|$($obj.artist)"
      $now = [DateTime]::UtcNow
      if ($sig -ne $lastSig -or ($obj.status -eq 'Playing' -and ($now - $lastEmit).TotalMilliseconds -ge 1500) -or ($now - $lastEmit).TotalMilliseconds -ge 5000) {
        $obj | ConvertTo-Json -Compress
        [Console]::Out.Flush()
        $lastSig = $sig
        $lastEmit = $now
      }
    } else {
      $now = [DateTime]::UtcNow
      if ($lastSig -ne "NONE" -or ($now - $lastEmit).TotalMilliseconds -ge 5000) {
        '{"app":"","status":"Stopped","title":"","artist":"","album":"","pos_ms":0,"end_ms":0}'
        [Console]::Out.Flush()
        $lastSig = "NONE"
        $lastEmit = $now
      }
    }
  } catch {}
  Start-Sleep -Milliseconds 650
}
`

var (
	winUser32            = windows.NewLazySystemDLL("user32.dll")
	procEnumWindows      = winUser32.NewProc("EnumWindows")
	procGetWindowTextW   = winUser32.NewProc("GetWindowTextW")
	procGetWindowThread  = winUser32.NewProc("GetWindowThreadProcessId")
	procQueryFullImgName = windows.NewLazySystemDLL("kernel32.dll").NewProc("QueryFullProcessImageNameW")
)

func startPlatformMediaWatcher(ctx context.Context, engine *Engine, onTrackChanged func(TrackMetadata)) {
	var gsmtcMu sync.Mutex
	var lastGSMTC winGSMTCPayload
	var lastGSMTCAt time.Time

	// 1. Persistent silent WinRT GSMTC session reader (zero window popup)
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			default:
			}

			cmd := exec.CommandContext(ctx, "powershell.exe",
				"-NoProfile", "-NonInteractive", "-NoLogo", "-ExecutionPolicy", "Bypass",
				"-WindowStyle", "Hidden", "-Command", gsmtcWatcherScript)
			cmd.SysProcAttr = &syscall.SysProcAttr{
				HideWindow:    true,
				CreationFlags: windows.CREATE_NO_WINDOW,
			}
			stdout, err := cmd.StdoutPipe()
			if err != nil {
				time.Sleep(2 * time.Second)
				continue
			}
			if err := cmd.Start(); err != nil {
				time.Sleep(2 * time.Second)
				continue
			}

			scanner := bufio.NewScanner(stdout)
			scanner.Buffer(make([]byte, 4096), 65536)
			for scanner.Scan() {
				line := strings.TrimSpace(scanner.Text())
				if !strings.HasPrefix(line, "{") {
					continue
				}
				var p winGSMTCPayload
				if json.Unmarshal([]byte(line), &p) == nil {
					gsmtcMu.Lock()
					lastGSMTC = p
					lastGSMTCAt = time.Now()
					gsmtcMu.Unlock()

					// Do not override direct Spotify Connect Web API if it updated <2.5s ago with a different active source
					cur := GetMediaPlaybackState()
					if cur.Source == "spotify_api_connect" && time.Since(cur.UpdatedAt) < 2500*time.Millisecond && p.App == "" {
						continue
					}

					isOpen := p.App != ""
					isPlaying := strings.EqualFold(p.Status, "Playing")
					appLabel := strings.TrimSuffix(p.App, ".exe")
					if strings.EqualFold(appLabel, "spotify") {
						appLabel = "Spotify"
					}
					processObservedMedia(
						engine, onTrackChanged,
						appLabel, "", isOpen, isPlaying,
						p.Title, p.Artist, p.Album, "",
						p.PositionMs, p.DurationMs,
						"windows_gsmtc",
					)
				}
			}
			_ = cmd.Wait()
			select {
			case <-ctx.Done():
				return
			case <-time.After(2 * time.Second):
			}
		}
	}()

	// 2. Fast pure-Go Win32 Spotify.exe window-title detector (~350ms latency on skip/pause even during Connect)
	ticker := time.NewTicker(450 * time.Millisecond)
	defer ticker.Stop()
	var prevWinTitle string
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			open, titleStr := probeSpotifyWindowTitle()
			gsmtcMu.Lock()
			gFresh := time.Since(lastGSMTCAt) < 2500*time.Millisecond
			gActive := lastGSMTC.App != ""
			gsmtcMu.Unlock()

			if gFresh && gActive {
				// Only fast-trigger if Spotify.exe title just changed track before next GSMTC tick
				if open && titleStr != prevWinTitle && strings.Contains(titleStr, " - ") {
					prevWinTitle = titleStr
					parts := strings.SplitN(titleStr, " - ", 2)
					processObservedMedia(
						engine, onTrackChanged,
						"Spotify", "", true, true,
						strings.TrimSpace(parts[1]), strings.TrimSpace(parts[0]), "", "",
						0, 0,
						"spotify_window_fast",
					)
				}
				continue
			}

			if !open {
				if prevWinTitle != "" {
					prevWinTitle = ""
					cur := GetMediaPlaybackState()
					if cur.Source != "spotify_api_connect" {
						processObservedMedia(engine, onTrackChanged, "", "", false, false, "", "", "", "", 0, 0, "windows_gsmtc")
					}
				}
				continue
			}

			if strings.Contains(titleStr, " - ") {
				if titleStr != prevWinTitle {
					prevWinTitle = titleStr
					parts := strings.SplitN(titleStr, " - ", 2)
					processObservedMedia(
						engine, onTrackChanged,
						"Spotify", "", true, true,
						strings.TrimSpace(parts[1]), strings.TrimSpace(parts[0]), "", "",
						0, 0,
						"spotify_window",
					)
				}
			} else if prevWinTitle != titleStr {
				prevWinTitle = titleStr
				processObservedMedia(
					engine, onTrackChanged,
					"Spotify", "", true, false,
					"", "", "", "", 0, 0,
					"spotify_window",
				)
			}
		}
	}
}

var (
	spotifyScanMu       sync.Mutex
	spotifyFoundFlag    bool
	spotifyTitleBuf     string
	spotifyEnumCBOnce   sync.Once
	spotifyEnumCBHandle uintptr
	spotifyWinBuf       = make([]uint16, 512)
	spotifyExeBuf       = make([]uint16, 512)
)

func initSpotifyEnumCallback() {
	spotifyEnumCBHandle = syscall.NewCallback(func(hwnd windows.HWND, lparam uintptr) uintptr {
		ret, _, _ := procGetWindowTextW.Call(uintptr(hwnd), uintptr(unsafe.Pointer(&spotifyWinBuf[0])), uintptr(len(spotifyWinBuf)))
		if ret == 0 {
			return 1
		}
		title := windows.UTF16ToString(spotifyWinBuf[:ret])
		if title == "" {
			return 1
		}
		var pid uint32
		procGetWindowThread.Call(uintptr(hwnd), uintptr(unsafe.Pointer(&pid)))
		if pid == 0 {
			return 1
		}
		hProc, err := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
		if err != nil {
			return 1
		}
		sz := uint32(len(spotifyExeBuf))
		r2, _, _ := procQueryFullImgName.Call(uintptr(hProc), 0, uintptr(unsafe.Pointer(&spotifyExeBuf[0])), uintptr(unsafe.Pointer(&sz)))
		_ = windows.CloseHandle(hProc)
		if r2 == 0 {
			return 1
		}
		exeName := strings.ToLower(filepath.Base(windows.UTF16ToString(spotifyExeBuf[:sz])))
		if exeName == "spotify.exe" {
			spotifyFoundFlag = true
			if strings.Contains(title, " - ") {
				spotifyTitleBuf = title
				return 0
			}
			if spotifyTitleBuf == "" && (title == "Spotify" || strings.HasPrefix(title, "Spotify ")) {
				spotifyTitleBuf = title
			}
		}
		return 1
	})
}

func probeSpotifyWindowTitle() (bool, string) {
	spotifyEnumCBOnce.Do(initSpotifyEnumCallback)
	spotifyScanMu.Lock()
	defer spotifyScanMu.Unlock()
	spotifyFoundFlag = false
	spotifyTitleBuf = ""
	_, _, _ = procEnumWindows.Call(spotifyEnumCBHandle, 0)
	return spotifyFoundFlag, spotifyTitleBuf
}

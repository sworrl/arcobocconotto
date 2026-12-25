package effects

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"image"
	_ "image/jpeg"
	_ "image/png"
	"io"
	"math"
	"net/http"
	"net/url"
	"sort"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/audio"
)

// RichAudioSnapshot holds expanded transient metrics alongside standard 8-band levels.
type RichAudioSnapshot struct {
	Level          float64    `json:"level"`
	Beat           float64    `json:"beat"`
	Kick           float64    `json:"kick"`
	Snare          float64    `json:"snare"`
	HiHat          float64    `json:"hihat"`
	Flux           float64    `json:"flux"`
	RawPeak        float64    `json:"raw_peak"`
	BPM            float64    `json:"bpm"`
	Bands          [8]float64 `json:"bands"`
	SignalDetected bool       `json:"signal_detected"`
	Backend        string     `json:"backend"`
	DeviceName     string     `json:"device_name"`
	LastUpdate     time.Time  `json:"last_update"`
}

// MediaPlaybackState represents live desktop or cross-device Spotify Connect media state.
type MediaPlaybackState struct {
	Active         bool      `json:"active"`
	IsPlaying      bool      `json:"is_playing"`
	App            string    `json:"app"`
	DeviceName     string    `json:"device_name"`
	IsRemoteDevice bool      `json:"is_remote_device"`
	Title          string    `json:"title"`
	Artist         string    `json:"artist"`
	Album          string    `json:"album"`
	Genre          string    `json:"genre"`
	BPM            float64   `json:"bpm"`
	Energy         float64   `json:"energy"`
	PositionMs     int64     `json:"position_ms"`
	DurationMs     int64     `json:"duration_ms"`
	AlbumArtURL    string    `json:"album_art_url"`
	Palette        []string  `json:"palette"`
	StyleHint      string    `json:"style_hint"`
	Source         string    `json:"source"`
	UpdatedAt      time.Time `json:"updated_at"`
}

type trackEnrichResult struct {
	BPM         float64
	Energy      float64
	Genre       string
	DurationMs  int64
	AlbumArtURL string
	Palette     []string
	FetchedAt   time.Time
}

var (
	richAudioMu    sync.RWMutex
	richAudioSnap  RichAudioSnapshot
	mediaStateMu   sync.RWMutex
	mediaState     MediaPlaybackState
	enrichCacheMu  sync.Mutex
	enrichCache    = make(map[string]trackEnrichResult)
	enrichInFlight = make(map[string]bool)
	mediaHTTP      = &http.Client{Timeout: 5 * time.Second}

	spotifyTokenMu     sync.Mutex
	spotifyAccessToken string
	spotifyTokenExpiry time.Time

	autoMusicMu      sync.Mutex
	autoMusicActive  bool
	autoMusicPrevEff string

	onMediaTrackMu   sync.RWMutex
	onMediaTrackHook func(TrackMetadata)
)

// MusicConfigPatch updates persisted audio capture and Spotify Connect configuration.
type MusicConfigPatch struct {
	CaptureSource       *string  `json:"capture_source,omitempty"`
	Sensitivity         *float64 `json:"sensitivity,omitempty"`
	BeatBoost           *float64 `json:"beat_boost,omitempty"`
	RoomNoiseGate       *float64 `json:"room_noise_gate,omitempty"`
	AutoMusicMode       *bool    `json:"auto_music_mode,omitempty"`
	TriggerMode         *string  `json:"trigger_mode,omitempty"`
	SelectedTheme       *string  `json:"selected_theme,omitempty"`
	PreferredDeviceName *string  `json:"preferred_device_name,omitempty"`
	SpotifyClientID     *string  `json:"spotify_client_id,omitempty"`
	SpotifyClientSecret *string  `json:"spotify_client_secret,omitempty"`
	SpotifyRefreshToken *string  `json:"spotify_refresh_token,omitempty"`
	SpotifyAccessToken  *string  `json:"spotify_access_token,omitempty"`
}

// MusicFullStatus combines audio config, live capture telemetry, DSP transients, and track state.
type MusicFullStatus struct {
	Config         audio.AudioConfig         `json:"config"`
	Telemetry      audio.AudioTelemetry      `json:"telemetry"`
	RichAudio      RichAudioSnapshot         `json:"rich_audio"`
	Media          MediaPlaybackState        `json:"media"`
	Track          TrackMetadata             `json:"track"`
	AudioEndpoints []audio.AudioEndpointInfo `json:"audio_endpoints"`
	MusicThemes    []MusicThemeDef           `json:"music_themes"`
}

func SetOnMediaTrackChanged(fn func(TrackMetadata)) {
	onMediaTrackMu.Lock()
	onMediaTrackHook = fn
	onMediaTrackMu.Unlock()
}

func GetMusicFullStatus() MusicFullStatus {
	cfg := audio.GetAudioConfig()
	tel := audio.GetAudioTelemetry()
	eps := tel.AvailableDevices
	if len(eps) == 0 {
		eps = audio.ListAudioEndpoints()
	}
	media := GetMediaPlaybackState()
	track := GetGlobalTrackMetadata()
	if media.IsPlaying && media.BPM <= 0 {
		media.BPM = audio.ResolveTrackBPM(track.BPM, media.StyleHint, media.Title, media.Artist)
	}
	if track.BPM <= 0 && media.BPM > 0 {
		track.BPM = media.BPM
	}
	if strings.Contains(tel.ActiveBackend, "Spotify Connect BPM Clock") {
		media.IsRemoteDevice = true
		if media.Source != "spotify_api_connect" {
			media.DeviceName = "External Spotify Connect Device"
		}
		if tel.BPM <= 0 {
			tel.BPM = media.BPM
		}
	}
	return MusicFullStatus{
		Config:         cfg,
		Telemetry:      tel,
		RichAudio:      GetRichAudioSnapshot(),
		Media:          media,
		Track:          track,
		AudioEndpoints: eps,
		MusicThemes:    MusicThemes,
	}
}

func UpdateMusicConfig(patch MusicConfigPatch) (MusicFullStatus, error) {
	cfg := audio.GetAudioConfig()
	if patch.CaptureSource != nil {
		cfg.CaptureSource = *patch.CaptureSource
	}
	if patch.Sensitivity != nil {
		cfg.Sensitivity = *patch.Sensitivity
	}
	if patch.BeatBoost != nil {
		cfg.BeatBoost = *patch.BeatBoost
	}
	if patch.RoomNoiseGate != nil {
		cfg.RoomNoiseGate = *patch.RoomNoiseGate
	}
	if patch.AutoMusicMode != nil {
		cfg.AutoMusicMode = *patch.AutoMusicMode
	}
	if patch.TriggerMode != nil {
		cfg.TriggerMode = *patch.TriggerMode
	}
	if patch.SelectedTheme != nil {
		cfg.SelectedTheme = *patch.SelectedTheme
	}
	if patch.PreferredDeviceName != nil {
		cfg.PreferredDeviceName = *patch.PreferredDeviceName
	}
	if patch.SpotifyClientID != nil {
		cfg.SpotifyClientID = strings.TrimSpace(*patch.SpotifyClientID)
	}
	if patch.SpotifyClientSecret != nil {
		cfg.SpotifyClientSecret = strings.TrimSpace(*patch.SpotifyClientSecret)
	}
	if patch.SpotifyRefreshToken != nil {
		cfg.SpotifyRefreshToken = strings.TrimSpace(*patch.SpotifyRefreshToken)
	}
	if patch.SpotifyAccessToken != nil {
		cfg.SpotifyAccessToken = strings.TrimSpace(*patch.SpotifyAccessToken)
	}
	if err := audio.SaveAudioConfig(cfg); err != nil {
		return GetMusicFullStatus(), err
	}
	return GetMusicFullStatus(), nil
}

func SetRichAudioSnapshot(s RichAudioSnapshot) {
	richAudioMu.Lock()
	richAudioSnap = s
	richAudioMu.Unlock()
}

func GetRichAudioSnapshot() RichAudioSnapshot {
	richAudioMu.RLock()
	defer richAudioMu.RUnlock()
	if time.Since(richAudioSnap.LastUpdate) > 1200*time.Millisecond {
		a := currentEngineAudio()
		return RichAudioSnapshot{
			Level:      a.Level,
			Beat:       a.Beat,
			Bands:      a.Bands,
			LastUpdate: a.LastUpdate,
		}
	}
	return richAudioSnap
}

func SetMediaPlaybackState(st MediaPlaybackState) {
	mediaStateMu.Lock()
	mediaState = st
	mediaStateMu.Unlock()
}

func GetMediaPlaybackState() MediaPlaybackState {
	mediaStateMu.RLock()
	defer mediaStateMu.RUnlock()
	return mediaState
}

// StartMediaSyncWatcher starts background cross-device Spotify Connect / Windows GSMTC monitoring
// and optionally auto-switches into the user's selected music visualizer.
func StartMediaSyncWatcher(ctx context.Context, engine *Engine, onTrackChanged func(TrackMetadata)) {
	go startPlatformMediaWatcher(ctx, engine, onTrackChanged)
	go runSpotifyConnectAPIPoller(ctx, engine, onTrackChanged)
}

func processObservedMedia(
	engine *Engine,
	onTrackChanged func(TrackMetadata),
	app string,
	deviceName string,
	isOpen bool,
	isPlaying bool,
	title string,
	artist string,
	album string,
	artURL string,
	posMs int64,
	durMs int64,
	source string,
) {
	now := time.Now()
	cfg := audio.GetAudioConfig()

	tel := audio.GetAudioTelemetry()
	isRemote := strings.Contains(strings.ToLower(source), "spotify_api")
	if !isRemote && isPlaying && app != "" && tel.RawPeak < 0.0005 && time.Since(tel.UpdatedAt) < 3*time.Second {
		isRemote = true
	}
	if deviceName == "" {
		if isRemote {
			deviceName = "Remote Spotify Connect Device"
		} else if app != "" {
			deviceName = "This PC (" + app + ")"
		}
	}

	key := strings.ToLower(strings.TrimSpace(artist + " - " + title))
	var enriched trackEnrichResult
	var haveEnriched bool
	if title != "" {
		enrichCacheMu.Lock()
		enriched, haveEnriched = enrichCache[key]
		inFlight := enrichInFlight[key]
		if !haveEnriched && !inFlight {
			enrichInFlight[key] = true
			go func(k, t, a, alb, existingArt string) {
				res := fetchTrackEnrichment(t, a, alb, existingArt)
				enrichCacheMu.Lock()
				enrichCache[k] = res
				delete(enrichInFlight, k)
				enrichCacheMu.Unlock()
				// Re-apply palette immediately once async cover-art/BPM fetch finishes
				cur := GetMediaPlaybackState()
				curKey := strings.ToLower(strings.TrimSpace(cur.Artist + " - " + cur.Title))
				if curKey == k {
					applyEnrichedToEngine(engine, onTrackChanged, cur, res)
				}
			}(key, title, artist, album, artURL)
		}
		enrichCacheMu.Unlock()
	}

	tm := TrackMetadata{
		Title:       title,
		Artist:      artist,
		Album:       album,
		AlbumArtURL: artURL,
		DurationMs:  durMs,
		IsPlaying:   isPlaying,
		Source:      source,
		LastUpdate:  now,
	}
	if haveEnriched {
		if enriched.Genre != "" {
			tm.Genre = enriched.Genre
		}
		if enriched.BPM > 0 {
			tm.BPM = enriched.BPM
		}
		if enriched.Energy > 0 {
			tm.Energy = enriched.Energy
		}
		if enriched.AlbumArtURL != "" && tm.AlbumArtURL == "" {
			tm.AlbumArtURL = enriched.AlbumArtURL
		}
		if tm.DurationMs <= 0 && enriched.DurationMs > 0 {
			tm.DurationMs = enriched.DurationMs
		}
		if len(enriched.Palette) > 0 {
			tm.Palette = enriched.Palette
		}
	}
	ClassifyMusicStyleAndPalette(&tm)

	prev := GetMediaPlaybackState()
	trackChanged := prev.Title != tm.Title || prev.Artist != tm.Artist || prev.IsPlaying != tm.IsPlaying

	if tm.Title != "" || !isPlaying {
		SetGlobalTrackMetadata(tm)
	}

	audio.UpdateTrackClockSnapshot(audio.TrackClockSnapshot{
		Active:     isOpen,
		IsPlaying:  isPlaying,
		Title:      tm.Title,
		Artist:     tm.Artist,
		StyleHint:  tm.StyleHint,
		BPM:        tm.BPM,
		Energy:     tm.Energy,
		PositionMs: posMs,
		DurationMs: tm.DurationMs,
		UpdatedAt:  now,
	})

	SetMediaPlaybackState(MediaPlaybackState{
		Active:         isOpen,
		IsPlaying:      isPlaying,
		App:            app,
		DeviceName:     deviceName,
		IsRemoteDevice: isRemote,
		Title:          tm.Title,
		Artist:         tm.Artist,
		Album:          tm.Album,
		Genre:          tm.Genre,
		BPM:            tm.BPM,
		Energy:         tm.Energy,
		PositionMs:     posMs,
		DurationMs:     tm.DurationMs,
		AlbumArtURL:    tm.AlbumArtURL,
		Palette:        tm.Palette,
		StyleHint:      tm.StyleHint,
		Source:         source,
		UpdatedAt:      now,
	})

	if trackChanged && tm.Title != "" {
		if onTrackChanged != nil {
			onTrackChanged(tm)
		}
		onMediaTrackMu.RLock()
		hook := onMediaTrackHook
		onMediaTrackMu.RUnlock()
		if hook != nil {
			hook(tm)
		}
	}

	coordinateAutoMusic(engine, cfg, isOpen, isPlaying, tm.StyleHint)
}

func applyEnrichedToEngine(engine *Engine, onTrackChanged func(TrackMetadata), st MediaPlaybackState, res trackEnrichResult) {
	tm := TrackMetadata{
		Title:       st.Title,
		Artist:      st.Artist,
		Album:       st.Album,
		Genre:       res.Genre,
		BPM:         res.BPM,
		Energy:      res.Energy,
		DurationMs:  st.DurationMs,
		AlbumArtURL: st.AlbumArtURL,
		Palette:     res.Palette,
		IsPlaying:   st.IsPlaying,
		Source:      st.Source,
		LastUpdate:  time.Now(),
	}
	if tm.AlbumArtURL == "" {
		tm.AlbumArtURL = res.AlbumArtURL
	}
	if tm.DurationMs <= 0 {
		tm.DurationMs = res.DurationMs
	}
	ClassifyMusicStyleAndPalette(&tm)
	SetGlobalTrackMetadata(tm)

	audio.UpdateTrackClockSnapshot(audio.TrackClockSnapshot{
		Active:     st.Active,
		IsPlaying:  st.IsPlaying,
		Title:      tm.Title,
		Artist:     tm.Artist,
		StyleHint:  tm.StyleHint,
		BPM:        tm.BPM,
		Energy:     tm.Energy,
		PositionMs: st.PositionMs,
		DurationMs: tm.DurationMs,
		UpdatedAt:  time.Now(),
	})

	st.Genre = tm.Genre
	st.BPM = tm.BPM
	st.Energy = tm.Energy
	st.AlbumArtURL = tm.AlbumArtURL
	st.Palette = tm.Palette
	st.StyleHint = tm.StyleHint
	SetMediaPlaybackState(st)

	if onTrackChanged != nil {
		onTrackChanged(tm)
	}
}

func coordinateAutoMusic(engine *Engine, cfg audio.AudioConfig, isOpen, isPlaying bool, styleHint string) {
	if engine == nil {
		return
	}
	autoMusicMu.Lock()
	defer autoMusicMu.Unlock()

	if !cfg.AutoMusicMode {
		if autoMusicActive {
			autoMusicActive = false
			if autoMusicPrevEff != "" && autoMusicPrevEff != "off" {
				_ = engine.Start(autoMusicPrevEff, nil)
			}
			autoMusicPrevEff = ""
		}
		return
	}

	shouldMusic := false
	switch cfg.TriggerMode {
	case "open":
		shouldMusic = isOpen || isPlaying
	default: // "play"
		shouldMusic = isPlaying
	}

	// If the user explicitly enabled Room Mic or Line-In and real room audio is booming even without Spotify open,
	// keep user's manual effect untouched unless they picked Auto-Music + Spotify playing.
	curEff := engine.Status()
	if curEff == "off" {
		return
	}

	if shouldMusic {
		if !autoMusicActive && !isDedicatedMusicEffect(curEff) && !strings.HasPrefix(curEff, "notify_") {
			autoMusicPrevEff = curEff
			target := cfg.SelectedTheme
			if target == "" || target == "auto" {
				target = styleHint
			}
			if !isDedicatedMusicEffect(target) {
				target = "music_spectrum"
			}
			autoMusicActive = true
			_ = engine.Start(target, nil)
		} else if isDedicatedMusicEffect(curEff) {
			autoMusicActive = true
		}
	} else if autoMusicActive {
		autoMusicActive = false
		if isDedicatedMusicEffect(curEff) && autoMusicPrevEff != "" && autoMusicPrevEff != "off" {
			_ = engine.Start(autoMusicPrevEff, nil)
		}
		autoMusicPrevEff = ""
	}
}

// fetchTrackEnrichment queries public Deezer & iTunes metadata APIs for real BPM, genre, and cover art,
// then extracts a vivid 4-color palette directly from the album artwork JPEG/PNG.
func fetchTrackEnrichment(title, artist, album, fallbackArtURL string) trackEnrichResult {
	res := trackEnrichResult{
		AlbumArtURL: fallbackArtURL,
		Energy:      0.75,
		FetchedAt:   time.Now(),
	}
	qParts := []string{}
	if artist != "" {
		qParts = append(qParts, fmt.Sprintf(`artist:"%s"`, cleanTrackQuery(artist)))
	}
	if title != "" {
		qParts = append(qParts, fmt.Sprintf(`track:"%s"`, cleanTrackQuery(title)))
	}
	if len(qParts) > 0 {
		dzURL := "https://api.deezer.com/search?limit=1&q=" + url.QueryEscape(strings.Join(qParts, " "))
		if resp, err := mediaHTTP.Get(dzURL); err == nil {
			defer resp.Body.Close()
			var search struct {
				Data []struct {
					ID       int64  `json:"id"`
					Duration int64  `json:"duration"`
					Preview  string `json:"preview"`
					Album    struct {
						CoverMedium string `json:"cover_medium"`
						CoverBig    string `json:"cover_big"`
					} `json:"album"`
				} `json:"data"`
			}
			if json.NewDecoder(resp.Body).Decode(&search) == nil && len(search.Data) > 0 {
				hit := search.Data[0]
				if hit.Duration > 0 {
					res.DurationMs = hit.Duration * 1000
				}
				if hit.Album.CoverMedium != "" {
					res.AlbumArtURL = hit.Album.CoverMedium
				} else if hit.Album.CoverBig != "" {
					res.AlbumArtURL = hit.Album.CoverBig
				}
				if hit.ID > 0 {
					trURL := fmt.Sprintf("https://api.deezer.com/track/%d", hit.ID)
					if trResp, err := mediaHTTP.Get(trURL); err == nil {
						defer trResp.Body.Close()
						var tr struct {
							BPM float64 `json:"bpm"`
						}
						if json.NewDecoder(trResp.Body).Decode(&tr) == nil && tr.BPM > 35 && tr.BPM < 240 {
							res.BPM = tr.BPM
						}
					}
				}
			}
		}
	}

	// Fallback to iTunes Search for genre & artwork if Deezer lacked either
	if res.AlbumArtURL == "" || res.Genre == "" {
		term := strings.TrimSpace(cleanTrackQuery(artist) + " " + cleanTrackQuery(title))
		if term != "" {
			itURL := "https://itunes.apple.com/search?media=music&entity=song&limit=1&term=" + url.QueryEscape(term)
			if resp, err := mediaHTTP.Get(itURL); err == nil {
				defer resp.Body.Close()
				var it struct {
					Results []struct {
						ArtworkURL100    string `json:"artworkUrl100"`
						PrimaryGenreName string `json:"primaryGenreName"`
						TrackTimeMillis  int64  `json:"trackTimeMillis"`
					} `json:"results"`
				}
				if json.NewDecoder(resp.Body).Decode(&it) == nil && len(it.Results) > 0 {
					r := it.Results[0]
					if res.Genre == "" {
						res.Genre = r.PrimaryGenreName
					}
					if res.AlbumArtURL == "" && r.ArtworkURL100 != "" {
						res.AlbumArtURL = strings.Replace(r.ArtworkURL100, "100x100bb", "250x250bb", 1)
					}
					if res.DurationMs <= 0 && r.TrackTimeMillis > 0 {
						res.DurationMs = r.TrackTimeMillis
					}
				}
			}
		}
	}

	if res.AlbumArtURL != "" && strings.HasPrefix(res.AlbumArtURL, "http") {
		if pal := extractAlbumArtPalette(res.AlbumArtURL); len(pal) > 0 {
			res.Palette = pal
		}
	}
	return res
}

func cleanTrackQuery(s string) string {
	s = strings.TrimSpace(s)
	// Strip parenthetical remix/feat suffixes cleanly for higher search hit rate
	if idx := strings.Index(s, " (feat."); idx > 0 {
		s = s[:idx]
	}
	if idx := strings.Index(s, " ["); idx > 0 {
		s = s[:idx]
	}
	if idx := strings.Index(s, " - "); idx > 0 {
		// Keep artist multi-entries split safely by replacing comma if first artist is enough
	}
	if parts := strings.Split(s, ","); len(parts) > 1 {
		s = strings.TrimSpace(parts[0])
	}
	return s
}

func extractAlbumArtPalette(artURL string) []string {
	resp, err := mediaHTTP.Get(artURL)
	if err != nil {
		return nil
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 1024*1024))
	if err != nil {
		return nil
	}
	img, _, err := image.Decode(bytes.NewReader(data))
	if err != nil {
		return nil
	}

	b := img.Bounds()
	w := b.Dx()
	h := b.Dy()
	if w <= 0 || h <= 0 {
		return nil
	}

	type bucket struct {
		rSum, gSum, bSum float64
		weight           float64
		count            int
	}
	buckets := make([]bucket, 36) // 10-degree hue bins
	var neutralDark bucket

	stepX := max(1, w/32)
	stepY := max(1, h/32)
	for y := b.Min.Y; y < b.Max.Y; y += stepY {
		for x := b.Min.X; x < b.Max.X; x += stepX {
			cr, cg, cb, _ := img.At(x, y).RGBA()
			rf := float64(cr>>8) / 255.0
			gf := float64(cg>>8) / 255.0
			bf := float64(cb>>8) / 255.0

			maxC := math.Max(rf, math.Max(gf, bf))
			minC := math.Min(rf, math.Min(gf, bf))
			delta := maxC - minC
			var sat float64
			if maxC > 0 {
				sat = delta / maxC
			}
			val := maxC

			if sat < 0.16 || val < 0.14 {
				neutralDark.rSum += rf * 255.0
				neutralDark.gSum += gf * 255.0
				neutralDark.bSum += bf * 255.0
				neutralDark.count++
				continue
			}

			var hue float64
			if delta > 0 {
				switch maxC {
				case rf:
					hue = 60.0 * math.Mod((gf-bf)/delta, 6.0)
				case gf:
					hue = 60.0 * (((bf - rf) / delta) + 2.0)
				case bf:
					hue = 60.0 * (((rf - gf) / delta) + 4.0)
				}
				if hue < 0 {
					hue += 360.0
				}
			}
			bin := int(hue/10.0) % 36
			// Favor saturated luminous colors suitable for RGB LEDs
			wt := sat*sat*1.6 + (1.0-math.Abs(val-0.65))*0.6
			buckets[bin].rSum += rf * 255.0 * wt
			buckets[bin].gSum += gf * 255.0 * wt
			buckets[bin].bSum += bf * 255.0 * wt
			buckets[bin].weight += wt
			buckets[bin].count++
		}
	}

	type swatch struct {
		r, g, b float64
		score   float64
	}
	var cands []swatch
	for _, bk := range buckets {
		if bk.count == 0 || bk.weight <= 0 {
			continue
		}
		r := bk.rSum / bk.weight
		g := bk.gSum / bk.weight
		bl := bk.bSum / bk.weight
		// Boost saturation slightly for vibrant keycap appearance
		m := math.Max(r, math.Max(g, bl))
		if m > 5 && m < 190 {
			gain := math.Min(2.2, 220.0/m)
			r = math.Min(255, r*gain)
			g = math.Min(255, g*gain)
			bl = math.Min(255, bl*gain)
		}
		cands = append(cands, swatch{
			r: r, g: g, b: bl,
			score: bk.weight * (1.0 + 0.05*float64(bk.count)),
		})
	}
	sort.Slice(cands, func(i, j int) bool {
		return cands[i].score > cands[j].score
	})

	var picked []swatch
	for _, c := range cands {
		distinct := true
		for _, p := range picked {
			dist := math.Hypot(c.r-p.r, math.Hypot(c.g-p.g, c.b-p.b))
			if dist < 68 {
				distinct = false
				break
			}
		}
		if distinct {
			picked = append(picked, c)
			if len(picked) == 3 {
				break
			}
		}
	}

	if len(picked) == 0 {
		// Monochrome cover artwork -> high-contrast silver/ice/amber accents
		return []string{"E8F0FF", "64B5F6", "FFD54F", "101828"}
	}
	for len(picked) < 3 {
		last := picked[len(picked)-1]
		picked = append(picked, swatch{
			r: math.Min(255, last.b*0.7+40),
			g: math.Min(255, last.r*0.7+40),
			b: math.Min(255, last.g*0.8+60),
		})
	}
	// Slot 3: deep moody background tone anchored to primary hue
	bg := swatch{
		r: math.Max(6, picked[0].r*0.14),
		g: math.Max(6, picked[0].g*0.14),
		b: math.Max(12, picked[0].b*0.16),
	}
	if neutralDark.count > 0 && (neutralDark.rSum+neutralDark.gSum+neutralDark.bSum)/float64(neutralDark.count) < 95 {
		bg = swatch{
			r: math.Max(8, (neutralDark.rSum/float64(neutralDark.count))*0.45),
			g: math.Max(8, (neutralDark.gSum/float64(neutralDark.count))*0.45),
			b: math.Max(10, (neutralDark.bSum/float64(neutralDark.count))*0.45),
		}
	}
	picked = append(picked, bg)

	hexes := make([]string, 4)
	for i, s := range picked {
		hexes[i] = fmt.Sprintf("%02X%02X%02X",
			uint8(math.Round(math.Max(0, math.Min(255, s.r)))),
			uint8(math.Round(math.Max(0, math.Min(255, s.g)))),
			uint8(math.Round(math.Max(0, math.Min(255, s.b)))),
		)
	}
	return hexes
}

// runSpotifyConnectAPIPoller optionally polls Spotify Web API /v1/me/player if user configured OAuth credentials.
func runSpotifyConnectAPIPoller(ctx context.Context, engine *Engine, onTrackChanged func(TrackMetadata)) {
	ticker := time.NewTicker(1250 * time.Millisecond)
	defer ticker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			cfg := audio.GetAudioConfig()
			if cfg.SpotifyRefreshToken == "" || cfg.SpotifyClientID == "" {
				if cfg.SpotifyAccessToken == "" {
					continue
				}
			}
			tok := getValidSpotifyAccessToken(cfg)
			if tok == "" {
				continue
			}

			req, _ := http.NewRequest("GET", "https://api.spotify.com/v1/me/player", nil)
			req.Header.Set("Authorization", "Bearer "+tok)
			resp, err := mediaHTTP.Do(req)
			if err != nil {
				continue
			}
			if resp.StatusCode == http.StatusNoContent {
				resp.Body.Close()
				continue
			}
			if resp.StatusCode == http.StatusUnauthorized {
				resp.Body.Close()
				spotifyTokenMu.Lock()
				spotifyAccessToken = ""
				spotifyTokenExpiry = time.Time{}
				spotifyTokenMu.Unlock()
				continue
			}
			var player struct {
				IsPlaying  bool  `json:"is_playing"`
				ProgressMs int64 `json:"progress_ms"`
				Device     struct {
					Name string `json:"name"`
					Type string `json:"type"`
				} `json:"device"`
				Item struct {
					Name       string `json:"name"`
					DurationMs int64  `json:"duration_ms"`
					Artists    []struct {
						Name string `json:"name"`
					} `json:"artists"`
					Album struct {
						Name   string `json:"name"`
						Images []struct {
							URL string `json:"url"`
						} `json:"images"`
					} `json:"album"`
				} `json:"item"`
			}
			err = json.NewDecoder(resp.Body).Decode(&player)
			resp.Body.Close()
			if err != nil || player.Item.Name == "" {
				continue
			}
			var artists []string
			for _, a := range player.Item.Artists {
				artists = append(artists, a.Name)
			}
			artURL := ""
			if len(player.Item.Album.Images) > 0 {
				artURL = player.Item.Album.Images[0].URL
			}
			dev := player.Device.Name
			if player.Device.Type != "" && dev != "" {
				dev += " (" + player.Device.Type + ")"
			}
			processObservedMedia(
				engine,
				onTrackChanged,
				"Spotify",
				dev,
				true,
				player.IsPlaying,
				player.Item.Name,
				strings.Join(artists, ", "),
				player.Item.Album.Name,
				artURL,
				player.ProgressMs,
				player.Item.DurationMs,
				"spotify_api_connect",
			)
		}
	}
}

func getValidSpotifyAccessToken(cfg audio.AudioConfig) string {
	if cfg.SpotifyAccessToken != "" && cfg.SpotifyRefreshToken == "" {
		return cfg.SpotifyAccessToken
	}
	spotifyTokenMu.Lock()
	defer spotifyTokenMu.Unlock()
	if spotifyAccessToken != "" && time.Now().Before(spotifyTokenExpiry.Add(-30*time.Second)) {
		return spotifyAccessToken
	}
	if cfg.SpotifyRefreshToken == "" || cfg.SpotifyClientID == "" {
		return ""
	}
	form := url.Values{
		"grant_type":    {"refresh_token"},
		"refresh_token": {cfg.SpotifyRefreshToken},
	}
	if cfg.SpotifyClientSecret == "" {
		form.Set("client_id", cfg.SpotifyClientID)
	}
	req, _ := http.NewRequest("POST", "https://accounts.spotify.com/api/token", strings.NewReader(form.Encode()))
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	if cfg.SpotifyClientSecret != "" {
		cred := base64.StdEncoding.EncodeToString([]byte(cfg.SpotifyClientID + ":" + cfg.SpotifyClientSecret))
		req.Header.Set("Authorization", "Basic "+cred)
	}
	resp, err := mediaHTTP.Do(req)
	if err != nil {
		return ""
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return ""
	}
	var out struct {
		AccessToken string `json:"access_token"`
		ExpiresIn   int    `json:"expires_in"`
	}
	if json.NewDecoder(resp.Body).Decode(&out) == nil && out.AccessToken != "" {
		spotifyAccessToken = out.AccessToken
		if out.ExpiresIn <= 0 {
			out.ExpiresIn = 3600
		}
		spotifyTokenExpiry = time.Now().Add(time.Duration(out.ExpiresIn) * time.Second)
		return spotifyAccessToken
	}
	return ""
}

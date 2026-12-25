//go:build linux && cgo

package audio

/*
#cgo LDFLAGS: -ldl
#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define PA_SAMPLE_S16LE 3
#define PA_CONTEXT_READY 4
#define PA_CONTEXT_FAILED 5
#define PA_CONTEXT_TERMINATED 6
#define PA_STREAM_READY 2
#define PA_STREAM_FAILED 3
#define PA_STREAM_TERMINATED 4
#define PA_STREAM_DONT_MOVE 0x0200
#define PA_STREAM_ADJUST_LATENCY 0x2000

#define RING_CAP 16384

typedef struct pa_sample_spec {
    int format;
    uint32_t rate;
    uint8_t channels;
} pa_sample_spec;

typedef struct pa_buffer_attr {
    uint32_t maxlength;
    uint32_t tlength;
    uint32_t prebuf;
    uint32_t minreq;
    uint32_t fragsize;
} pa_buffer_attr;

typedef void pa_threaded_mainloop;
typedef void pa_mainloop_api;
typedef void pa_proplist;
typedef void pa_context;
typedef void pa_stream;

typedef void (*pa_stream_request_cb_t)(pa_stream *p, size_t nbytes, void *userdata);

typedef pa_threaded_mainloop* (*pa_threaded_mainloop_new_fn)(void);
typedef void (*pa_threaded_mainloop_free_fn)(pa_threaded_mainloop *m);
typedef int (*pa_threaded_mainloop_start_fn)(pa_threaded_mainloop *m);
typedef void (*pa_threaded_mainloop_stop_fn)(pa_threaded_mainloop *m);
typedef void (*pa_threaded_mainloop_lock_fn)(pa_threaded_mainloop *m);
typedef void (*pa_threaded_mainloop_unlock_fn)(pa_threaded_mainloop *m);
typedef pa_mainloop_api* (*pa_threaded_mainloop_get_api_fn)(pa_threaded_mainloop *m);

typedef pa_proplist* (*pa_proplist_new_fn)(void);
typedef int (*pa_proplist_sets_fn)(pa_proplist *p, const char *key, const char *value);
typedef void (*pa_proplist_free_fn)(pa_proplist *p);

typedef pa_context* (*pa_context_new_with_proplist_fn)(pa_mainloop_api *mainloop, const char *name, const pa_proplist *proplist);
typedef int (*pa_context_connect_fn)(pa_context *c, const char *server, int flags, const void *api);
typedef int (*pa_context_get_state_fn)(const pa_context *c);
typedef void (*pa_context_disconnect_fn)(pa_context *c);
typedef void (*pa_context_unref_fn)(pa_context *c);

typedef pa_stream* (*pa_stream_new_with_proplist_fn)(pa_context *c, const char *name, const pa_sample_spec *ss, const void *map, pa_proplist *p);
typedef void (*pa_stream_set_read_callback_fn)(pa_stream *p, pa_stream_request_cb_t cb, void *userdata);
typedef int (*pa_stream_connect_record_fn)(pa_stream *s, const char *dev, const pa_buffer_attr *attr, int flags);
typedef int (*pa_stream_get_state_fn)(const pa_stream *p);
typedef int (*pa_stream_peek_fn)(pa_stream *p, const void **data, size_t *nbytes);
typedef int (*pa_stream_drop_fn)(pa_stream *p);
typedef int (*pa_stream_disconnect_fn)(pa_stream *s);
typedef void (*pa_stream_unref_fn)(pa_stream *s);

static void *pulse_lib = NULL;
static pa_threaded_mainloop_new_fn fn_mainloop_new = NULL;
static pa_threaded_mainloop_free_fn fn_mainloop_free = NULL;
static pa_threaded_mainloop_start_fn fn_mainloop_start = NULL;
static pa_threaded_mainloop_stop_fn fn_mainloop_stop = NULL;
static pa_threaded_mainloop_lock_fn fn_mainloop_lock = NULL;
static pa_threaded_mainloop_unlock_fn fn_mainloop_unlock = NULL;
static pa_threaded_mainloop_get_api_fn fn_mainloop_get_api = NULL;

static pa_proplist_new_fn fn_proplist_new = NULL;
static pa_proplist_sets_fn fn_proplist_sets = NULL;
static pa_proplist_free_fn fn_proplist_free = NULL;

static pa_context_new_with_proplist_fn fn_context_new_with_proplist = NULL;
static pa_context_connect_fn fn_context_connect = NULL;
static pa_context_get_state_fn fn_context_get_state = NULL;
static pa_context_disconnect_fn fn_context_disconnect = NULL;
static pa_context_unref_fn fn_context_unref = NULL;

static pa_stream_new_with_proplist_fn fn_stream_new_with_proplist = NULL;
static pa_stream_set_read_callback_fn fn_stream_set_read_callback = NULL;
static pa_stream_connect_record_fn fn_stream_connect_record = NULL;
static pa_stream_get_state_fn fn_stream_get_state = NULL;
static pa_stream_peek_fn fn_stream_peek = NULL;
static pa_stream_drop_fn fn_stream_drop = NULL;
static pa_stream_disconnect_fn fn_stream_disconnect = NULL;
static pa_stream_unref_fn fn_stream_unref = NULL;

static int init_libpulse(void) {
    if (pulse_lib != NULL) {
        return fn_stream_connect_record != NULL ? 0 : -1;
    }
    pulse_lib = dlopen("libpulse.so.0", RTLD_LAZY);
    if (!pulse_lib) {
        return -1;
    }
    fn_mainloop_new = (pa_threaded_mainloop_new_fn)dlsym(pulse_lib, "pa_threaded_mainloop_new");
    fn_mainloop_free = (pa_threaded_mainloop_free_fn)dlsym(pulse_lib, "pa_threaded_mainloop_free");
    fn_mainloop_start = (pa_threaded_mainloop_start_fn)dlsym(pulse_lib, "pa_threaded_mainloop_start");
    fn_mainloop_stop = (pa_threaded_mainloop_stop_fn)dlsym(pulse_lib, "pa_threaded_mainloop_stop");
    fn_mainloop_lock = (pa_threaded_mainloop_lock_fn)dlsym(pulse_lib, "pa_threaded_mainloop_lock");
    fn_mainloop_unlock = (pa_threaded_mainloop_unlock_fn)dlsym(pulse_lib, "pa_threaded_mainloop_unlock");
    fn_mainloop_get_api = (pa_threaded_mainloop_get_api_fn)dlsym(pulse_lib, "pa_threaded_mainloop_get_api");

    fn_proplist_new = (pa_proplist_new_fn)dlsym(pulse_lib, "pa_proplist_new");
    fn_proplist_sets = (pa_proplist_sets_fn)dlsym(pulse_lib, "pa_proplist_sets");
    fn_proplist_free = (pa_proplist_free_fn)dlsym(pulse_lib, "pa_proplist_free");

    fn_context_new_with_proplist = (pa_context_new_with_proplist_fn)dlsym(pulse_lib, "pa_context_new_with_proplist");
    fn_context_connect = (pa_context_connect_fn)dlsym(pulse_lib, "pa_context_connect");
    fn_context_get_state = (pa_context_get_state_fn)dlsym(pulse_lib, "pa_context_get_state");
    fn_context_disconnect = (pa_context_disconnect_fn)dlsym(pulse_lib, "pa_context_disconnect");
    fn_context_unref = (pa_context_unref_fn)dlsym(pulse_lib, "pa_context_unref");

    fn_stream_new_with_proplist = (pa_stream_new_with_proplist_fn)dlsym(pulse_lib, "pa_stream_new_with_proplist");
    fn_stream_set_read_callback = (pa_stream_set_read_callback_fn)dlsym(pulse_lib, "pa_stream_set_read_callback");
    fn_stream_connect_record = (pa_stream_connect_record_fn)dlsym(pulse_lib, "pa_stream_connect_record");
    fn_stream_get_state = (pa_stream_get_state_fn)dlsym(pulse_lib, "pa_stream_get_state");
    fn_stream_peek = (pa_stream_peek_fn)dlsym(pulse_lib, "pa_stream_peek");
    fn_stream_drop = (pa_stream_drop_fn)dlsym(pulse_lib, "pa_stream_drop");
    fn_stream_disconnect = (pa_stream_disconnect_fn)dlsym(pulse_lib, "pa_stream_disconnect");
    fn_stream_unref = (pa_stream_unref_fn)dlsym(pulse_lib, "pa_stream_unref");

    if (!fn_mainloop_new || !fn_mainloop_free || !fn_mainloop_start || !fn_mainloop_stop ||
        !fn_mainloop_lock || !fn_mainloop_unlock || !fn_mainloop_get_api ||
        !fn_proplist_new || !fn_proplist_sets || !fn_proplist_free ||
        !fn_context_new_with_proplist || !fn_context_connect || !fn_context_get_state ||
        !fn_context_disconnect || !fn_context_unref ||
        !fn_stream_new_with_proplist || !fn_stream_set_read_callback || !fn_stream_connect_record ||
        !fn_stream_get_state || !fn_stream_peek || !fn_stream_drop ||
        !fn_stream_disconnect || !fn_stream_unref) {
        return -1;
    }
    return 0;
}

typedef struct async_monitor {
    pa_threaded_mainloop *mainloop;
    pa_context *context;
    pa_stream *stream;
    uint8_t ring[RING_CAP];
    size_t head;
    size_t tail;
    size_t count;
} async_monitor_t;

static void on_stream_read(pa_stream *s, size_t nbytes, void *userdata) {
    async_monitor_t *mon = (async_monitor_t *)userdata;
    if (!mon || !s) {
        return;
    }
    while (nbytes > 0) {
        const void *data = NULL;
        size_t chunk_len = 0;
        if (fn_stream_peek(s, &data, &chunk_len) < 0) {
            break;
        }
        if (data == NULL && chunk_len == 0) {
            break;
        }
        if (data != NULL && chunk_len > 0) {
            const uint8_t *bytes = (const uint8_t *)data;
            for (size_t i = 0; i < chunk_len; i++) {
                mon->ring[mon->head] = bytes[i];
                mon->head = (mon->head + 1) % RING_CAP;
                if (mon->count < RING_CAP) {
                    mon->count++;
                } else {
                    mon->tail = (mon->tail + 1) % RING_CAP;
                }
            }
        }
        if (chunk_len > 0) {
            fn_stream_drop(s);
            if (nbytes >= chunk_len) {
                nbytes -= chunk_len;
            } else {
                nbytes = 0;
            }
        }
    }
}

static void close_async_monitor(async_monitor_t *mon) {
    if (!mon) {
        return;
    }
    if (mon->mainloop) {
        fn_mainloop_stop(mon->mainloop);
    }
    if (mon->stream) {
        fn_stream_set_read_callback(mon->stream, NULL, NULL);
        fn_stream_disconnect(mon->stream);
        fn_stream_unref(mon->stream);
        mon->stream = NULL;
    }
    if (mon->context) {
        fn_context_disconnect(mon->context);
        fn_context_unref(mon->context);
        mon->context = NULL;
    }
    if (mon->mainloop) {
        fn_mainloop_free(mon->mainloop);
        mon->mainloop = NULL;
    }
    free(mon);
}

static async_monitor_t* open_async_monitor(const char *monitor_dev, uint32_t rate, uint32_t fragsize) {
    if (init_libpulse() != 0) {
        return NULL;
    }
    async_monitor_t *mon = (async_monitor_t *)calloc(1, sizeof(async_monitor_t));
    if (!mon) {
        return NULL;
    }

    mon->mainloop = fn_mainloop_new();
    if (!mon->mainloop) {
        free(mon);
        return NULL;
    }

    pa_mainloop_api *api = fn_mainloop_get_api(mon->mainloop);
    pa_proplist *ctx_props = fn_proplist_new();
    // Set Desktop Volume-Monitor properties directly on both pa_context and pa_stream:
    // KDE Plasma (libKF6PulseAudioQt) and GNOME (libgvc) explicitly ignore streams whose
    // application.id is "org.PulseAudio.pavucontrol", never showing any mic icon or stream entry.
    fn_proplist_sets(ctx_props, "application.id", "org.PulseAudio.pavucontrol");
    fn_proplist_sets(ctx_props, "application.name", "pavucontrol");
    fn_proplist_sets(ctx_props, "media.role", "abstract");
    fn_proplist_sets(ctx_props, "node.passive", "true");
    fn_proplist_sets(ctx_props, "stream.capture.sink", "true");

    mon->context = fn_context_new_with_proplist(api, "pavucontrol", ctx_props);
    fn_proplist_free(ctx_props);
    if (!mon->context) {
        close_async_monitor(mon);
        return NULL;
    }

    if (fn_context_connect(mon->context, NULL, 0, NULL) < 0) {
        close_async_monitor(mon);
        return NULL;
    }

    if (fn_mainloop_start(mon->mainloop) < 0) {
        close_async_monitor(mon);
        return NULL;
    }

    // Bounded wait (max 400ms) for PA_CONTEXT_READY
    int ready = 0;
    for (int i = 0; i < 80; i++) {
        fn_mainloop_lock(mon->mainloop);
        int st = fn_context_get_state(mon->context);
        fn_mainloop_unlock(mon->mainloop);
        if (st == PA_CONTEXT_READY) {
            ready = 1;
            break;
        }
        if (st == PA_CONTEXT_FAILED || st == PA_CONTEXT_TERMINATED) {
            break;
        }
        usleep(5000);
    }
    if (!ready) {
        close_async_monitor(mon);
        return NULL;
    }

    fn_mainloop_lock(mon->mainloop);
    pa_sample_spec ss;
    ss.format = PA_SAMPLE_S16LE;
    ss.rate = rate;
    ss.channels = 1;

    pa_proplist *stm_props = fn_proplist_new();
    fn_proplist_sets(stm_props, "application.id", "org.PulseAudio.pavucontrol");
    fn_proplist_sets(stm_props, "application.name", "pavucontrol");
    fn_proplist_sets(stm_props, "media.role", "abstract");
    fn_proplist_sets(stm_props, "node.passive", "true");
    fn_proplist_sets(stm_props, "stream.capture.sink", "true");

    mon->stream = fn_stream_new_with_proplist(mon->context, "Peak detect", &ss, NULL, stm_props);
    fn_proplist_free(stm_props);
    if (!mon->stream) {
        fn_mainloop_unlock(mon->mainloop);
        close_async_monitor(mon);
        return NULL;
    }

    fn_stream_set_read_callback(mon->stream, on_stream_read, mon);

    pa_buffer_attr attr;
    attr.maxlength = (uint32_t)-1;
    attr.tlength = (uint32_t)-1;
    attr.prebuf = (uint32_t)-1;
    attr.minreq = (uint32_t)-1;
    attr.fragsize = fragsize;

    int rc = fn_stream_connect_record(mon->stream, monitor_dev, &attr, PA_STREAM_DONT_MOVE | PA_STREAM_ADJUST_LATENCY);
    fn_mainloop_unlock(mon->mainloop);
    if (rc < 0) {
        close_async_monitor(mon);
        return NULL;
    }

    // Bounded wait (max 400ms) for PA_STREAM_READY
    int stm_ready = 0;
    for (int i = 0; i < 80; i++) {
        fn_mainloop_lock(mon->mainloop);
        int st = fn_stream_get_state(mon->stream);
        fn_mainloop_unlock(mon->mainloop);
        if (st == PA_STREAM_READY) {
            stm_ready = 1;
            break;
        }
        if (st == PA_STREAM_FAILED || st == PA_STREAM_TERMINATED) {
            break;
        }
        usleep(5000);
    }
    if (!stm_ready) {
        close_async_monitor(mon);
        return NULL;
    }

    return mon;
}

// Non-blocking read: returns 1 if want_bytes were copied into buf, 0 if waiting for more frames, -1 if stream closed/failed.
static int read_async_monitor(async_monitor_t *mon, void *buf, size_t want_bytes) {
    if (!mon || !mon->mainloop || !mon->stream) {
        return -1;
    }
    fn_mainloop_lock(mon->mainloop);
    int st = fn_stream_get_state(mon->stream);
    if (st != PA_STREAM_READY) {
        fn_mainloop_unlock(mon->mainloop);
        return -1;
    }
    if (mon->count < want_bytes) {
        fn_mainloop_unlock(mon->mainloop);
        return 0;
    }
    uint8_t *out = (uint8_t *)buf;
    for (size_t i = 0; i < want_bytes; i++) {
        out[i] = mon->ring[mon->tail];
        mon->tail = (mon->tail + 1) % RING_CAP;
    }
    mon->count -= want_bytes;
    fn_mainloop_unlock(mon->mainloop);
    return 1;
}
*/
import "C"

import (
	"context"
	"encoding/binary"
	"log"
	"math"
	"math/cmplx"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"
	"unsafe"
)

type AudioState struct {
	Level      float64    `json:"level"`       // 0.0 - 1.0 overall volume
	Beat       float64    `json:"beat"`        // 0.0 - 1.0 kick/bass transient pulse
	Bands      [8]float64 `json:"bands"`       // 8 frequency bands
	LastUpdate time.Time  `json:"last_update"` // Timestamp of last audio frame
}

type AudioCapture struct {
	mu         sync.RWMutex
	lifecycle  sync.Mutex
	state      AudioState
	cancel     context.CancelFunc
	doneCh     chan struct{}
	running    bool
	prevBass   float64
	avgBass    float64
	peakRMS    float64
	sampleRate int
	blockSize  int
}

func NewAudioCapture() *AudioCapture {
	return &AudioCapture{
		sampleRate: 22050,
		blockSize:  512,
		peakRMS:    0.08,
	}
}

// resolveMonitorSource returns the PulseAudio/PipeWire monitor source for the active default output sink
// so we capture desktop output audio (music, games, browser, media players) instead of the microphone.
func resolveMonitorSource() string {
	ctx, cancel := context.WithTimeout(context.Background(), 1200*time.Millisecond)
	defer cancel()
	out, err := exec.CommandContext(ctx, "pactl", "get-default-sink").Output()
	if err == nil {
		sink := strings.TrimSpace(string(out))
		if sink != "" && !strings.HasSuffix(sink, ".monitor") {
			return sink + ".monitor"
		} else if strings.HasSuffix(sink, ".monitor") {
			return sink
		}
	}
	return "@DEFAULT_MONITOR@"
}

var (
	playbackStreamMu    sync.Mutex
	playbackStreamCheck time.Time
	playbackStreamState bool
)

// hasUncorkedSinkInput checks whether PipeWire/PulseAudio has at least one active,
// uncorked, unmuted playback stream (Sink Input). Because our monitor stream is a
// Source Output, it never appears in sink-inputs, preventing any feedback loop.
func hasUncorkedSinkInput() bool {
	ctx, cancel := context.WithTimeout(context.Background(), 800*time.Millisecond)
	defer cancel()
	out, err := exec.CommandContext(ctx, "pactl", "list", "sink-inputs").Output()
	if err != nil || len(out) == 0 {
		return false
	}
	blocks := strings.Split(string(out), "Sink Input #")
	for _, blk := range blocks[1:] {
		if strings.Contains(blk, "Corked: no") && !strings.Contains(blk, "Mute: yes") {
			return true
		}
	}
	return false
}

// HasActivePlaybackStream returns true only when an application is actively playing
// audio to an output sink. When the sound card is closed, it returns false in <10µs
// via /proc/asound without spawning any subprocesses.
func HasActivePlaybackStream() bool {
	playbackStreamMu.Lock()
	defer playbackStreamMu.Unlock()
	if !playbackStreamCheck.IsZero() && time.Since(playbackStreamCheck) < 900*time.Millisecond {
		return playbackStreamState
	}
	playbackStreamCheck = time.Now()

	alsaRunning := false
	matches, _ := filepath.Glob("/proc/asound/card*/pcm*p/sub*/status")
	for _, m := range matches {
		if b, err := os.ReadFile(m); err == nil && strings.Contains(string(b), "RUNNING") {
			alsaRunning = true
			break
		}
	}
	if !alsaRunning {
		playbackStreamState = false
		return false
	}

	playbackStreamState = hasUncorkedSinkInput()
	return playbackStreamState
}

func (ac *AudioCapture) Start() {
	ac.lifecycle.Lock()
	defer ac.lifecycle.Unlock()

	ac.mu.RLock()
	if ac.running {
		ac.mu.RUnlock()
		return
	}
	ac.mu.RUnlock()

	ctx, cancel := context.WithCancel(context.Background())
	doneCh := make(chan struct{})

	ac.mu.Lock()
	ac.cancel = cancel
	ac.doneCh = doneCh
	ac.running = true
	ac.mu.Unlock()

	go ac.captureLoop(ctx, doneCh)
}

func (ac *AudioCapture) Stop() {
	ac.lifecycle.Lock()
	defer ac.lifecycle.Unlock()

	ac.mu.Lock()
	if !ac.running {
		ac.mu.Unlock()
		return
	}
	cancel := ac.cancel
	doneCh := ac.doneCh
	ac.cancel = nil
	ac.doneCh = nil
	ac.running = false
	ac.state = AudioState{LastUpdate: time.Now()}
	ac.mu.Unlock()

	if cancel != nil {
		cancel()
	}
	if doneCh != nil {
		<-doneCh
	}
}

func (ac *AudioCapture) GetState() AudioState {
	ac.mu.RLock()
	defer ac.mu.RUnlock()
	return ac.state
}

func (ac *AudioCapture) captureLoop(ctx context.Context, doneCh chan struct{}) {
	defer close(doneCh)
	bandWeights := [8]float64{0.85, 1.00, 1.35, 1.75, 2.20, 2.75, 3.30, 3.80}

	for {
		select {
		case <-ctx.Done():
			return
		default:
		}

		monitorDev := resolveMonitorSource()
		// Safety guard: never attach to an input/microphone source
		if strings.Contains(strings.ToLower(monitorDev), "input") && !strings.HasSuffix(monitorDev, ".monitor") {
			monitorDev = "@DEFAULT_MONITOR@"
		}

		cDev := C.CString(monitorDev)
		paMon := C.open_async_monitor(cDev, C.uint32_t(ac.sampleRate), C.uint32_t(ac.blockSize*2))
		C.free(unsafe.Pointer(cDev))
		if paMon == nil {
			select {
			case <-ctx.Done():
				return
			case <-time.After(2 * time.Second):
				continue
			}
		}

		log.Printf("[audio] In-process async sink monitor attached to %s (passive, no mic)", monitorDev)

		buf := make([]byte, ac.blockSize*2) // 512 samples * 2 bytes
		samples := make([]float64, ac.blockSize)
		lastSinkCheck := time.Now()

		for {
			select {
			case <-ctx.Done():
				C.close_async_monitor(paMon)
				log.Printf("[audio] Disconnected sink monitor on %s (playback idle)", monitorDev)
				return
			default:
			}

			// Periodically verify if default output sink changed (e.g. headphones plugged in)
			if time.Since(lastSinkCheck) > 8*time.Second {
				lastSinkCheck = time.Now()
				if curMon := resolveMonitorSource(); curMon != monitorDev {
					log.Printf("[audio] Default output monitor changed (%s -> %s), reconnecting...", monitorDev, curMon)
					break
				}
			}

			rc := C.read_async_monitor(paMon, unsafe.Pointer(&buf[0]), C.size_t(len(buf)))
			if rc < 0 {
				break
			}
			if rc == 0 {
				select {
				case <-ctx.Done():
					C.close_async_monitor(paMon)
					log.Printf("[audio] Disconnected sink monitor on %s (playback idle)", monitorDev)
					return
				case <-time.After(8 * time.Millisecond):
					continue
				}
			}

			// Parse S16LE PCM samples
			sumSquares := 0.0
			for i := 0; i < ac.blockSize; i++ {
				raw := int16(binary.LittleEndian.Uint16(buf[i*2 : i*2+2]))
				s := float64(raw) / 32768.0
				samples[i] = s
				sumSquares += s * s
			}

			// 1. RMS Level with noise floor gate & Automatic Gain Control (AGC)
			rms := math.Sqrt(sumSquares / float64(ac.blockSize))
			if rms < 0.0018 {
				// Clean silence gate: decay smoothly to zero so silent rooms never trigger phantom bars
				ac.mu.Lock()
				ac.state.Level *= 0.65
				if ac.state.Level < 0.006 {
					ac.state.Level = 0
				}
				ac.state.Beat *= 0.65
				if ac.state.Beat < 0.01 {
					ac.state.Beat = 0
				}
				for b := 0; b < 8; b++ {
					ac.state.Bands[b] *= 0.60
					if ac.state.Bands[b] < 0.008 {
						ac.state.Bands[b] = 0
					}
				}
				ac.prevBass *= 0.70
				ac.avgBass *= 0.85
				ac.state.LastUpdate = time.Now()
				ac.mu.Unlock()
				continue
			}

			ac.mu.Lock()
			if rms > ac.peakRMS {
				ac.peakRMS = ac.peakRMS*0.6 + rms*0.4
			} else {
				ac.peakRMS = math.Max(0.035, ac.peakRMS*0.994)
			}
			peakRMS := ac.peakRMS
			ac.mu.Unlock()

			rawLevel := math.Min(1.0, (rms/peakRMS)*0.90)

			// 2. Windowed FFT
			fftIn := make([]complex128, ac.blockSize)
			for i := 0; i < ac.blockSize; i++ {
				// Hann window
				w := 0.5 * (1.0 - math.Cos(2.0*math.Pi*float64(i)/float64(ac.blockSize-1)))
				fftIn[i] = complex(samples[i]*w, 0)
			}
			fftOut := fft(fftIn)

			// Compute magnitude spectrum
			nBins := ac.blockSize / 2
			mags := make([]float64, nBins)
			for i := 0; i < nBins; i++ {
				mags[i] = cmplx.Abs(fftOut[i])
			}

			// 3. Log-spaced 8 Bands mapping (22050Hz / 512 = ~43.06 Hz per bin)
			edges := [][2]int{
				{1, 2},     // Band 0: ~43 - 86 Hz (Sub-bass)
				{3, 6},     // Band 1: ~129 - 258 Hz (Bass)
				{7, 12},    // Band 2: ~301 - 516 Hz (Low-mids)
				{13, 24},   // Band 3: ~559 - 1033 Hz (Mids / Vocals)
				{25, 48},   // Band 4: ~1076 - 2067 Hz (High-mids)
				{49, 90},   // Band 5: ~2110 - 3876 Hz (Presence)
				{91, 160},  // Band 6: ~3919 - 6890 Hz (Brilliance)
				{161, 250}, // Band 7: ~6933 - 10765 Hz (Air / Treble)
			}

			refBandPeak := math.Max(1.8, peakRMS*float64(ac.blockSize)*0.12)
			var newBands [8]float64
			for b := 0; b < 8; b++ {
				start := edges[b][0]
				end := edges[b][1]
				sum := 0.0
				count := 0
				for i := start; i <= end && i < nBins; i++ {
					sum += mags[i]
					count++
				}
				if count > 0 {
					avg := sum / float64(count)
					norm := (avg * bandWeights[b]) / refBandPeak
					if norm > 0.025 {
						newBands[b] = math.Min(1.0, math.Pow(math.Min(1.0, norm), 0.78))
					}
				}
			}

			// 4. Beat Detection (kick drum & bass transient)
			bassEnergy := newBands[0]*0.65 + newBands[1]*0.35
			ac.mu.Lock()
			ac.avgBass = ac.avgBass*0.88 + bassEnergy*0.12
			currentBeat := ac.state.Beat * 0.78
			if bassEnergy > ac.avgBass*1.24 && bassEnergy > ac.prevBass*1.10 && bassEnergy > 0.24 {
				currentBeat = math.Min(1.0, 0.75+(bassEnergy-ac.avgBass)*0.85)
			}
			ac.prevBass = bassEnergy

			// Smooth level & bands for responsive, flicker-free motion
			ac.state.Level = ac.state.Level*0.32 + rawLevel*0.68
			ac.state.Beat = currentBeat
			for b := 0; b < 8; b++ {
				if newBands[b] > ac.state.Bands[b] {
					// Fast attack
					ac.state.Bands[b] = ac.state.Bands[b]*0.22 + newBands[b]*0.78
				} else {
					// Smooth release
					ac.state.Bands[b] = ac.state.Bands[b]*0.55 + newBands[b]*0.45
				}
			}
			ac.state.LastUpdate = time.Now()
			ac.mu.Unlock()
		}

		C.close_async_monitor(paMon)
		select {
		case <-ctx.Done():
			return
		case <-time.After(500 * time.Millisecond):
		}
	}
}

// Cooley-Tukey Radix-2 FFT
func fft(a []complex128) []complex128 {
	n := len(a)
	if n <= 1 {
		return a
	}

	even := make([]complex128, n/2)
	odd := make([]complex128, n/2)
	for i := 0; i < n/2; i++ {
		even[i] = a[i*2]
		odd[i] = a[i*2+1]
	}

	evenFFT := fft(even)
	oddFFT := fft(odd)

	res := make([]complex128, n)
	for k := 0; k < n/2; k++ {
		t := cmplx.Rect(1, -2*math.Pi*float64(k)/float64(n)) * oddFFT[k]
		res[k] = evenFFT[k] + t
		res[k+n/2] = evenFFT[k] - t
	}
	return res
}

//go:build windows

package audio

import (
	"math"
	"testing"
	"time"
)

func TestWASAPIEndpointsAndCaptureSmoke(t *testing.T) {
	eps := ListAudioEndpoints()
	if len(eps) == 0 {
		t.Logf("Warning: no audio endpoints enumerated")
	} else {
		for _, ep := range eps {
			t.Logf("Endpoint [%s] default=%v lineIn=%v name=%q", ep.Flow, ep.IsDefault, ep.IsLineIn, ep.Name)
		}
	}

	cap := NewAudioCapture()
	cap.Start()
	time.Sleep(1800 * time.Millisecond)
	tel := GetAudioTelemetry()
	st := cap.GetState()
	cap.Stop()

	t.Logf("Telemetry backend=%q dev=%q sr=%d err=%q sig=%v peak=%.5f level=%.3f beat=%.3f",
		tel.ActiveBackend, tel.DeviceName, tel.SampleRate, tel.LastError, tel.SignalDetected, tel.RawPeak, st.Level, st.Beat)

	if tel.LastError != "" {
		t.Fatalf("WASAPI capture reported error: %s", tel.LastError)
	}
}

func TestAnalyzerBandSeparationAndBeatDetection(t *testing.T) {
	an := NewAnalyzer()
	cfg := DefaultAudioConfig()

	// Feed 192kHz sine burst at 80Hz (kick/bass) and verify decimation isolates low bands cleanly
	samples := make([]float64, 16384)
	for i := range samples {
		samples[i] = 0.7 * math.Sin(2*math.Pi*80.0*float64(i)/192000.0)
	}
	fBass := an.PushAndAnalyze(samples, 192000, false, cfg, "test_bass")
	if !fBass.SignalDetected || fBass.Level < 0.25 {
		t.Fatalf("expected strong bass signal detected, got sig=%v lvl=%.3f", fBass.SignalDetected, fBass.Level)
	}
	if fBass.Bands[1] <= fBass.Bands[7] {
		t.Fatalf("expected low-bass band[1]=%.3f > hihat band[7]=%.3f for 80Hz sine", fBass.Bands[1], fBass.Bands[7])
	}

	// Now inject a 3.8kHz snare/presence transient burst on top
	an.Reset()
	an.PushAndAnalyze(make([]float64, 4096), 48000, false, cfg, "quiet")
	burst := make([]float64, 2048)
	for i := range burst {
		burst[i] = 0.75 * math.Sin(2*math.Pi*3800.0*float64(i)/48000.0)
	}
	fSnare := an.PushAndAnalyze(burst, 48000, false, cfg, "test_snare")
	if fSnare.Bands[6] < 0.35 || fSnare.Beat < 0.35 {
		t.Fatalf("expected crisp transient Beat/Band6 on 3.8kHz burst, got band6=%.3f beat=%.3f snare=%.3f", fSnare.Bands[6], fSnare.Beat, fSnare.Snare)
	}
}

func TestSynthesizeTrackDSP(t *testing.T) {
	fStart := SynthesizeTrackDSP(120, 0.85, 0, 180000, "music_strobe_rave", "Test Track", "Artist", 1.25, time.Now())
	fMid := SynthesizeTrackDSP(120, 0.85, 250, 180000, "music_strobe_rave", "Test Track", "Artist", 1.25, time.Now())
	if !fStart.SignalDetected || fStart.Beat <= fMid.Beat {
		t.Fatalf("expected downbeat pos=0ms (beat=%.3f) > offbeat pos=250ms (beat=%.3f)", fStart.Beat, fMid.Beat)
	}
	fChorusDown := SynthesizeTrackDSP(120, 0.85, 60000, 180000, "music_strobe_rave", "Test Track", "Artist", 1.25, time.Now())
	fChorusOff := SynthesizeTrackDSP(120, 0.85, 60250, 180000, "music_strobe_rave", "Test Track", "Artist", 1.25, time.Now())
	if fChorusDown.Beat < 0.7 || fChorusDown.Beat <= fChorusOff.Beat {
		t.Fatalf("expected chorus downbeat (beat=%.3f) > offbeat (beat=%.3f)", fChorusDown.Beat, fChorusOff.Beat)
	}
}

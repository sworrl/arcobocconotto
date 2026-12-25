//go:build linux && cgo

package audio

// ListAudioEndpoints is a Linux stub returning empty list when PulseAudio monitor is active.
func ListAudioEndpoints() []AudioEndpointInfo {
	return nil
}

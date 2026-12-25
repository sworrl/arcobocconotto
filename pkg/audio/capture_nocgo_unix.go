//go:build !windows && !cgo

package audio

import (
	"sync"
	"time"
)

type AudioState struct {
	Level      float64    `json:"level"`
	Beat       float64    `json:"beat"`
	Bands      [8]float64 `json:"bands"`
	LastUpdate time.Time  `json:"last_update"`
}

type AudioCapture struct {
	mu      sync.Mutex
	running bool
	state   AudioState
}

func NewAudioCapture() *AudioCapture {
	return &AudioCapture{}
}

func HasActivePlaybackStream() bool {
	return false
}

func ListAudioEndpoints() []AudioEndpointInfo {
	return nil
}

func (ac *AudioCapture) Start() {
	ac.mu.Lock()
	ac.running = true
	ac.mu.Unlock()
}

func (ac *AudioCapture) Stop() {
	ac.mu.Lock()
	ac.running = false
	ac.state = AudioState{LastUpdate: time.Now()}
	ac.mu.Unlock()
}

func (ac *AudioCapture) GetState() AudioState {
	ac.mu.Lock()
	defer ac.mu.Unlock()
	return ac.state
}

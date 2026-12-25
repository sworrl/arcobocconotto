package effects

import (
	"os"
	"path/filepath"
	"testing"
)

func TestIsTransientEffect(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"game_generative", true},
		{"game_cyberpunk", true},
		{"controller_hud", true},
		{"notify_flash", true},
		{"off", true},
		{"", true},
		{"weather_metrics", false},
		{"music_spectrum", false},
		{"sunset_horizon", false},
	}
	for _, tc := range cases {
		if got := isTransientEffect(tc.name); got != tc.want {
			t.Fatalf("isTransientEffect(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestSaveStateNeverClobbersPreviousWithTransient(t *testing.T) {
	dir := t.TempDir()
	sp := filepath.Join(dir, "state.json")
	eng := NewEngine(nil)
	eng.SetStatePath(sp)

	eng.mu.Lock()
	eng.previousEffect = "cyberpunk_matrix"
	eng.currentEffect = "game_generative"
	eng.saveStateLocked()
	eng.mu.Unlock()

	data, err := os.ReadFile(sp)
	if err != nil {
		t.Fatalf("read state.json: %v", err)
	}
	if string(data) == "" || !containsString(string(data), "cyberpunk_matrix") {
		t.Fatalf("expected baseline cyberpunk_matrix preserved in state.json, got: %s", string(data))
	}
}

func containsString(hay, needle string) bool {
	return len(needle) > 0 && len(hay) >= len(needle) && (hay == needle || indexString(hay, needle) >= 0)
}

func indexString(s, sub string) int {
	for i := 0; i+len(sub) <= len(s); i++ {
		if s[i:i+len(sub)] == sub {
			return i
		}
	}
	return -1
}

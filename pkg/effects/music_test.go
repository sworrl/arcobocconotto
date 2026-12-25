package effects

import (
	"testing"
)

func TestAllMusicThemesRegistered(t *testing.T) {
	if len(MusicThemes) != 11 {
		t.Fatalf("expected 11 MusicThemes, got %d", len(MusicThemes))
	}
	for _, m := range MusicThemes {
		if _, ok := Get(m.ID); !ok {
			t.Fatalf("music theme %q is not registered in Effects engine", m.ID)
		}
	}
}

func TestGetMusicFullStatusAndConfigUpdate(t *testing.T) {
	st := GetMusicFullStatus()
	if len(st.MusicThemes) != 11 {
		t.Fatalf("expected 11 music themes in status, got %d", len(st.MusicThemes))
	}
	if st.Config.Sensitivity <= 0 {
		t.Fatalf("expected positive default Sensitivity, got %.3f", st.Config.Sensitivity)
	}
}

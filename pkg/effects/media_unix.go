//go:build !windows

package effects

import "context"

func startPlatformMediaWatcher(ctx context.Context, engine *Engine, onTrackChanged func(TrackMetadata)) {
	// Linux uses D-Bus MPRIS2 via Tray MusicManager (/api/music/track)
}

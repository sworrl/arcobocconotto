//go:build !windows

package redragon

import (
	"encoding/json"
	"os"
	"time"
)

func (ct *controllerTracker) runLoop() {
	ticker := time.NewTicker(500 * time.Millisecond)
	defer ticker.Stop()
	for now := range ticker.C {
		ct.mu.Lock()
		ct.reloadConfigLocked()
		st := ct.snapshotStatusLocked()
		ct.mu.Unlock()
		if data, err := json.Marshal(st); err == nil {
			_ = os.WriteFile(controllerLiveStateFilePath(), data, 0644)
		}
	}
}

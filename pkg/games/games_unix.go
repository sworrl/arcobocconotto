//go:build !windows

package games

func listAvailableDrives() []string {
	return nil
}

func (m *Manager) detectActiveGameProcessWindows() *detectedProc {
	return nil
}

func (m *Manager) detectForegroundWindowWindows() *detectedProc {
	return nil
}

func scanWindowsInstalledSoftware(installedExes map[string]string) []GameProfile {
	return nil
}

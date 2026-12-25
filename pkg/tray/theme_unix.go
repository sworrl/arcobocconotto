//go:build !windows

package tray

import "os/exec"

func initSystemTheme() {}

func syncSystemTheme(force bool) {}

func popupExistingTrayMenu() bool { return false }

func popupOwnTrayMenu() {}

func ensureDaemonRunning() {}

func waitForSystemTrayReady() {}

func reassertSystemTrayIcon() {}

func respawnSelfTray() {}

func openURLOrFile(target string) {
	_ = exec.Command("xdg-open", target).Start()
}

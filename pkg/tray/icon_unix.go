//go:build !windows

package tray

import _ "embed"

//go:embed icon.png
var TrayIcon []byte

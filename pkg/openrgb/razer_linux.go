//go:build !windows

package openrgb

type DirectRazerMouse struct{}

func NewDirectRazerMouse() *DirectRazerMouse {
	return &DirectRazerMouse{}
}

func (m *DirectRazerMouse) IsConnected() bool {
	return false
}

func (m *DirectRazerMouse) UpdateLEDs(colors []Color, force bool) bool {
	return false
}

func (m *DirectRazerMouse) Close() error {
	return nil
}

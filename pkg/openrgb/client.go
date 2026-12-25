package openrgb

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"sync"
	"time"
)

const (
	Magic = "ORGB"

	PacketIDRequestControllerCount = 0
	PacketIDRequestControllerData  = 1
	PacketIDSetClientName          = 50
	PacketIDUpdateLEDs             = 1050
	PacketIDUpdateZoneLEDs         = 1051
	PacketIDUpdateSingleLED        = 1052
	PacketIDSetCustomMode          = 1100
	PacketIDUpdateMode             = 1101
)

type Color struct {
	R uint8
	G uint8
	B uint8
}

type Client struct {
	mu           sync.Mutex
	addr         string
	clientName   string
	conn         net.Conn
	lastDialFail time.Time
	onConnect    func(c *Client) error
}

func NewClient(addr string, clientName string) *Client {
	return &Client{
		addr:       addr,
		clientName: clientName,
	}
}

func (c *Client) SetOnConnect(fn func(c *Client) error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.onConnect = fn
}

func (c *Client) Connect() error {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.connectLocked()
}

func (c *Client) connectLocked() error {
	if c.conn != nil {
		_ = c.conn.Close()
		c.conn = nil
	}

	if !c.lastDialFail.IsZero() && time.Since(c.lastDialFail) < 5*time.Second {
		return fmt.Errorf("openrgb connect to %s skipped (backoff)", c.addr)
	}

	conn, err := net.DialTimeout("tcp", c.addr, 300*time.Millisecond)
	if err != nil {
		c.lastDialFail = time.Now()
		return fmt.Errorf("openrgb connect to %s failed: %w", c.addr, err)
	}
	c.lastDialFail = time.Time{}
	c.conn = conn

	// Send client name packet
	nameBytes := append([]byte(c.clientName), 0)
	hdr := make([]byte, 16)
	copy(hdr[0:4], Magic)
	binary.LittleEndian.PutUint32(hdr[4:8], 0)                         // dev_id
	binary.LittleEndian.PutUint32(hdr[8:12], PacketIDSetClientName)   // pkt_id
	binary.LittleEndian.PutUint32(hdr[12:16], uint32(len(nameBytes))) // pkt_size

	_ = c.conn.SetWriteDeadline(time.Now().Add(500 * time.Millisecond))
	if _, err := conn.Write(append(hdr, nameBytes...)); err != nil {
		_ = conn.Close()
		c.conn = nil
		return fmt.Errorf("failed to send client name to %s: %w", c.addr, err)
	}

	if c.onConnect != nil {
		_ = c.onConnect(c)
	}

	return nil
}

func (c *Client) ensureConnectedLocked() error {
	if c.conn == nil {
		return c.connectLocked()
	}
	return nil
}

func (c *Client) sendPacketDirectLocked(buf []byte) error {
	if c.conn == nil {
		return fmt.Errorf("not connected")
	}
	_ = c.conn.SetWriteDeadline(time.Now().Add(500 * time.Millisecond))
	_, err := c.conn.Write(buf)
	return err
}

func (c *Client) writePacketLocked(buf []byte) error {
	if err := c.ensureConnectedLocked(); err != nil {
		return err
	}

	_ = c.conn.SetWriteDeadline(time.Now().Add(500 * time.Millisecond))
	_, err := c.conn.Write(buf)
	if err != nil {
		if c.conn != nil {
			_ = c.conn.Close()
			c.conn = nil
		}
		if reconnErr := c.connectLocked(); reconnErr == nil {
			_ = c.conn.SetWriteDeadline(time.Now().Add(500 * time.Millisecond))
			_, err = c.conn.Write(buf)
			if err != nil {
				_ = c.conn.Close()
				c.conn = nil
			}
		}
	}
	return err
}

func (c *Client) SetCustomModeDirect(deviceID uint32) error {
	hdr := make([]byte, 16)
	copy(hdr[0:4], Magic)
	binary.LittleEndian.PutUint32(hdr[4:8], deviceID)
	binary.LittleEndian.PutUint32(hdr[8:12], PacketIDSetCustomMode)
	binary.LittleEndian.PutUint32(hdr[12:16], 0)
	return c.sendPacketDirectLocked(hdr)
}

// ApplyDirectModeDirect switches a device to its "Direct" mode via UpdateMode.
// Unlike SetCustomMode, which only changes the server's cached active_mode,
// UpdateMode makes the server push the mode to hardware — ENE SMBus devices
// (DRAM, Aura GPU) otherwise stay in their firmware effect and ignore colors.
func (c *Client) ApplyDirectModeDirect(deviceID uint32) error {
	if c.conn == nil {
		return fmt.Errorf("not connected")
	}

	req := make([]byte, 16)
	copy(req[0:4], Magic)
	binary.LittleEndian.PutUint32(req[4:8], deviceID)
	binary.LittleEndian.PutUint32(req[8:12], PacketIDRequestControllerData)
	if err := c.sendPacketDirectLocked(req); err != nil {
		return err
	}

	data, err := c.readResponseLocked(deviceID, PacketIDRequestControllerData)
	if err != nil {
		return err
	}

	// Protocol v0 controller data: data_size, type, 5 strings, num_modes, active_mode, modes...
	off := 8
	readU16 := func() (int, error) {
		if off+2 > len(data) {
			return 0, fmt.Errorf("controller data truncated")
		}
		v := int(binary.LittleEndian.Uint16(data[off : off+2]))
		off += 2
		return v, nil
	}
	for i := 0; i < 5; i++ {
		l, err := readU16()
		if err != nil {
			return err
		}
		off += l
	}
	numModes, err := readU16()
	if err != nil {
		return err
	}
	off += 4 // active_mode

	for idx := 0; idx < numModes; idx++ {
		start := off
		nameLen, err := readU16()
		if err != nil {
			return err
		}
		if off+nameLen > len(data) {
			return fmt.Errorf("controller data truncated")
		}
		name := string(bytes.TrimRight(data[off:off+nameLen], "\x00"))
		off += nameLen + 9*4 // value, flags, speed_min/max, colors_min/max, speed, direction, color_mode
		numColors, err := readU16()
		if err != nil {
			return err
		}
		off += numColors * 4
		if off > len(data) {
			return fmt.Errorf("controller data truncated")
		}
		if name != "Direct" {
			continue
		}

		// UpdateMode payload: data_size, mode_idx, mode description (same layout as above)
		modeBytes := data[start:off]
		payloadSize := 4 + 4 + len(modeBytes)
		buf := make([]byte, 16+payloadSize)
		copy(buf[0:4], Magic)
		binary.LittleEndian.PutUint32(buf[4:8], deviceID)
		binary.LittleEndian.PutUint32(buf[8:12], PacketIDUpdateMode)
		binary.LittleEndian.PutUint32(buf[12:16], uint32(payloadSize))
		binary.LittleEndian.PutUint32(buf[16:20], uint32(payloadSize))
		binary.LittleEndian.PutUint32(buf[20:24], uint32(idx))
		copy(buf[24:], modeBytes)
		return c.sendPacketDirectLocked(buf)
	}
	return fmt.Errorf("device %d has no Direct mode", deviceID)
}

// ControllerCountDirect returns how many devices the server exposes.
func (c *Client) ControllerCountDirect() (uint32, error) {
	if c.conn == nil {
		return 0, fmt.Errorf("not connected")
	}
	req := make([]byte, 16)
	copy(req[0:4], Magic)
	binary.LittleEndian.PutUint32(req[8:12], PacketIDRequestControllerCount)
	if err := c.sendPacketDirectLocked(req); err != nil {
		return 0, err
	}
	data, err := c.readResponseLocked(0, PacketIDRequestControllerCount)
	if err != nil {
		return 0, err
	}
	if len(data) < 4 {
		return 0, fmt.Errorf("controller count truncated")
	}
	return binary.LittleEndian.Uint32(data[0:4]), nil
}

// readResponseLocked reads packets until one matches deviceID/pktID, skipping
// unsolicited server notifications (e.g. device list updated).
func (c *Client) readResponseLocked(deviceID, pktID uint32) ([]byte, error) {
	_ = c.conn.SetReadDeadline(time.Now().Add(2 * time.Second))
	defer c.conn.SetReadDeadline(time.Time{})

	hdr := make([]byte, 16)
	for {
		if _, err := io.ReadFull(c.conn, hdr); err != nil {
			return nil, err
		}
		if string(hdr[0:4]) != Magic {
			return nil, fmt.Errorf("bad magic from %s", c.addr)
		}
		size := binary.LittleEndian.Uint32(hdr[12:16])
		body := make([]byte, size)
		if _, err := io.ReadFull(c.conn, body); err != nil {
			return nil, err
		}
		if binary.LittleEndian.Uint32(hdr[4:8]) == deviceID && binary.LittleEndian.Uint32(hdr[8:12]) == pktID {
			return body, nil
		}
	}
}

func (c *Client) ResizeZoneDirect(deviceID uint32, zoneID uint32, newSize uint32) error {
	buf := make([]byte, 16+8)
	copy(buf[0:4], Magic)
	binary.LittleEndian.PutUint32(buf[4:8], deviceID)
	binary.LittleEndian.PutUint32(buf[8:12], 1000) // NET_PACKET_ID_RGBCONTROLLER_RESIZEZONE
	binary.LittleEndian.PutUint32(buf[12:16], 8)
	binary.LittleEndian.PutUint32(buf[16:20], zoneID)
	binary.LittleEndian.PutUint32(buf[20:24], newSize)
	return c.sendPacketDirectLocked(buf)
}

// UpdateLEDs sets all LEDs for a specific device in one shot
func (c *Client) UpdateLEDs(deviceID uint32, colors []Color) error {
	c.mu.Lock()
	defer c.mu.Unlock()

	numColors := len(colors)
	// Payload: uint32 total_size (4 + 2 + numColors*4), uint16 num_colors, [numColors * 4 bytes RGB0]
	payloadSize := 4 + 2 + numColors*4
	totalPacketSize := 16 + payloadSize
	buf := make([]byte, totalPacketSize)

	// Header (16 bytes)
	copy(buf[0:4], Magic)
	binary.LittleEndian.PutUint32(buf[4:8], deviceID)
	binary.LittleEndian.PutUint32(buf[8:12], PacketIDUpdateLEDs)
	binary.LittleEndian.PutUint32(buf[12:16], uint32(payloadSize))

	// Payload data_size
	binary.LittleEndian.PutUint32(buf[16:20], uint32(payloadSize))
	// Payload num_colors
	binary.LittleEndian.PutUint16(buf[20:22], uint16(numColors))

	// Color array
	offset := 22
	for _, col := range colors {
		buf[offset] = col.R
		buf[offset+1] = col.G
		buf[offset+2] = col.B
		buf[offset+3] = 0 // padding
		offset += 4
	}

	return c.writePacketLocked(buf)
}

// SetCustomMode sets the device to custom mode (Direct)
func (c *Client) SetCustomMode(deviceID uint32) error {
	c.mu.Lock()
	defer c.mu.Unlock()

	hdr := make([]byte, 16)
	copy(hdr[0:4], Magic)
	binary.LittleEndian.PutUint32(hdr[4:8], deviceID)
	binary.LittleEndian.PutUint32(hdr[8:12], PacketIDSetCustomMode)
	binary.LittleEndian.PutUint32(hdr[12:16], 0)

	return c.writePacketLocked(hdr)
}

// ResizeZone resizes an addressable RGB zone on the device
func (c *Client) ResizeZone(deviceID uint32, zoneID uint32, newSize uint32) error {
	c.mu.Lock()
	defer c.mu.Unlock()

	buf := make([]byte, 16+8)
	copy(buf[0:4], Magic)
	binary.LittleEndian.PutUint32(buf[4:8], deviceID)
	binary.LittleEndian.PutUint32(buf[8:12], 1000) // NET_PACKET_ID_RGBCONTROLLER_RESIZEZONE
	binary.LittleEndian.PutUint32(buf[12:16], 8)
	binary.LittleEndian.PutUint32(buf[16:20], zoneID)
	binary.LittleEndian.PutUint32(buf[20:24], newSize)

	return c.writePacketLocked(buf)
}

// UpdateZoneLEDs updates colors for a specific zone
func (c *Client) UpdateZoneLEDs(deviceID uint32, zoneID uint32, colors []Color) error {
	c.mu.Lock()
	defer c.mu.Unlock()

	numColors := len(colors)
	payloadSize := 4 + 4 + 2 + numColors*4
	totalPacketSize := 16 + payloadSize
	buf := make([]byte, totalPacketSize)

	// Header (16 bytes)
	copy(buf[0:4], Magic)
	binary.LittleEndian.PutUint32(buf[4:8], deviceID)
	binary.LittleEndian.PutUint32(buf[8:12], PacketIDUpdateZoneLEDs)
	binary.LittleEndian.PutUint32(buf[12:16], uint32(payloadSize))

	// Payload data_size
	binary.LittleEndian.PutUint32(buf[16:20], uint32(payloadSize))
	// Zone index
	binary.LittleEndian.PutUint32(buf[20:24], zoneID)
	// Num colors
	binary.LittleEndian.PutUint16(buf[24:26], uint16(numColors))

	// Color array
	offset := 26
	for _, col := range colors {
		buf[offset] = col.R
		buf[offset+1] = col.G
		buf[offset+2] = col.B
		buf[offset+3] = 0
		offset += 4
	}

	return c.writePacketLocked(buf)
}

func (c *Client) Close() error {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.conn != nil {
		err := c.conn.Close()
		c.conn = nil
		return err
	}
	return nil
}

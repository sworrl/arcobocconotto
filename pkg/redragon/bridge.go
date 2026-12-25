package redragon

import (
	"fmt"
	"io"
	"log"
	"net"
	"os"
	"path/filepath"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
)

const (
	DefaultBridgePort = 7744
)

// SudoScaleSocketPath returns the standard SudoScale Unix socket path.
func SudoScaleSocketPath() string {
	dir := os.Getenv("XDG_RUNTIME_DIR")
	if dir == "" {
		uid := os.Getuid()
		dir = fmt.Sprintf("/run/user/%d", uid)
		if _, err := os.Stat(dir); err != nil {
			dir = "/tmp"
		}
	}
	return filepath.Join(dir, "sudoscale", "led.sock")
}

type BridgeServer struct {
	mu          sync.Mutex
	dev         *Device
	tcpLn       net.Listener
	unixLn      net.Listener
	unixPath    string
	closed      bool
	lastFrame   time.Time
	activeConns int
	frameCh     chan []openrgb.Color
}

func StartBridgeServer(tcpAddr string) (*BridgeServer, error) {
	srv := &BridgeServer{
		unixPath: SudoScaleSocketPath(),
		frameCh:  make(chan []openrgb.Color, 1),
	}

	// 1. Bind TCP first so a second instance (e.g. rgb-tray when redragon-bridge is running)
	// fails fast before opening /dev/hidraw* or hijacking the Unix socket.
	if tcpAddr != "" {
		tcpLn, err := net.Listen("tcp", tcpAddr)
		if err != nil {
			return nil, fmt.Errorf("listen tcp %s: %w", tcpAddr, err)
		}
		srv.tcpLn = tcpLn
	}

	// 2. Try finding keyboard device now that we exclusively own the bridge port
	if dev, err := FindDevice(); err == nil {
		srv.dev = dev
		log.Printf("[redragon] Bound to keyboard controller on %s", dev.path)
	} else {
		log.Printf("[redragon] Keyboard controller not detected at start (%v), will poll", err)
	}

	// Start background hardware worker to consume latest frames
	go srv.hardwareWorker()

	// Start background latchable button (Caps Lock / Num Lock / Scroll Lock) status poller
	go srv.latchLoop()

	// Start background device watchdog to reconnect if unplugged
	go srv.watchdogLoop()

	if srv.tcpLn != nil {
		go srv.acceptLoop(srv.tcpLn, "tcp")
		log.Printf("[redragon] TCP bridge listening on %s", tcpAddr)
	}

	// 3. Listen on Unix socket for SudoScale compatibility
	if srv.unixPath != "" {
		_ = os.MkdirAll(filepath.Dir(srv.unixPath), 0755)
		_ = os.Remove(srv.unixPath)
		unixLn, err := net.Listen("unix", srv.unixPath)
		if err == nil {
			_ = os.Chmod(srv.unixPath, 0666)
			srv.unixLn = unixLn
			go srv.acceptLoop(unixLn, "unix")
			log.Printf("[redragon] SudoScale Unix socket listening on %s", srv.unixPath)
		}
	}

	return srv, nil
}

func (s *BridgeServer) latchLoop() {
	ticker := time.NewTicker(25 * time.Millisecond)
	defer ticker.Stop()

	for range ticker.C {
		s.mu.Lock()
		dev := s.dev
		closed := s.closed
		s.mu.Unlock()

		if closed {
			return
		}
		if dev != nil {
			_ = dev.SyncLatchLEDs(false)
		}
	}
}

func (s *BridgeServer) hardwareWorker() {
	for frame := range s.frameCh {
		s.mu.Lock()
		dev := s.dev
		closed := s.closed
		s.mu.Unlock()

		if closed {
			return
		}

		if dev != nil {
			if err := dev.SetAllLEDs(frame); err != nil {
				s.mu.Lock()
				if s.dev == dev {
					_ = dev.Close()
					s.dev = nil
					log.Printf("[redragon] Device write error, unbinding: %v", err)
				}
				s.mu.Unlock()
			}
		}
	}
}

func (s *BridgeServer) watchdogLoop() {
	ticker := time.NewTicker(2 * time.Second)
	defer ticker.Stop()

	for range ticker.C {
		s.mu.Lock()
		closed := s.closed
		hasDev := s.dev != nil
		s.mu.Unlock()

		if closed {
			return
		}

		if !hasDev {
			if dev, err := FindDevice(); err == nil {
				s.mu.Lock()
				s.dev = dev
				s.mu.Unlock()
				log.Printf("[redragon] Reconnected to K762 PRO on %s", dev.path)
			}
		}
	}
}

func (s *BridgeServer) acceptLoop(ln net.Listener, proto string) {
	for {
		conn, err := ln.Accept()
		if err != nil {
			s.mu.Lock()
			closed := s.closed
			s.mu.Unlock()
			if closed {
				return
			}
			continue
		}
		go s.handleConnection(conn)
	}
}

func (s *BridgeServer) handleConnection(conn net.Conn) {
	defer conn.Close()

	s.mu.Lock()
	s.activeConns++
	s.mu.Unlock()

	defer func() {
		s.mu.Lock()
		s.activeConns--
		s.mu.Unlock()
	}()

	buf := make([]byte, LEDPayloadLen)

	for {
		_, err := io.ReadFull(conn, buf)
		if err != nil {
			return
		}

		colors := make([]openrgb.Color, NumLEDs)
		for i := 0; i < NumLEDs; i++ {
			colors[i] = openrgb.Color{
				R: buf[i*3+0],
				G: buf[i*3+1],
				B: buf[i*3+2],
			}
		}

		// Non-blocking latest-frame dispatch: never block socket reader
		select {
		case s.frameCh <- colors:
		default:
			// Replace buffer with newest frame immediately
			select {
			case <-s.frameCh:
			default:
			}
			s.frameCh <- colors
		}
	}
}

func (s *BridgeServer) Close() error {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.closed = true
	if s.frameCh != nil {
		close(s.frameCh)
		s.frameCh = nil
	}
	if s.tcpLn != nil {
		_ = s.tcpLn.Close()
	}
	if s.unixLn != nil {
		_ = s.unixLn.Close()
		_ = os.Remove(s.unixPath)
	}
	if s.dev != nil {
		_ = s.dev.Close()
		s.dev = nil
	}
	return nil
}

// Client connects to the Redragon BridgeServer and streams frames.
type Client struct {
	addr string
	conn net.Conn
	mu   sync.Mutex
}

func NewClient(addr string) *Client {
	return &Client{addr: addr}
}

func (c *Client) Connect() error {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.conn != nil {
		return nil
	}
	conn, err := net.DialTimeout("tcp", c.addr, 2*time.Second)
	if err != nil {
		return err
	}
	c.conn = conn
	return nil
}

func (c *Client) SendFrame(colors []openrgb.Color) error {
	c.mu.Lock()
	defer c.mu.Unlock()

	if c.conn == nil {
		conn, err := net.DialTimeout("tcp", c.addr, 500*time.Millisecond)
		if err != nil {
			return err
		}
		c.conn = conn
	}

	buf := make([]byte, LEDPayloadLen)
	n := len(colors)
	for i := 0; i < NumLEDs; i++ {
		if i < n {
			col := colors[i]
			buf[i*3+0] = col.R
			buf[i*3+1] = col.G
			buf[i*3+2] = col.B
		}
	}

	c.conn.SetWriteDeadline(time.Now().Add(100 * time.Millisecond))
	_, err := c.conn.Write(buf)
	if err != nil {
		_ = c.conn.Close()
		c.conn = nil
		return err
	}
	return nil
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

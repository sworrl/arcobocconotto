package server

import (
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/pairing"
	"arcobocconotto/pkg/weather"
	"github.com/gorilla/websocket"
)

var upgrader = websocket.Upgrader{
	ReadBufferSize:  4096,
	WriteBufferSize: 4096,
	CheckOrigin: func(r *http.Request) bool {
		// Allow local LAN, mobile app, and reverse proxy origins
		return true
	},
}

type WSMessage struct {
	Type    string          `json:"type"`
	ID      string          `json:"id,omitempty"`
	ReplyTo string          `json:"reply_to,omitempty"`
	Payload json.RawMessage `json:"payload,omitempty"`
}

type WSClient struct {
	hub         *WSHub
	conn        *websocket.Conn
	send        chan []byte
	device      *pairing.PairedDevice
	remoteIP    string
	connectedAt time.Time
	mu          sync.Mutex
	closed      bool
}

type WSHub struct {
	mu         sync.RWMutex
	clients    map[*WSClient]bool
	broadcast  chan []byte
	register   chan *WSClient
	unregister chan *WSClient
	server     *Server
}

func NewWSHub(s *Server) *WSHub {
	h := &WSHub{
		clients:    make(map[*WSClient]bool),
		broadcast:  make(chan []byte, 128),
		register:   make(chan *WSClient, 16),
		unregister: make(chan *WSClient, 16),
		server:     s,
	}
	go h.run()
	go h.audioBroadcastLoop()
	return h
}

func (h *WSHub) run() {
	for {
		select {
		case client := <-h.register:
			h.mu.Lock()
			h.clients[client] = true
			h.mu.Unlock()
			log.Printf("[ws] Paired client connected: %s (%s, IP=%s)", client.device.Name, client.device.ID, client.remoteIP)
			h.sendWelcome(client)

		case client := <-h.unregister:
			h.mu.Lock()
			if _, ok := h.clients[client]; ok {
				delete(h.clients, client)
				close(client.send)
			}
			h.mu.Unlock()
			log.Printf("[ws] Client disconnected: %s (%s)", client.device.Name, client.device.ID)

		case msg := <-h.broadcast:
			h.mu.RLock()
			for client := range h.clients {
				select {
				case client.send <- msg:
				default:
					// Drop slow client frame
				}
			}
			h.mu.RUnlock()
		}
	}
}

func (h *WSHub) sendWelcome(client *WSClient) {
	status := h.server.engine.Status()
	zones := h.server.engine.GetDynamicZones()
	payload, _ := json.Marshal(map[string]interface{}{
		"server_name":    "arcobocconotto",
		"server_version": "2.1.0",
		"current_effect": status,
		"zones":          zones,
		"device_id":      client.device.ID,
		"device_name":    client.device.Name,
		"timestamp":      time.Now().Unix(),
	})

	msg, _ := json.Marshal(WSMessage{
		Type:    "welcome",
		Payload: payload,
	})

	client.send <- msg
}

func (h *WSHub) audioBroadcastLoop() {
	ticker := time.NewTicker(33 * time.Millisecond) // ~30 FPS spectrum stream
	defer ticker.Stop()

	for range ticker.C {
		h.mu.RLock()
		numClients := len(h.clients)
		h.mu.RUnlock()

		if numClients == 0 {
			continue
		}

		audioState := h.server.engine.GetAudioState()
		// Only stream audio spectrum if audio is active or recent
		if time.Since(audioState.LastUpdate) < 500*time.Millisecond || audioState.Level > 0.05 {
			payload, _ := json.Marshal(map[string]interface{}{
				"level": audioState.Level,
				"beat":  audioState.Beat,
				"bands": audioState.Bands,
			})
			msg, _ := json.Marshal(WSMessage{
				Type:    "audio_spectrum",
				Payload: payload,
			})
			h.BroadcastRaw(msg)
		}
	}
}

func (h *WSHub) BroadcastRaw(data []byte) {
	select {
	case h.broadcast <- data:
	default:
	}
}

func (h *WSHub) BroadcastStatus(effectName string) {
	payload, _ := json.Marshal(map[string]string{
		"current_effect": effectName,
	})
	msg, _ := json.Marshal(WSMessage{
		Type:    "status_change",
		Payload: payload,
	})
	h.BroadcastRaw(msg)
}

func (h *WSHub) BroadcastNotification(color, style string, zones []string, durationMs int) {
	payload, _ := json.Marshal(map[string]interface{}{
		"color":       color,
		"style":       style,
		"zones":       zones,
		"duration_ms": durationMs,
	})
	msg, _ := json.Marshal(WSMessage{
		Type:    "notification_flash",
		Payload: payload,
	})
	h.BroadcastRaw(msg)
}

func (h *WSHub) BroadcastTrackChanged(meta effects.TrackMetadata) {
	payload, _ := json.Marshal(meta)
	msg, _ := json.Marshal(WSMessage{
		Type:    "track_changed",
		Payload: payload,
	})
	h.BroadcastRaw(msg)
}

func (h *WSHub) BroadcastWeatherUpdate(data weather.WeatherData) {
	payload, _ := json.Marshal(data)
	msg, _ := json.Marshal(WSMessage{
		Type:    "weather_update",
		Payload: payload,
	})
	h.BroadcastRaw(msg)
}

func (h *WSHub) BroadcastWeatherAlert(alert weather.WeatherAlert) {
	payload, _ := json.Marshal(alert)
	msg, _ := json.Marshal(WSMessage{
		Type:    "weather_alert",
		Payload: payload,
	})
	h.BroadcastRaw(msg)
}

func (h *WSHub) HandleWebSocket(w http.ResponseWriter, r *http.Request) {
	// Authenticate WebSocket connection
	// 1. Check Bearer token query parameter: /ws?token=...
	token := r.URL.Query().Get("token")
	if token == "" {
		// 2. Check Authorization header: Bearer <token>
		authHeader := r.Header.Get("Authorization")
		if strings.HasPrefix(authHeader, "Bearer ") {
			token = strings.TrimPrefix(authHeader, "Bearer ")
		}
	}

	ip := r.RemoteAddr
	if fwd := r.Header.Get("X-Forwarded-For"); fwd != "" {
		ip = strings.Split(fwd, ",")[0]
	}

	var dev *pairing.PairedDevice
	if token != "" && h.server.pairing != nil {
		if d, ok := h.server.pairing.ValidateAuthToken(token, ip); ok {
			dev = d
		}
	}

	// 3. Fallback: check session cookie for Web UI terminal
	if dev == nil {
		if cookie, err := r.Cookie("rgb_session"); err == nil && cookie != nil {
			if h.server.auth.VerifySessionToken(cookie.Value) {
				dev = &pairing.PairedDevice{
					ID:       "web_dashboard",
					Name:     "Web Dashboard",
					Platform: "Browser",
				}
			}
		}
	}

	if dev == nil {
		http.Error(w, `{"error":"unauthorized: invalid or missing device token"}`, http.StatusUnauthorized)
		return
	}

	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		log.Printf("[ws] Upgrade error: %v", err)
		return
	}

	client := &WSClient{
		hub:         h,
		conn:        conn,
		send:        make(chan []byte, 128),
		device:      dev,
		remoteIP:    ip,
		connectedAt: time.Now(),
	}

	h.register <- client

	go client.writePump()
	go client.readPump()
}

func (c *WSClient) readPump() {
	defer func() {
		c.hub.unregister <- c
		c.conn.Close()
	}()

	c.conn.SetReadLimit(32768)
	c.conn.SetReadDeadline(time.Now().Add(60 * time.Second))
	c.conn.SetPongHandler(func(string) error {
		c.conn.SetReadDeadline(time.Now().Add(60 * time.Second))
		return nil
	})

	for {
		_, message, err := c.conn.ReadMessage()
		if err != nil {
			break
		}

		var req WSMessage
		if err := json.Unmarshal(message, &req); err != nil {
			c.sendError(req.ID, "malformed JSON message")
			continue
		}

		c.handleIncomingMessage(req)
	}
}

func (c *WSClient) writePump() {
	ticker := time.NewTicker(25 * time.Second)
	defer func() {
		ticker.Stop()
		c.conn.Close()
	}()

	for {
		select {
		case message, ok := <-c.send:
			c.conn.SetWriteDeadline(time.Now().Add(5 * time.Second))
			if !ok {
				_ = c.conn.WriteMessage(websocket.CloseMessage, []byte{})
				return
			}

			w, err := c.conn.NextWriter(websocket.TextMessage)
			if err != nil {
				return
			}
			_, _ = w.Write(message)

			// Drain queued messages into the same frame
			n := len(c.send)
			for i := 0; i < n; i++ {
				_, _ = w.Write([]byte{'\n'})
				_, _ = w.Write(<-c.send)
			}

			if err := w.Close(); err != nil {
				return
			}

		case <-ticker.C:
			c.conn.SetWriteDeadline(time.Now().Add(5 * time.Second))
			if err := c.conn.WriteMessage(websocket.PingMessage, nil); err != nil {
				return
			}
		}
	}
}

func (c *WSClient) handleIncomingMessage(req WSMessage) {
	eng := c.hub.server.engine

	switch req.Type {
	case "ping":
		c.sendReply(req.ID, "pong", map[string]interface{}{
			"timestamp": time.Now().Unix(),
		})

	case "get_status":
		status := eng.Status()
		c.sendReply(req.ID, "status", map[string]interface{}{
			"current_effect": status,
			"timestamp":      time.Now().Unix(),
		})

	case "set_effect":
		var p struct {
			Name string   `json:"name"`
			Args []string `json:"args"`
		}
		if err := json.Unmarshal(req.Payload, &p); err != nil || p.Name == "" {
			c.sendError(req.ID, "missing or invalid effect 'name'")
			return
		}

		if err := eng.Start(p.Name, p.Args); err != nil {
			c.sendError(req.ID, fmt.Sprintf("start effect error: %v", err))
			return
		}

		c.sendReply(req.ID, "ack", map[string]interface{}{
			"started": p.Name,
		})
		c.hub.BroadcastStatus(p.Name)

	case "set_color":
		var p struct {
			Color string `json:"color"` // hex or color name
			R     int    `json:"r"`
			G     int    `json:"g"`
			B     int    `json:"b"`
		}
		_ = json.Unmarshal(req.Payload, &p)

		var targetCol openrgb.Color
		if p.Color != "" {
			targetCol = effects.HexToColor(p.Color, openrgb.Color{R: 255, G: 255, B: 255})
		} else {
			targetCol = openrgb.Color{R: uint8(p.R), G: uint8(p.G), B: uint8(p.B)}
		}

		_ = eng.Start("solid", []string{effects.ColorToHex(targetCol)})
		c.sendReply(req.ID, "ack", map[string]interface{}{
			"color": effects.ColorToHex(targetCol),
		})
		c.hub.BroadcastStatus("solid")

	case "notify":
		var p struct {
			Color      string   `json:"color"`
			Style      string   `json:"style"`
			Zones      []string `json:"zones"`
			DurationMs int      `json:"duration_ms"`
		}
		_ = json.Unmarshal(req.Payload, &p)
		if p.Color == "" {
			p.Color = "00F0FF"
		}
		if p.Style == "" {
			p.Style = "triple_flash"
		}
		if p.DurationMs == 0 {
			p.DurationMs = 1800
		}

		if err := eng.TriggerNotification(p.Color, p.Style, p.Zones, p.DurationMs); err != nil {
			c.sendError(req.ID, fmt.Sprintf("notify error: %v", err))
			return
		}

		c.sendReply(req.ID, "ack", map[string]interface{}{
			"notified": true,
			"color":    p.Color,
			"style":    p.Style,
		})
		c.hub.BroadcastNotification(p.Color, p.Style, p.Zones, p.DurationMs)

	case "blackout", "stop":
		_ = eng.Stop()
		c.sendReply(req.ID, "ack", map[string]interface{}{
			"stopped":         true,
			"current_effect":  "off",
			"previous_effect": eng.PreviousEffect(),
		})
		c.hub.BroadcastStatus("off")

	case "resume", "on", "exit_blackout":
		restoreAreasOnWake()
		eff, _, err := eng.Resume()
		if err != nil {
			c.sendError(req.ID, fmt.Sprintf("resume error: %v", err))
			return
		}
		c.sendReply(req.ID, "ack", map[string]interface{}{
			"resumed":        true,
			"current_effect": eff,
		})
		c.hub.BroadcastStatus(eff)

	case "toggle_blackout", "toggle":
		isBlackout, eff, err := eng.ToggleBlackout()
		if err != nil {
			c.sendError(req.ID, fmt.Sprintf("toggle error: %v", err))
			return
		}
		if !isBlackout {
			restoreAreasOnWake()
		}
		c.sendReply(req.ID, "ack", map[string]interface{}{
			"blackout":       isBlackout,
			"current_effect": eff,
		})
		c.hub.BroadcastStatus(eff)

	case "get_track_metadata":
		meta := eng.GetTrackMetadata()
		c.sendReply(req.ID, "track_metadata", meta)

	case "set_track_metadata":
		var meta effects.TrackMetadata
		if err := json.Unmarshal(req.Payload, &meta); err != nil {
			c.sendError(req.ID, "invalid track metadata JSON")
			return
		}
		eng.PushTrackMetadata(meta)
		stored := eng.GetTrackMetadata()
		c.sendReply(req.ID, "ack", map[string]interface{}{
			"updated":    true,
			"title":      stored.Title,
			"artist":     stored.Artist,
			"style_hint": stored.StyleHint,
			"palette":    stored.Palette,
		})
		c.hub.BroadcastTrackChanged(stored)

	case "set_album_palette":
		var p struct {
			Palette   []string `json:"palette"`
			ApplyMode string   `json:"apply_mode"` // "visualizer" or "ambient"
		}
		_ = json.Unmarshal(req.Payload, &p)
		if len(p.Palette) == 0 {
			c.sendError(req.ID, "empty palette array")
			return
		}

		meta := eng.GetTrackMetadata()
		meta.Palette = p.Palette
		eng.PushTrackMetadata(meta)

		if p.ApplyMode == "ambient" {
			_ = eng.Start("album_art_ambient", nil)
		}

		c.sendReply(req.ID, "ack", map[string]interface{}{
			"palette": p.Palette,
		})
		c.hub.BroadcastTrackChanged(meta)

	case "get_weather":
		if c.hub.server.weather != nil {
			data := c.hub.server.weather.GetData()
			c.sendReply(req.ID, "weather", data)
		} else {
			c.sendError(req.ID, "weather engine disabled")
		}

	case "set_weather":
		if c.hub.server.weather != nil {
			var data weather.WeatherData
			if err := json.Unmarshal(req.Payload, &data); err != nil {
				c.sendError(req.ID, "invalid weather JSON")
				return
			}
			c.hub.server.weather.SetData(data)
			c.hub.BroadcastWeatherUpdate(data)
			c.sendReply(req.ID, "ack", map[string]bool{"updated": true})
		} else {
			c.sendError(req.ID, "weather engine disabled")
		}

	default:
		c.sendError(req.ID, fmt.Sprintf("unsupported message type %q", req.Type))
	}
}

func (c *WSClient) sendReply(reqID, resType string, payload interface{}) {
	data, _ := json.Marshal(payload)
	msg, _ := json.Marshal(WSMessage{
		Type:    resType,
		ReplyTo: reqID,
		Payload: data,
	})
	select {
	case c.send <- msg:
	default:
	}
}

func (c *WSClient) sendError(reqID, errMsg string) {
	data, _ := json.Marshal(map[string]string{
		"error": errMsg,
	})
	msg, _ := json.Marshal(WSMessage{
		Type:    "error",
		ReplyTo: reqID,
		Payload: data,
	})
	select {
	case c.send <- msg:
	default:
	}
}

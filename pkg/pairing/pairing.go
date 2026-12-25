package pairing

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"log"
	"math/big"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const (
	SessionTTL      = 120 * time.Second
	DefaultDataFile = "paired_devices.json"
)

type PairedDevice struct {
	ID         string    `json:"id"`
	Name       string    `json:"name"`
	Platform   string    `json:"platform"`
	AppVersion string    `json:"app_version"`
	KeyID      string    `json:"key_id"`
	AuthToken  string    `json:"auth_token"` // Secure 256-bit token
	PairedAt   time.Time `json:"paired_at"`
	LastSeen   time.Time `json:"last_seen"`
	LastIP     string    `json:"last_ip"`
}

type PairingSession struct {
	SessionID   string    `json:"session_id"`
	ClientID    string    `json:"client_id"`
	DeviceName  string    `json:"device_name"`
	Platform    string    `json:"platform"`
	AppVersion  string    `json:"app_version"`
	Code        string    `json:"code"`         // 6-digit numeric string
	DisplayCode string    `json:"display_code"` // e.g. "482-915"
	CreatedAt   time.Time `json:"created_at"`
	ExpiresAt   time.Time `json:"expires_at"`
	ClientIP    string    `json:"client_ip"`
}

type PairingManager struct {
	mu           sync.RWMutex
	dataPath     string
	devices      map[string]*PairedDevice   // id -> device
	tokenMap     map[string]*PairedDevice   // token -> device
	sessions     map[string]*PairingSession // session_id -> session
	onPairNotify func(session *PairingSession)
}

func NewPairingManager(storagePath string) *PairingManager {
	if storagePath == "" {
		storagePath = "/etc/rgb-api/paired_devices.json"
		// Fallback to local config if /etc is unwritable
		if err := os.MkdirAll(filepath.Dir(storagePath), 0755); err != nil {
			home, _ := os.UserHomeDir()
			storagePath = filepath.Join(home, ".config", "arcobocconotto", DefaultDataFile)
		}
	}

	pm := &PairingManager{
		dataPath: storagePath,
		devices:  make(map[string]*PairedDevice),
		tokenMap: make(map[string]*PairedDevice),
		sessions: make(map[string]*PairingSession),
	}

	pm.loadDevices()
	go pm.cleanupSessionsLoop()

	return pm
}

func (pm *PairingManager) SetOnPairNotify(fn func(session *PairingSession)) {
	pm.mu.Lock()
	defer pm.mu.Unlock()
	pm.onPairNotify = fn
}

func (pm *PairingManager) loadDevices() {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	data, err := os.ReadFile(pm.dataPath)
	if err != nil {
		return
	}

	var list []*PairedDevice
	if err := json.Unmarshal(data, &list); err != nil {
		log.Printf("[pairing] Error reading %s: %v", pm.dataPath, err)
		return
	}

	for _, d := range list {
		pm.devices[d.ID] = d
		pm.tokenMap[d.AuthToken] = d
	}
	log.Printf("[pairing] Loaded %d paired devices from %s", len(pm.devices), pm.dataPath)
}

func (pm *PairingManager) saveDevicesLocked() error {
	_ = os.MkdirAll(filepath.Dir(pm.dataPath), 0755)

	list := make([]*PairedDevice, 0, len(pm.devices))
	for _, d := range pm.devices {
		list = append(list, d)
	}

	data, err := json.MarshalIndent(list, "", "  ")
	if err != nil {
		return err
	}

	return os.WriteFile(pm.dataPath, data, 0644)
}

func (pm *PairingManager) cleanupSessionsLoop() {
	ticker := time.NewTicker(30 * time.Second)
	defer ticker.Stop()

	for range ticker.C {
		pm.mu.Lock()
		now := time.Now()
		for id, s := range pm.sessions {
			if now.After(s.ExpiresAt) {
				delete(pm.sessions, id)
			}
		}
		pm.mu.Unlock()
	}
}

// Generate a 6-digit numeric comparison code (000000-999999)
func generate6DigitCode() string {
	n, err := rand.Int(rand.Reader, big.NewInt(1000000))
	if err != nil {
		return fmt.Sprintf("%06d", time.Now().UnixNano()%1000000)
	}
	return fmt.Sprintf("%06d", n.Int64())
}

// Generate random secure token hex
func generateSecureToken(byteLen int) string {
	b := make([]byte, byteLen)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}

func (pm *PairingManager) InitSession(clientID, devName, platform, appVer, clientIP string) (*PairingSession, error) {
	if clientID == "" {
		clientID = generateSecureToken(8)
	}
	if devName == "" {
		devName = "Android Device"
	}
	if platform == "" {
		platform = "Android"
	}

	code := generate6DigitCode()
	dispCode := fmt.Sprintf("%s-%s", code[0:3], code[3:6])
	sessionID := "sess_" + generateSecureToken(16)
	now := time.Now()

	session := &PairingSession{
		SessionID:   sessionID,
		ClientID:    clientID,
		DeviceName:  devName,
		Platform:    platform,
		AppVersion:  appVer,
		Code:        code,
		DisplayCode: dispCode,
		CreatedAt:   now,
		ExpiresAt:   now.Add(SessionTTL),
		ClientIP:    clientIP,
	}

	pm.mu.Lock()
	pm.sessions[sessionID] = session
	notifyFn := pm.onPairNotify
	pm.mu.Unlock()

	log.Printf("[pairing] New pairing session: ID=%s, Device=%q (%s), Code=%s, Expires in %v",
		sessionID, devName, clientIP, dispCode, SessionTTL)

	if notifyFn != nil {
		go notifyFn(session)
	}

	return session, nil
}

func (pm *PairingManager) VerifySession(sessionID, inputCode, clientIP string) (*PairedDevice, string, error) {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	session, exists := pm.sessions[sessionID]
	if !exists {
		return nil, "", fmt.Errorf("invalid or expired pairing session")
	}

	if time.Now().After(session.ExpiresAt) {
		delete(pm.sessions, sessionID)
		return nil, "", fmt.Errorf("pairing session has expired (TTL 120s)")
	}

	// Normalize code (remove hyphens and spaces)
	cleanCode := strings.ReplaceAll(strings.TrimSpace(inputCode), "-", "")
	cleanCode = strings.ReplaceAll(cleanCode, " ", "")

	if cleanCode != session.Code {
		return nil, "", fmt.Errorf("invalid verification code")
	}

	// Session verified! Clean it up
	delete(pm.sessions, sessionID)

	// Create unique persistent device record
	cleanName := strings.ToLower(strings.Map(func(r rune) rune {
		if (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9') {
			return r
		}
		return '-'
	}, session.DeviceName))
	cleanName = strings.Trim(cleanName, "-")
	if cleanName == "" {
		cleanName = "android"
	}

	shortHash := sha256.Sum256([]byte(session.ClientID))
	devID := fmt.Sprintf("dev_%s_%s", cleanName, hex.EncodeToString(shortHash[:3]))
	keyID := fmt.Sprintf("android-%s", devID)
	authToken := generateSecureToken(32) // 256-bit token

	now := time.Now()
	dev := &PairedDevice{
		ID:         devID,
		Name:       session.DeviceName,
		Platform:   session.Platform,
		AppVersion: session.AppVersion,
		KeyID:      keyID,
		AuthToken:  authToken,
		PairedAt:   now,
		LastSeen:   now,
		LastIP:     clientIP,
	}

	pm.devices[dev.ID] = dev
	pm.tokenMap[dev.AuthToken] = dev
	_ = pm.saveDevicesLocked()

	log.Printf("[pairing] Successfully paired device %q (%s, %s) as ID=%s",
		dev.Name, dev.Platform, clientIP, dev.ID)

	return dev, authToken, nil
}

func (pm *PairingManager) ValidateAuthToken(token string, clientIP string) (*PairedDevice, bool) {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	dev, exists := pm.tokenMap[token]
	if !exists {
		return nil, false
	}

	dev.LastSeen = time.Now()
	if clientIP != "" {
		dev.LastIP = clientIP
	}
	return dev, true
}

func (pm *PairingManager) GetDevice(deviceID string) (*PairedDevice, bool) {
	pm.mu.RLock()
	defer pm.mu.RUnlock()
	dev, exists := pm.devices[deviceID]
	return dev, exists
}

func (pm *PairingManager) ListDevices() []*PairedDevice {
	pm.mu.RLock()
	defer pm.mu.RUnlock()

	res := make([]*PairedDevice, 0, len(pm.devices))
	for _, d := range pm.devices {
		res = append(res, d)
	}
	return res
}

func (pm *PairingManager) RevokeDevice(deviceID string) bool {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	dev, exists := pm.devices[deviceID]
	if !exists {
		return false
	}

	delete(pm.tokenMap, dev.AuthToken)
	delete(pm.devices, deviceID)
	_ = pm.saveDevicesLocked()

	log.Printf("[pairing] Revoked paired device ID=%s (%q)", deviceID, dev.Name)
	return true
}

func (pm *PairingManager) RenameDevice(deviceID, newName string) bool {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	dev, exists := pm.devices[deviceID]
	if !exists {
		return false
	}

	dev.Name = newName
	_ = pm.saveDevicesLocked()
	return true
}

func (pm *PairingManager) UpdateDeviceActivity(deviceID, ip string) {
	pm.mu.Lock()
	defer pm.mu.Unlock()

	if dev, exists := pm.devices[deviceID]; exists {
		dev.LastSeen = time.Now()
		if ip != "" {
			dev.LastIP = ip
		}
	}
}

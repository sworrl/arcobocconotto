package server

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha512"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"

	"golang.org/x/crypto/bcrypt"
)

type SecretsFile struct {
	SessionSecret string `json:"session_secret"`
	WebUsers      map[string]struct {
		PasswordHash string `json:"password_hash"`
	} `json:"web_users"`
	APIKeys map[string]struct {
		Secret string `json:"secret"`
		Note   string `json:"note"`
	} `json:"api_keys"`
}

type AuthManager struct {
	mu         sync.RWMutex
	webUsers   map[string]string // username -> bcrypt hash
	apiSecrets map[string]string // keyID -> secret
	sessionKey []byte
	seenNonces map[string]time.Time
}

func NewAuthManager(secretsPath string) (*AuthManager, error) {
	sessionKey := make([]byte, 32)
	_, _ = rand.Read(sessionKey)

	am := &AuthManager{
		webUsers:   make(map[string]string),
		apiSecrets: make(map[string]string),
		sessionKey: sessionKey,
		seenNonces: make(map[string]time.Time),
	}

	// Try reading from secrets file
	if data, err := os.ReadFile(secretsPath); err == nil {
		var sf SecretsFile
		if err := json.Unmarshal(data, &sf); err == nil {
			if sf.SessionSecret != "" {
				if key, err := hex.DecodeString(sf.SessionSecret); err == nil && len(key) >= 16 {
					am.sessionKey = key
				}
			}
			for u, uw := range sf.WebUsers {
				am.webUsers[u] = uw.PasswordHash
			}
			for k, kw := range sf.APIKeys {
				am.apiSecrets[k] = kw.Secret
			}
		}
	}

	// Environment variable overrides / fallbacks
	if envPassHash := os.Getenv("ARCOBOCCONOTTO_WEBUI_PASSWORD_HASH"); envPassHash != "" {
		user := os.Getenv("ARCOBOCCONOTTO_WEBUI_USER")
		if user == "" {
			user = "admin"
		}
		am.webUsers[user] = envPassHash
	}
	if envSecret := os.Getenv("ARCOBOCCONOTTO_API_SECRET"); envSecret != "" {
		keyID := os.Getenv("ARCOBOCCONOTTO_KEY_ID")
		if keyID == "" {
			keyID = "local-cli"
		}
		am.apiSecrets[keyID] = envSecret
	}

	// Periodically prune seen nonces
	go am.pruneNoncesLoop()

	return am, nil
}

func (am *AuthManager) pruneNoncesLoop() {
	ticker := time.NewTicker(60 * time.Second)
	defer ticker.Stop()
	for range ticker.C {
		am.mu.Lock()
		cutoff := time.Now().Add(-5 * time.Minute)
		for k, t := range am.seenNonces {
			if t.Before(cutoff) {
				delete(am.seenNonces, k)
			}
		}
		am.mu.Unlock()
	}
}

func (am *AuthManager) VerifyPassword(username, password string) bool {
	am.mu.RLock()
	defer am.mu.RUnlock()

	hash, exists := am.webUsers[username]
	if !exists || hash == "" {
		return false
	}
	return bcrypt.CompareHashAndPassword([]byte(hash), []byte(password)) == nil
}

func (am *AuthManager) CreateSessionToken(username string) string {
	exp := time.Now().Add(24 * 7 * time.Hour).Unix()
	payload := fmt.Sprintf("%s:%d", username, exp)
	mac := hmac.New(sha512.New, am.sessionKey)
	mac.Write([]byte(payload))
	sig := hex.EncodeToString(mac.Sum(nil))
	return fmt.Sprintf("%s:%s", payload, sig)
}

func (am *AuthManager) VerifySessionToken(token string) bool {
	parts := strings.Split(token, ":")
	if len(parts) != 3 {
		return false
	}
	username, expStr, sig := parts[0], parts[1], parts[2]
	exp, err := strconv.ParseInt(expStr, 10, 64)
	if err != nil || time.Now().Unix() > exp {
		return false
	}

	payload := fmt.Sprintf("%s:%d", username, exp)
	mac := hmac.New(sha512.New, am.sessionKey)
	mac.Write([]byte(payload))
	expectedSig := hex.EncodeToString(mac.Sum(nil))

	return hmac.Equal([]byte(sig), []byte(expectedSig))
}

func (am *AuthManager) VerifyHMAC(r *http.Request, body []byte) bool {
	keyID := r.Header.Get("X-Api-Key-Id")
	tsStr := r.Header.Get("X-Timestamp")
	sig := r.Header.Get("X-Signature")
	nonce := r.Header.Get("X-Nonce")

	if keyID == "" || tsStr == "" || sig == "" {
		return false
	}

	ts, err := strconv.ParseInt(tsStr, 10, 64)
	if err != nil {
		return false
	}

	// 5-minute clock drift limit
	now := time.Now().Unix()
	if ts < now-300 || ts > now+300 {
		return false
	}

	am.mu.Lock()
	secret, exists := am.apiSecrets[keyID]
	if !exists || secret == "" {
		am.mu.Unlock()
		return false
	}

	// Replay protection: if nonce is present, use (keyID, tsStr, nonce), else (keyID, tsStr, sig)
	nonceKey := fmt.Sprintf("%s:%s:%s", keyID, tsStr, sig)
	if nonce != "" {
		nonceKey = fmt.Sprintf("%s:%s:%s", keyID, tsStr, nonce)
	}
	if _, seen := am.seenNonces[nonceKey]; seen {
		am.mu.Unlock()
		return false
	}
	am.seenNonces[nonceKey] = time.Now()
	am.mu.Unlock()

	bodyHash := sha512.Sum512(body)
	bodyHex := hex.EncodeToString(bodyHash[:])

	var toSign string
	if nonce != "" {
		toSign = fmt.Sprintf("%s\n%s\n%s\n%s\n%s", tsStr, nonce, r.Method, r.URL.Path, bodyHex)
	} else {
		toSign = fmt.Sprintf("%s\n%s\n%s\n%s", tsStr, r.Method, r.URL.Path, bodyHex)
	}

	mac := hmac.New(sha512.New, []byte(secret))
	mac.Write([]byte(toSign))
	expectedSig := hex.EncodeToString(mac.Sum(nil))

	return hmac.Equal([]byte(sig), []byte(expectedSig))
}

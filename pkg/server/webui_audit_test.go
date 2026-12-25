package server

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"regexp"
	"strings"
	"testing"

	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/openrgb"
	"golang.org/x/crypto/bcrypt"
)

func TestWebUIAllElementIDsExistInDOM(t *testing.T) {
	raw, err := staticFS.ReadFile("static/index.html")
	if err != nil {
		t.Fatalf("read index.html: %v", err)
	}
	html := string(raw)

	idAttrRe := regexp.MustCompile(`\bid="([A-Za-z0-9_-]+)"`)
	definedIDs := make(map[string]bool)
	for _, m := range idAttrRe.FindAllStringSubmatch(html, -1) {
		definedIDs[m[1]] = true
	}

	getElemRe := regexp.MustCompile(`document\.getElementById\(['"]([A-Za-z0-9_-]+)['"]\)`)
	for _, m := range getElemRe.FindAllStringSubmatch(html, -1) {
		id := m[1]
		if !definedIDs[id] {
			t.Fatalf("index.html JS references document.getElementById(%q) but no id=%q exists in DOM", id, id)
		}
	}
}

func TestWebUIAllReferencedAPIRoutesExist(t *testing.T) {
	raw, err := staticFS.ReadFile("static/index.html")
	if err != nil {
		t.Fatalf("read index.html: %v", err)
	}
	html := string(raw)

	expectedPaths := []string{
		"/api/status",
		"/api/effects",
		"/api/effect/",
		"/api/blackout/toggle",
		"/api/notify",
		"/api/tray/start",
		"/api/brightness",
		"/api/exhaust",
		"/api/controller",
		"/api/music/config",
		"/api/games",
		"/api/games/settings",
		"/api/games/scan",
		"/api/games/preview",
		"/api/games/profile",
		"/api/roms",
		"/api/weather/alert",
		"/ws",
	}
	for _, p := range expectedPaths {
		if !strings.Contains(html, p) {
			t.Fatalf("expected index.html to integrate %q", p)
		}
	}
}

func TestLoginCookieSecureAndStatusShape(t *testing.T) {
	fleet := openrgb.NewFleet("127.0.0.1:0", "127.0.0.1:0")
	eng := effects.NewEngine(fleet)
	am, err := NewAuthManager("")
	if err != nil {
		t.Fatalf("NewAuthManager: %v", err)
	}
	hash, err := bcrypt.GenerateFromPassword([]byte("secret-pass"), bcrypt.MinCost)
	if err != nil {
		t.Fatalf("bcrypt: %v", err)
	}
	am.webUsers["testadmin"] = string(hash)

	srv := NewServer(am, eng, nil, nil, nil)
	form := url.Values{"username": {"testadmin"}, "password": {"secret-pass"}}

	// Plain HTTP localhost login should NOT force Secure=true
	reqHTTP := httptest.NewRequest("POST", "http://127.0.0.1:8000/login", strings.NewReader(form.Encode()))
	reqHTTP.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	recHTTP := httptest.NewRecorder()
	srv.ServeHTTP(recHTTP, reqHTTP)
	if recHTTP.Code != http.StatusFound {
		t.Fatalf("HTTP login status = %d, want 302", recHTTP.Code)
	}
	cookies := recHTTP.Result().Cookies()
	if len(cookies) == 0 || cookies[0].Name != "rgb_session" {
		t.Fatalf("expected rgb_session cookie on HTTP login")
	}
	if cookies[0].Secure {
		t.Fatalf("expected Secure=false on plain HTTP login cookie")
	}

	// Authenticated /api/status should expose expected WebUI keys
	reqStatus := httptest.NewRequest("GET", "http://127.0.0.1:8000/api/status", nil)
	reqStatus.AddCookie(cookies[0])
	recStatus := httptest.NewRecorder()
	srv.ServeHTTP(recStatus, reqStatus)
	if recStatus.Code != http.StatusOK {
		t.Fatalf("GET /api/status = %d, want 200", recStatus.Code)
	}
	var payload map[string]interface{}
	if err := json.Unmarshal(recStatus.Body.Bytes(), &payload); err != nil {
		t.Fatalf("unmarshal /api/status: %v", err)
	}
	for _, k := range []string{"current_effect", "previous_effect", "zones", "brightness", "exhaust", "controller", "copilot", "music", "tray_running"} {
		if _, ok := payload[k]; !ok {
			t.Fatalf("missing key %q in /api/status JSON", k)
		}
	}

	// Proxied HTTPS login should enforce Secure=true
	reqHTTPS := httptest.NewRequest("POST", "http://127.0.0.1:8000/login", strings.NewReader(form.Encode()))
	reqHTTPS.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	reqHTTPS.Header.Set("X-Forwarded-Proto", "https")
	recHTTPS := httptest.NewRecorder()
	srv.ServeHTTP(recHTTPS, reqHTTPS)
	cookiesHTTPS := recHTTPS.Result().Cookies()
	if len(cookiesHTTPS) == 0 || !cookiesHTTPS[0].Secure {
		t.Fatalf("expected Secure=true when X-Forwarded-Proto=https")
	}
}

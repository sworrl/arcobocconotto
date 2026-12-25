package weather

import (
	"math"
	"strings"
)

// SemaphorePose represents left and right arm flag angles (in degrees, 0..360)
type SemaphorePose struct {
	Letter     string  `json:"letter"`
	LeftAngle  float64 `json:"left_angle"`
	RightAngle float64 `json:"right_angle"`
}

// SemaphoreSignalman manages smooth animated semaphore signaling of words/phrases
type SemaphoreSignalman struct {
	CurrentWord     string        `json:"current_word"`
	LetterIdx       int           `json:"letter_index"`
	TargetPose      SemaphorePose `json:"target_pose"`
	CurrentLeftDeg  float64       `json:"current_left_deg"`
	CurrentRightDeg float64       `json:"current_right_deg"`
}

// ICSFlag defines an International Code of Signals maritime flag or pennant
type ICSFlag struct {
	Code        string   `json:"code"`        // e.g., "A", "U", "W", "GALE", "HURRICANE"
	Name        string   `json:"name"`        // e.g., "Alpha", "Gale Warning Pennant"
	Type        string   `json:"type"`        // "alphabet", "pennant", "warning"
	ColorsHex   []string `json:"colors_hex"`  // Key color sequence
	Description string   `json:"description"` // Nautical meaning
}

// StormglassState models 19th-century Admiral FitzRoy storm glass crystallography
type StormglassState struct {
	Morphology    string  `json:"morphology"`     // "Clear Liquid", "Needle Ferning", "Floating Spots", "Rising Crystals", "Bottom Sediment"
	Crystallinity float64 `json:"crystallinity"`  // 0.0 (fully dissolved) to 1.0 (dense crystalline ferning)
	Forecast      string  `json:"forecast"`       // Admiral FitzRoy historic interpretation
	ColorHex      string  `json:"color_hex"`
}

// Full 26-Letter Semaphore Alphabet Angle Matrix
var SemaphoreAlphabet = map[rune]SemaphorePose{
	'A': {Letter: "A", LeftAngle: 225.0, RightAngle: 180.0},
	'B': {Letter: "B", LeftAngle: 270.0, RightAngle: 180.0},
	'C': {Letter: "C", LeftAngle: 315.0, RightAngle: 180.0},
	'D': {Letter: "D", LeftAngle: 0.0, RightAngle: 180.0},
	'E': {Letter: "E", LeftAngle: 180.0, RightAngle: 45.0},
	'F': {Letter: "F", LeftAngle: 180.0, RightAngle: 90.0},
	'G': {Letter: "G", LeftAngle: 180.0, RightAngle: 135.0},
	'H': {Letter: "H", LeftAngle: 270.0, RightAngle: 225.0},
	'I': {Letter: "I", LeftAngle: 315.0, RightAngle: 225.0},
	'J': {Letter: "J", LeftAngle: 0.0, RightAngle: 90.0},
	'K': {Letter: "K", LeftAngle: 0.0, RightAngle: 225.0},
	'L': {Letter: "L", LeftAngle: 45.0, RightAngle: 225.0},
	'M': {Letter: "M", LeftAngle: 90.0, RightAngle: 225.0},
	'N': {Letter: "N", LeftAngle: 135.0, RightAngle: 225.0},
	'O': {Letter: "O", LeftAngle: 315.0, RightAngle: 45.0},
	'P': {Letter: "P", LeftAngle: 0.0, RightAngle: 270.0},
	'Q': {Letter: "Q", LeftAngle: 45.0, RightAngle: 270.0},
	'R': {Letter: "R", LeftAngle: 90.0, RightAngle: 270.0},
	'S': {Letter: "S", LeftAngle: 135.0, RightAngle: 270.0},
	'T': {Letter: "T", LeftAngle: 0.0, RightAngle: 315.0},
	'U': {Letter: "U", LeftAngle: 45.0, RightAngle: 315.0},
	'V': {Letter: "V", LeftAngle: 0.0, RightAngle: 135.0},
	'W': {Letter: "W", LeftAngle: 90.0, RightAngle: 45.0},
	'X': {Letter: "X", LeftAngle: 135.0, RightAngle: 45.0},
	'Y': {Letter: "Y", LeftAngle: 90.0, RightAngle: 0.0},
	'Z': {Letter: "Z", LeftAngle: 90.0, RightAngle: 135.0},
	' ': {Letter: " ", LeftAngle: 180.0, RightAngle: 180.0}, // Rest pose
}

// Standard International Code of Signals (ICS) Flag Dictionary
var ICSFlagDictionary = map[string]ICSFlag{
	"A":         {Code: "A", Name: "Alpha", Type: "alphabet", ColorsHex: []string{"FFFFFF", "0055FF"}, Description: "Diver down; keep well clear at slow speed"},
	"B":         {Code: "B", Name: "Bravo", Type: "alphabet", ColorsHex: []string{"FF0000"}, Description: "Taking in, discharging, or carrying dangerous cargo"},
	"C":         {Code: "C", Name: "Charlie", Type: "alphabet", ColorsHex: []string{"0055FF", "FFFFFF", "FF0000", "FFFFFF", "0055FF"}, Description: "Affirmative (Yes)"},
	"D":         {Code: "D", Name: "Delta", Type: "alphabet", ColorsHex: []string{"FFE600", "0055FF", "FFE600"}, Description: "Keep clear; maneuvering with difficulty"},
	"E":         {Code: "E", Name: "Echo", Type: "alphabet", ColorsHex: []string{"0055FF", "FF0000"}, Description: "Altering course to starboard"},
	"G":         {Code: "G", Name: "Golf", Type: "alphabet", ColorsHex: []string{"FFE600", "0055FF", "FFE600", "0055FF", "FFE600", "0055FF"}, Description: "Require pilot / hauling nets"},
	"H":         {Code: "H", Name: "Hotel", Type: "alphabet", ColorsHex: []string{"FFFFFF", "FF0000"}, Description: "Have a pilot on board"},
	"N":         {Code: "N", Name: "November", Type: "alphabet", ColorsHex: []string{"0055FF", "FFFFFF"}, Description: "Negative (No)"},
	"O":         {Code: "O", Name: "Oscar", Type: "alphabet", ColorsHex: []string{"FFE600", "FF0000"}, Description: "Man overboard"},
	"Q":         {Code: "Q", Name: "Quebec", Type: "alphabet", ColorsHex: []string{"FFE600"}, Description: "Vessel healthy; request free pratique"},
	"U":         {Code: "U", Name: "Uniform", Type: "alphabet", ColorsHex: []string{"FF0000", "FFFFFF"}, Description: "You are running into danger"},
	"W":         {Code: "W", Name: "Whiskey", Type: "alphabet", ColorsHex: []string{"0055FF", "FFFFFF", "FF0000"}, Description: "Require medical assistance"},
	"Z":         {Code: "Z", Name: "Zulu", Type: "alphabet", ColorsHex: []string{"FFE600", "0055FF", "FF0000", "000000"}, Description: "Require a tug"},
	"UW":        {Code: "UW", Name: "Uniform-Whiskey", Type: "phrase", ColorsHex: []string{"FF0000", "FFFFFF", "0055FF"}, Description: "I wish you a pleasant voyage"},
	"NC":        {Code: "NC", Name: "November-Charlie", Type: "phrase", ColorsHex: []string{"0055FF", "FFFFFF", "FF0000"}, Description: "In distress; require immediate assistance"},
	"CRAFT":     {Code: "CRAFT", Name: "Small Craft Advisory", Type: "warning", ColorsHex: []string{"FF0000"}, Description: "Sustained winds 18-33 knots"},
	"GALE":      {Code: "GALE", Name: "Gale Warning", Type: "warning", ColorsHex: []string{"FF0000", "FF0000"}, Description: "Gale force winds 34-47 knots"},
	"STORM":     {Code: "STORM", Name: "Storm Warning", Type: "warning", ColorsHex: []string{"FF0000", "000000", "FF0000"}, Description: "Storm force winds 48-63 knots"},
	"HURRICANE": {Code: "HURRICANE", Name: "Hurricane Warning", Type: "warning", ColorsHex: []string{"FF0000", "000000", "FF0000", "000000"}, Description: "Tropical cyclone winds 64+ knots"},
}

// ComputeStormglass evaluates Admiral FitzRoy's historic storm glass crystallography rules
func ComputeStormglass(tempF, pressureHpa, humidityPct, windMph float64) StormglassState {
	// Rule 1: High pressure (> 1020 hPa) & warm/clear = Liquid completely clear
	if pressureHpa >= 1020.0 && tempF >= 65.0 {
		return StormglassState{
			Morphology:    "Clear Liquid",
			Crystallinity: 0.05,
			Forecast:      "Fair, settled weather and dry atmosphere",
			ColorHex:      "00F0FF",
		}
	}

	// Rule 2: Cold temperature (< 35°F) = Needle-like ferning crystals growing from surface
	if tempF <= 35.0 {
		crystalPower := math.Min(1.0, (35.0-tempF)/30.0)
		return StormglassState{
			Morphology:    "Needle Ferning",
			Crystallinity: 0.60 + crystalPower*0.40,
			Forecast:      "Frost, snow, and freezing winter gales",
			ColorHex:      "E0FFFF",
		}
	}

	// Rule 3: Low pressure (< 1005 hPa) & high wind/storm = Rising crystals and flocculent flakes
	if pressureHpa <= 1005.0 || windMph >= 25.0 {
		return StormglassState{
			Morphology:    "Rising Crystals",
			Crystallinity: 0.85,
			Forecast:      "Storm, gale, and heavy precipitation approaching",
			ColorHex:      "FF3366",
		}
	}

	// Rule 4: High humidity (> 80%) & warm = Liquid murky with floating spot clusters
	if humidityPct >= 80.0 {
		return StormglassState{
			Morphology:    "Floating Spots",
			Crystallinity: 0.45,
			Forecast:      "Dense marine fog, drizzle, and humid cloud cover",
			ColorHex:      "B0C4DE",
		}
	}

	// Rule 5: Falling pressure baseline = Small flakes forming at base
	if pressureHpa < 1013.25 {
		return StormglassState{
			Morphology:    "Bottom Sediment",
			Crystallinity: 0.30,
			Forecast:      "Unsettled atmospheric front developing",
			ColorHex:      "87CEEB",
		}
	}

	// Default fair settled state
	return StormglassState{
		Morphology:    "Clear Solution",
		Crystallinity: 0.10,
		Forecast:      "Moderate barometric stability",
		ColorHex:      "00BFFF",
	}
}

// GetSemaphorePose returns the semaphore arm angles for a given character
func GetSemaphorePose(ch rune) SemaphorePose {
	upper := rune(strings.ToUpper(string(ch))[0])
	if pose, ok := SemaphoreAlphabet[upper]; ok {
		return pose
	}
	return SemaphoreAlphabet[' ']
}

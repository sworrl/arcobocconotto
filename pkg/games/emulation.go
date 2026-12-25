package games

import (
	"bufio"
	"encoding/json"
	"encoding/xml"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
)

// ROMEntry represents an individual game/ROM indexed from ES-DE gamelists,
// RetroArch playlists, ScummVM configs, or populated ROM directories.
type ROMEntry struct {
	ID         string `json:"id"`
	Name       string `json:"name"`
	System     string `json:"system"`
	SystemName string `json:"system_name"`
	Path       string `json:"path"`
	StemLower  string `json:"-"`
	Source     string `json:"source"`
}

// ROMSystemSummary summarizes a console/computer system discovered under ES-DE / RetroArch.
type ROMSystemSummary struct {
	System     string `json:"system"`
	SystemName string `json:"system_name"`
	Count      int    `json:"count"`
}

// emuSystemDisplayNames maps ES-DE / RetroArch system slugs to clean human-readable names.
var emuSystemDisplayNames = map[string]string{
	"arcade":       "Arcade (FBA / MAME)",
	"atari2600":    "Atari 2600",
	"atari5200":    "Atari 5200",
	"atari7800":    "Atari 7800",
	"atarijaguar":  "Atari Jaguar",
	"atarijaguarcd":"Atari Jaguar CD",
	"atarilynx":    "Atari Lynx",
	"atarist":      "Atari ST",
	"c64":          "Commodore 64",
	"amiga":        "Commodore Amiga",
	"colecovision": "ColecoVision",
	"dos":          "MS-DOS (DOSBox)",
	"dreamcast":    "Sega Dreamcast",
	"famicom":      "Nintendo Famicom",
	"fds":          "Famicom Disk System",
	"gamegear":     "Sega Game Gear",
	"gb":           "Nintendo Game Boy",
	"gba":          "Nintendo Game Boy Advance",
	"gbc":          "Nintendo Game Boy Color",
	"gc":           "Nintendo GameCube",
	"genesis":      "Sega Genesis",
	"intellivision":"Mattel Intellivision",
	"mame":         "MAME Arcade",
	"mastersystem": "Sega Master System",
	"megacd":       "Sega Mega-CD",
	"megadrive":    "Sega Mega Drive",
	"model2":       "Sega Model 2",
	"model3":       "Sega Model 3",
	"msx":          "MSX Computer",
	"n3ds":         "Nintendo 3DS",
	"n64":          "Nintendo 64",
	"n64dd":        "Nintendo 64DD",
	"naomi":        "Sega NAOMI",
	"nds":          "Nintendo DS",
	"neogeo":       "SNK Neo Geo",
	"neogeocd":     "SNK Neo Geo CD",
	"neogeocdjp":   "SNK Neo Geo CD (JP)",
	"nes":          "Nintendo Entertainment System",
	"ngp":          "Neo Geo Pocket",
	"ngpc":         "Neo Geo Pocket Color",
	"pcengine":     "NEC PC Engine",
	"pico8":        "PICO-8 Fantasy Console",
	"pokemini":     "Pokemon Mini",
	"ps2":          "Sony PlayStation 2",
	"ps3":          "Sony PlayStation 3",
	"ps4":          "Sony PlayStation 4",
	"ps5":          "Sony PlayStation 5",
	"psp":          "Sony PlayStation Portable",
	"psvita":       "Sony PlayStation Vita",
	"psx":          "Sony PlayStation (PS1)",
	"saturn":       "Sega Saturn",
	"scummvm":      "ScummVM Classic Adventures",
	"sega32x":      "Sega 32X",
	"segacd":       "Sega CD",
	"sfc":          "Nintendo Super Famicom",
	"snes":         "Super Nintendo (SNES)",
	"switch":       "Nintendo Switch",
	"tg16":         "TurboGrafx-16",
	"vectrex":      "GCE Vectrex",
	"virtualboy":   "Nintendo Virtual Boy",
	"wii":          "Nintendo Wii",
	"wiiu":         "Nintendo Wii U",
	"xbox":         "Microsoft Xbox",
	"xbox360":      "Microsoft Xbox 360",
	"zxspectrum":   "Sinclair ZX Spectrum",
	"zx81":         "Sinclair ZX81",
}

func displayNameForEmuSystem(sys string) string {
	lower := strings.ToLower(strings.TrimSpace(sys))
	if n, ok := emuSystemDisplayNames[lower]; ok {
		return n
	}
	return strings.ToUpper(lower)
}

var romTagStripRegex = regexp.MustCompile(`\s*[\(\[].*?[\)\]]`)

// cleanROMTitle strips region/revision tags like `(USA) (Rev 1)` and file extensions for cleaner matching & display.
func cleanROMTitle(raw string) string {
	base := filepath.Base(strings.ReplaceAll(raw, "\\", "/"))
	ext := filepath.Ext(base)
	if ext != "" && len(ext) <= 8 {
		base = strings.TrimSuffix(base, ext)
	}
	cleaned := romTagStripRegex.ReplaceAllString(base, "")
	cleaned = strings.TrimSpace(cleaned)
	if cleaned == "" {
		return strings.TrimSpace(base)
	}
	// Handle "Legend of Zelda, The - Twilight Princess" -> readable without altering uniqueness
	return cleaned
}

type emulatorSpec struct {
	ID          string
	Name        string
	Executables []string
	Platform    string
	SystemHint  string
}

var knownEmulators = []emulatorSpec{
	{ID: "emu_esde", Name: "EmulationStation-DE (ES-DE)", Executables: []string{"ES-DE.exe", "es-de", "EmulationStation.exe"}, Platform: "esde"},
	{ID: "emu_retroarch", Name: "RetroArch (All Cores & Playlists)", Executables: []string{"retroarch.exe", "retroarch"}, Platform: "retroarch"},
	{ID: "emu_dolphin", Name: "Dolphin Emulator (GameCube / Wii)", Executables: []string{"Dolphin.exe", "dolphin-emu"}, Platform: "emulator", SystemHint: "gc"},
	{ID: "emu_primehack", Name: "PrimeHack (Metroid Prime)", Executables: []string{"PrimeHack.exe", "primehack"}, Platform: "emulator", SystemHint: "wii"},
	{ID: "emu_cemu", Name: "Cemu (Nintendo Wii U)", Executables: []string{"Cemu.exe", "cemu"}, Platform: "emulator", SystemHint: "wiiu"},
	{ID: "emu_ryujinx", Name: "Ryujinx (Nintendo Switch)", Executables: []string{"Ryujinx.exe", "ryujinx", "yuzu.exe", "eden.exe"}, Platform: "emulator", SystemHint: "switch"},
	{ID: "emu_azahar", Name: "Azahar / Citra (Nintendo 3DS)", Executables: []string{"azahar.exe", "citra-qt.exe", "lime3ds-gui.exe"}, Platform: "emulator", SystemHint: "n3ds"},
	{ID: "emu_melonds", Name: "melonDS (Nintendo DS)", Executables: []string{"melonDS.exe", "melonds"}, Platform: "emulator", SystemHint: "nds"},
	{ID: "emu_mgba", Name: "mGBA (Game Boy / GBA)", Executables: []string{"mGBA.exe", "mgba-qt.exe", "mgba"}, Platform: "emulator", SystemHint: "gba"},
	{ID: "emu_pcsx2", Name: "PCSX2 (Sony PlayStation 2)", Executables: []string{"pcsx2-qtx64.exe", "pcsx2-qt.exe", "pcsx2.exe", "pcsx2-qt", "pcsx2"}, Platform: "emulator", SystemHint: "ps2"},
	{ID: "emu_duckstation", Name: "DuckStation (Sony PlayStation 1)", Executables: []string{"duckstation-qt-x64-ReleaseLTCG.exe", "duckstation-qt.exe", "duckstation"}, Platform: "emulator", SystemHint: "psx"},
	{ID: "emu_rpcs3", Name: "RPCS3 (Sony PlayStation 3)", Executables: []string{"rpcs3.exe", "rpcs3"}, Platform: "emulator", SystemHint: "ps3"},
	{ID: "emu_ppsspp", Name: "PPSSPP (Sony PSP)", Executables: []string{"PPSSPPWindows64.exe", "PPSSPPWindows.exe", "ppsspp"}, Platform: "emulator", SystemHint: "psp"},
	{ID: "emu_vita3k", Name: "Vita3K (Sony PlayStation Vita)", Executables: []string{"Vita3K.exe", "vita3k"}, Platform: "emulator", SystemHint: "psvita"},
	{ID: "emu_shadps4", Name: "shadPS4 (Sony PlayStation 4)", Executables: []string{"shadPS4QtLauncher.exe", "shadPS4.exe", "shadps4.exe"}, Platform: "emulator", SystemHint: "ps4"},
	{ID: "emu_xemu", Name: "xemu (Original Xbox)", Executables: []string{"xemu.exe", "xemu"}, Platform: "emulator", SystemHint: "xbox"},
	{ID: "emu_xenia", Name: "Xenia Canary (Xbox 360)", Executables: []string{"xenia_canary.exe", "xenia.exe"}, Platform: "emulator", SystemHint: "xbox360"},
	{ID: "emu_bigpemu", Name: "BigPEmu (Atari Jaguar)", Executables: []string{"BigPEmu.exe"}, Platform: "emulator", SystemHint: "atarijaguar"},
	{ID: "emu_supermodel", Name: "Supermodel (Sega Model 3)", Executables: []string{"supermodel.exe"}, Platform: "emulator", SystemHint: "model3"},
	{ID: "emu_scummvm", Name: "ScummVM (Classic Adventures)", Executables: []string{"scummvm.exe", "scummvm"}, Platform: "scummvm", SystemHint: "scummvm"},
	{ID: "emu_mame", Name: "MAME / Arcade", Executables: []string{"mame.exe", "mame64.exe", "mame"}, Platform: "emulator", SystemHint: "mame"},
	{ID: "emu_flycast", Name: "Flycast (Sega Dreamcast / NAOMI)", Executables: []string{"flycast.exe", "flycast"}, Platform: "emulator", SystemHint: "dreamcast"},
	{ID: "emu_ares", Name: "ares (Multi-System Accurate)", Executables: []string{"ares.exe", "ares"}, Platform: "emulator"},
	{ID: "emu_dosbox", Name: "DOSBox / DOSBox-X (MS-DOS)", Executables: []string{"dosbox.exe", "dosbox-x.exe", "dosbox-staging.exe", "dosbox", "dosbox-x", "dosbox-staging"}, Platform: "dosbox", SystemHint: "dos"},
	{ID: "emu_rmg", Name: "Rosalie's Mupen GUI (Nintendo 64)", Executables: []string{"RMG.exe", "rosaliesmupengui.exe"}, Platform: "emulator", SystemHint: "n64"},
}

func findEmulatorByExe(exeName string) *emulatorSpec {
	lower := strings.ToLower(strings.TrimSuffix(filepath.Base(exeName), ".exe"))
	if lower == "" {
		return nil
	}
	for i := range knownEmulators {
		for _, cand := range knownEmulators[i].Executables {
			candLower := strings.ToLower(strings.TrimSuffix(cand, ".exe"))
			if lower == candLower {
				return &knownEmulators[i]
			}
		}
	}
	if strings.Contains(lower, "duckstation") {
		for i := range knownEmulators {
			if knownEmulators[i].ID == "emu_duckstation" {
				return &knownEmulators[i]
			}
		}
	}
	if strings.Contains(lower, "pcsx2") {
		for i := range knownEmulators {
			if knownEmulators[i].ID == "emu_pcsx2" {
				return &knownEmulators[i]
			}
		}
	}
	if strings.Contains(lower, "xenia") {
		for i := range knownEmulators {
			if knownEmulators[i].ID == "emu_xenia" {
				return &knownEmulators[i]
			}
		}
	}
	if strings.Contains(lower, "shadps4") {
		for i := range knownEmulators {
			if knownEmulators[i].ID == "emu_shadps4" {
				return &knownEmulators[i]
			}
		}
	}
	return nil
}

// inferSystemFromCoreOrPath detects console system slug from libretro core filename or ROM path.
func inferSystemFromCoreOrPath(corePath, romPath, defaultSys string) string {
	norm := strings.ToLower(strings.ReplaceAll(romPath, "\\", "/"))
	if idx := strings.Index(norm, "/roms/"); idx >= 0 {
		rest := norm[idx+len("/roms/"):]
		parts := strings.Split(rest, "/")
		if len(parts) > 0 && parts[0] != "" {
			return parts[0]
		}
	}
	core := strings.ToLower(filepath.Base(strings.ReplaceAll(corePath, "\\", "/")))
	switch {
	case strings.Contains(core, "snes") || strings.Contains(core, "bsnes") || strings.Contains(core, "mesen-s"):
		return "snes"
	case strings.Contains(core, "nestopia") || strings.Contains(core, "fceumm") || strings.Contains(core, "mesen"):
		return "nes"
	case strings.Contains(core, "mupen64") || strings.Contains(core, "parallel_n64"):
		return "n64"
	case strings.Contains(core, "dolphin"):
		return "gc"
	case strings.Contains(core, "mgba") || strings.Contains(core, "vba"):
		return "gba"
	case strings.Contains(core, "gambatte") || strings.Contains(core, "sameboy"):
		return "gbc"
	case strings.Contains(core, "melonds") || strings.Contains(core, "desmume"):
		return "nds"
	case strings.Contains(core, "citra") || strings.Contains(core, "azahar"):
		return "n3ds"
	case strings.Contains(core, "beetle_psx") || strings.Contains(core, "swanstation") || strings.Contains(core, "pcsx_rearmed"):
		return "psx"
	case strings.Contains(core, "pcsx2") || strings.Contains(core, "lrps2"):
		return "ps2"
	case strings.Contains(core, "ppsspp"):
		return "psp"
	case strings.Contains(core, "flycast"):
		return "dreamcast"
	case strings.Contains(core, "kronos") || strings.Contains(core, "yabause") || strings.Contains(core, "mednafen_saturn"):
		return "saturn"
	case strings.Contains(core, "genesis_plus_gx") || strings.Contains(core, "picodrive"):
		return "megadrive"
	case strings.Contains(core, "stella"):
		return "atari2600"
	case strings.Contains(core, "fbneo") || strings.Contains(core, "mame"):
		return "arcade"
	case strings.Contains(core, "dosbox"):
		return "dos"
	case strings.Contains(core, "scummvm"):
		return "scummvm"
	case strings.Contains(core, "puae"):
		return "amiga"
	case strings.Contains(core, "vice"):
		return "c64"
	case strings.Contains(core, "mednafen_pce"):
		return "pcengine"
	case strings.Contains(core, "mednafen_ngp"):
		return "ngpc"
	case strings.Contains(core, "mednafen_vb"):
		return "virtualboy"
	}
	if ext := strings.ToLower(filepath.Ext(romPath)); ext != "" {
		switch ext {
		case ".nes", ".unf":
			return "nes"
		case ".sfc", ".smc":
			return "snes"
		case ".n64", ".z64", ".v64":
			return "n64"
		case ".gb":
			return "gb"
		case ".gbc":
			return "gbc"
		case ".gba":
			return "gba"
		case ".nds":
			return "nds"
		case ".3ds", ".cia", ".cxi":
			return "n3ds"
		case ".rvz", ".gcz", ".gcm":
			return "gc"
		case ".wbfs", ".wad":
			return "wii"
		case ".wux", ".wud", ".rpx":
			return "wiiu"
		case ".nsp", ".xci":
			return "switch"
		case ".cso", ".pbp":
			return "psp"
		case ".smd", ".gen", ".md":
			return "megadrive"
		case ".gg":
			return "gamegear"
		case ".sms":
			return "mastersystem"
		case ".a26":
			return "atari2600"
		case ".xiso.iso":
			return "xbox"
		}
	}
	return defaultSys
}

// parseESDEGamelistXML fast-streams an ES-DE/EmulationStation gamelist.xml file using xml.Decoder.
func parseESDEGamelistXML(path, systemSlug string) []ROMEntry {
	f, err := os.Open(path)
	if err != nil {
		return nil
	}
	defer f.Close()

	dec := xml.NewDecoder(bufio.NewReaderSize(f, 64*1024))
	sysName := displayNameForEmuSystem(systemSlug)
	var out []ROMEntry

	var inGame bool
	var curTag, curName, curPath string
	for {
		tok, err := dec.Token()
		if err == io.EOF {
			break
		}
		if err != nil {
			break
		}
		switch el := tok.(type) {
		case xml.StartElement:
			switch el.Name.Local {
			case "game":
				inGame = true
				curName, curPath = "", ""
			default:
				if inGame {
					curTag = el.Name.Local
				}
			}
		case xml.CharData:
			if !inGame {
				continue
			}
			txt := string(el)
			switch curTag {
			case "name":
				curName += txt
			case "path":
				curPath += txt
			}
		case xml.EndElement:
			switch el.Name.Local {
			case "game":
				inGame = false
				curTag = ""
				curName = strings.TrimSpace(curName)
				curPath = strings.TrimSpace(curPath)
				if curPath == "" && curName == "" {
					continue
				}
				if curName == "" {
					curName = cleanROMTitle(curPath)
				}
				if curName == "" || strings.HasPrefix(strings.ToLower(curName), "metadata") || strings.EqualFold(curName, "systeminfo") {
					continue
				}
				stem := strings.ToLower(strings.TrimSuffix(filepath.Base(strings.ReplaceAll(curPath, "\\", "/")), filepath.Ext(curPath)))
				out = append(out, ROMEntry{
					ID:         "emu_" + sanitizeID(systemSlug+"_"+curName),
					Name:       curName,
					System:     systemSlug,
					SystemName: sysName,
					Path:       curPath,
					StemLower:  stem,
					Source:     "es-de",
				})
			default:
				if inGame {
					curTag = ""
				}
			}
		}
	}
	return out
}

type retroArchPlaylistJSON struct {
	Items []struct {
		Path     string `json:"path"`
		Label    string `json:"label"`
		CorePath string `json:"core_path"`
		CoreName string `json:"core_name"`
		DBName   string `json:"db_name"`
	} `json:"items"`
}

func parseRetroArchPlaylistFile(path string) []ROMEntry {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil
	}
	var pl retroArchPlaylistJSON
	if json.Unmarshal(data, &pl) != nil {
		return nil
	}
	var out []ROMEntry
	for _, it := range pl.Items {
		title := strings.TrimSpace(it.Label)
		if title == "" {
			title = cleanROMTitle(it.Path)
		}
		if title == "" {
			continue
		}
		sys := inferSystemFromCoreOrPath(it.CorePath, it.Path, "retroarch")
		stem := strings.ToLower(strings.TrimSuffix(filepath.Base(strings.ReplaceAll(it.Path, "\\", "/")), filepath.Ext(it.Path)))
		out = append(out, ROMEntry{
			ID:         "ra_" + sanitizeID(sys+"_"+title),
			Name:       title,
			System:     sys,
			SystemName: displayNameForEmuSystem(sys),
			Path:       it.Path,
			StemLower:  stem,
			Source:     "retroarch",
		})
	}
	return out
}

// scanESDEAndRetroArch indexes all ES-DE gamelists, RetroArch playlists, emulator binaries,
// and populated console ROM systems across Windows/Linux drives without bloating games.json.
func (m *Manager) scanESDEAndRetroArch(home string, installedExes map[string]string) ([]GameProfile, []ROMEntry, []ROMSystemSummary) {
	var profiles []GameProfile
	var roms []ROMEntry
	seenROM := make(map[string]bool)
	sysCounts := make(map[string]int)

	// 1. Register every known Emulator as an Emulation profile (marking Installed if found on disk)
	for _, em := range knownEmulators {
		_, isInst := installedExes[strings.ToLower(em.Executables[0])]
		if !isInst {
			for _, ex := range em.Executables {
				if _, ok := installedExes[strings.ToLower(ex)]; ok {
					isInst = true
					break
				}
			}
		}
		profiles = append(profiles, GameProfile{
			ID:           em.ID,
			Name:         em.Name,
			Platform:     em.Platform,
			Kind:         "emulator",
			Category:     "Retro & Emulation",
			Source:       "esde",
			Installed:    isInst,
			Executables:  em.Executables,
			Effect:       InferDefaultEffectForContext(em.Name, em.Platform, em.Executables[0], "emulator"),
			Enabled:      true,
			AutoDetected: true,
		})
	}

	// 2. Discover ES-DE gamelist.xml roots
	var gamelistRoots []string
	if appData := os.Getenv("APPDATA"); appData != "" {
		gamelistRoots = append(gamelistRoots,
			filepath.Join(appData, "emudeck", "EmulationStation-DE", "ES-DE", "gamelists"),
			filepath.Join(appData, "ES-DE", "gamelists"),
		)
	}
	gamelistRoots = append(gamelistRoots,
		filepath.Join(home, "ES-DE", "gamelists"),
		filepath.Join(home, ".emulationstation", "gamelists"),
	)
	for _, drive := range listAvailableDrives() {
		gamelistRoots = append(gamelistRoots, filepath.Join(drive, `Emulation\storage\es-de\gamelists`))
	}

	seenSys := make(map[string]bool)
	for _, root := range gamelistRoots {
		entries, err := os.ReadDir(root)
		if err != nil {
			continue
		}
		for _, e := range entries {
			if !e.IsDir() {
				continue
			}
			sys := strings.ToLower(e.Name())
			if sys == "emulators" || strings.HasPrefix(sys, ".") {
				continue
			}
			glPath := filepath.Join(root, e.Name(), "gamelist.xml")
			parsed := parseESDEGamelistXML(glPath, sys)
			if len(parsed) == 0 {
				continue
			}
			seenSys[sys] = true
			for _, r := range parsed {
				key := sys + "|" + strings.ToLower(r.Name)
				if seenROM[key] {
					continue
				}
				seenROM[key] = true
				roms = append(roms, r)
				sysCounts[sys]++
			}
		}
	}

	// 3. Scan RetroArch playlists (.lpl)
	var playlistDirs []string
	if appData := os.Getenv("APPDATA"); appData != "" {
		playlistDirs = append(playlistDirs,
			filepath.Join(appData, "emudeck", "Emulators", "RetroArch", "playlists"),
			filepath.Join(appData, "RetroArch", "playlists"),
		)
	}
	playlistDirs = append(playlistDirs,
		filepath.Join(home, ".config", "retroarch", "playlists"),
		filepath.Join(home, ".var", "app", "org.libretro.RetroArch", "config", "retroarch", "playlists"),
	)
	for _, pDir := range playlistDirs {
		lplFiles, _ := filepath.Glob(filepath.Join(pDir, "*.lpl"))
		for _, lf := range lplFiles {
			items := parseRetroArchPlaylistFile(lf)
			for _, r := range items {
				key := r.System + "|" + strings.ToLower(r.Name)
				if seenROM[key] {
					continue
				}
				seenROM[key] = true
				roms = append(roms, r)
				sysCounts[r.System]++
			}
		}
	}

	// 4. Create Console System Library profiles for every populated console system
	var summaries []ROMSystemSummary
	for sys, count := range sysCounts {
		if count <= 0 {
			continue
		}
		sysName := displayNameForEmuSystem(sys)
		summaries = append(summaries, ROMSystemSummary{
			System:     sys,
			SystemName: sysName,
			Count:      count,
		})
		profiles = append(profiles, GameProfile{
			ID:           "system_" + sanitizeID(sys),
			Name:         sysName + " (Console Library)",
			Platform:     sys,
			Kind:         "emulator",
			Category:     "Retro & Emulation",
			Source:       "esde",
			Installed:    true,
			ROMCount:     count,
			Effect:       InferDefaultEffectForContext(sysName, sys, "", "emulator"),
			Enabled:      true,
			AutoDetected: true,
		})
	}
	sort.Slice(summaries, func(i, j int) bool {
		return summaries[i].Count > summaries[j].Count
	})

	return profiles, roms, summaries
}

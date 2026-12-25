pub mod artwork;
pub mod catalog;
pub mod emulation;
pub mod manager;
pub mod platform;

pub use artwork::*;
pub use catalog::*;
pub use emulation::*;
pub use manager::*;
pub use platform::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn esde_xml_and_retroarch_lpl_parsing() {
        let dir = std::env::temp_dir().join(format!("arco_roms_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let xml_path = dir.join("gamelist.xml");
        fs::write(
            &xml_path,
            "<gameList><game><path>./Super Mario World (USA).sfc</path><name>Super Mario World</name></game></gameList>",
        )
        .unwrap();
        let entries = parse_esde_gamelist_xml(&xml_path, "snes");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Super Mario World");
        assert_eq!(entries[0].system_name, "Super Nintendo (SNES)");

        let lpl_path = dir.join("Nintendo - Game Boy Advance.lpl");
        fs::write(
            &lpl_path,
            r#"{"items":[{"path":"C:\\ROMs\\gba\\Pokemon Emerald (USA).gba","label":"Pokemon - Emerald Version","core_path":"mgba_libretro.dll"}]}"#,
        )
        .unwrap();
        let lpl = parse_retroarch_playlist(&lpl_path);
        assert_eq!(lpl.len(), 1);
        assert_eq!(lpl[0].system, "gba");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn emulator_window_title_and_cmdline_extraction() {
        let emu = KNOWN_EMULATORS.iter().find(|e| e.id == "emu_dolphin").unwrap();
        let (title, sys) = parse_emulator_window_title(emu, "Dolphin 2409 | GZLE01 | The Legend of Zelda: The Wind Waker (USA)");
        assert_eq!(title, "The Legend of Zelda: The Wind Waker");
        assert_eq!(sys, "gc");
        let extracted = extract_rom_path_from_cmdline(r#""C:\Emulators\Dolphin.exe" -e "C:\ROMs\gc\Metroid Prime (USA).rvz""#).unwrap();
        assert!(extracted.ends_with(".rvz"));
    }
}

pub mod builtins;
pub mod engine;
pub mod game_profiles;
pub mod key_tracker;
pub mod modifiers;
pub mod music;
pub mod reactive;
pub mod reactive_touch;
pub mod themes;
pub mod weather;

pub use engine::*;
pub use themes::{blend_palette, parse_hex_slice, smooth_lift_palette, MotionType, ThemeDef, ALL_THEMES};
pub use weather::{interpolate_thermal_spectrum, temperature_to_color};

#[cfg(test)]
mod tests {
    use super::*;
    use arco_core::{is_transient_effect, Color, EngineState};

    #[test]
    fn registry_has_full_effect_catalog() {
        let all = list_effects();
        assert!(all.len() >= 150, "expected >= 150 effects, got {}", all.len());
        for req in [
            "weather_metrics",
            "weather_thunderstorm",
            "music_spectrum",
            "album_art_ambient",
            "game_generative",
            "game_bg3_tactical",
            "type_follow",
            "controller_hud",
            "miku_vocaloid",
            "miku_senbonzakura",
            "rainbow_chain",
            "solid",
            "off",
        ] {
            assert!(has_effect(req), "missing registered effect {req}");
        }
    }

    #[test]
    fn transient_and_theme_categories_work() {
        assert!(is_transient_effect("off"));
        assert!(is_transient_effect("notify_pulse"));
        assert!(is_transient_effect("game_generative"));
        assert!(!is_transient_effect("weather_metrics"));
        assert!(!is_transient_effect("miku_vocaloid"));

        let cats = get_themes_by_category();
        assert!(cats.len() >= 10);
        let themes = get_themes_list();
        assert!(themes.len() >= 120);
        let c = parse_color_or_hex("miku");
        assert_eq!(c, Color::new(0, 240, 255));
        let st = EngineState::default();
        assert_eq!(st.active_effect, "weather_metrics");
    }
}

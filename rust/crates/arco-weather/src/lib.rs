pub mod celestial;
pub mod optics;
pub mod weather;

pub use celestial::*;
pub use optics::*;
pub use weather::*;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn celestial_and_optics_compute_valid_coords() {
        let cel = calculate_celestial_position(40.7128, -74.0060, Utc::now());
        assert!((0.0..=20.0).contains(&cel.sun_x));
        assert!((0.0..=5.0).contains(&cel.sun_y));
        assert!((0.0..=100.0).contains(&cel.moon_illumination));

        let sg = compute_stormglass(25.0, 1002.0, 85.0, 10.0);
        assert_eq!(sg.morphology, "Needle Ferning");
        assert_eq!(text_to_morse("SOS"), "... --- ...");
        assert_eq!(get_semaphore_pose('a').left_angle, 225.0);
    }
}

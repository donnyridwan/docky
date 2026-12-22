//! Balik arah scroll: menentukan sumber sebuah event scroll dan nilai barunya.
//!
//! Bagian ini murni hitungan. Yang memasang event tap dan mengubah event
//! sungguhan ada di `src-tauri/src/platform/scroll.rs`.

use serde::{Deserialize, Serialize};

/// Pengaturan balik arah scroll di settings.json. Mati sampai pengguna menyalakannya.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollSettings {
    pub enabled: bool,
    /// Balik scroll dari mouse beroda.
    pub mouse: bool,
    /// Balik scroll dari trackpad dan Magic Mouse.
    pub trackpad: bool,
    pub vertical: bool,
    pub horizontal: bool,
}

impl Default for ScrollSettings {
    fn default() -> Self {
        // Kebutuhan paling umum: trackpad tetap "natural", roda mouse dibalik.
        ScrollSettings { enabled: false, mouse: true, trackpad: false, vertical: true, horizontal: true }
    }
}

impl ScrollSettings {
    /// `false` kalau tidak ada event yang akan berubah, jadi event tap tidak perlu dipasang.
    pub fn has_effect(&self) -> bool {
        self.enabled && (self.mouse || self.trackpad) && (self.vertical || self.horizontal)
    }

    /// Ringkas menjadi bit, supaya bisa dibaca callback event tap tanpa mengunci apa pun.
    pub fn to_bits(self) -> u8 {
        self.enabled as u8
            | (self.mouse as u8) << 1
            | (self.trackpad as u8) << 2
            | (self.vertical as u8) << 3
            | (self.horizontal as u8) << 4
    }

    pub fn from_bits(bits: u8) -> Self {
        let on = |i: u8| bits & (1 << i) != 0;
        ScrollSettings { enabled: on(0), mouse: on(1), trackpad: on(2), vertical: on(3), horizontal: on(4) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollSource {
    Mouse,
    /// Trackpad, atau Magic Mouse yang tidak bisa dibedakan darinya.
    Trackpad,
}

/// Tentukan sumber event scroll.
///
/// Roda mouse biasa menghasilkan event tidak kontinu. Trackpad dan Magic Mouse
/// kontinu dan selalu punya fase gestur atau fase momentum. Event kontinu tanpa
/// fase datang dari driver mouse yang memperhalus roda (misalnya Logi Options+).
pub fn source_of(continuous: bool, phase: i64, momentum_phase: i64) -> ScrollSource {
    if continuous && (phase != 0 || momentum_phase != 0) {
        ScrollSource::Trackpad
    } else {
        ScrollSource::Mouse
    }
}

/// Keadaan balik arah scroll, untuk ditampilkan di Pengaturan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollStatus {
    Off,
    Active,
    /// macOS belum mengizinkan Docky mengubah event scroll.
    NeedsPermission,
    /// Izin terbaca, tapi macOS tetap menolak event tap (misalnya izinnya hanya
    /// untuk app tertentu di macOS 27.3+).
    Blocked,
}

impl ScrollStatus {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => ScrollStatus::Active,
            2 => ScrollStatus::NeedsPermission,
            3 => ScrollStatus::Blocked,
            _ => ScrollStatus::Off,
        }
    }
}

/// Nama dan cara memberi izin mengubah event berbeda antar versi macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InputPane {
    /// Sampai macOS 26: "Accessibility".
    Accessibility,
    /// macOS 27.0 sampai 27.2: "Device Control and Data Access".
    DeviceControl,
    /// macOS 27.3+: "System & App Protection Override", ditambahkan manual lewat tombol +.
    ProtectionOverride,
}

impl InputPane {
    pub fn for_macos(major: isize, minor: isize) -> Self {
        match (major, minor) {
            (..=26, _) => InputPane::Accessibility,
            (27, ..=2) => InputPane::DeviceControl,
            _ => InputPane::ProtectionOverride,
        }
    }
}

/// Jarak scroll di satu sumbu, dalam tiga satuan yang dibawa event macOS.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AxisDelta {
    pub lines: i64,
    pub fixed: f64,
    pub points: i64,
}

impl AxisDelta {
    pub fn reversed(self) -> Self {
        AxisDelta { lines: -self.lines, fixed: -self.fixed, points: -self.points }
    }

    pub fn is_zero(self) -> bool {
        self.lines == 0 && self.fixed == 0.0 && self.points == 0
    }
}

/// Sumbu yang harus dibalik untuk event dari `source`: `(vertikal, horizontal)`.
pub fn axes_to_reverse(settings: ScrollSettings, source: ScrollSource) -> (bool, bool) {
    let applies = settings.enabled
        && match source {
            ScrollSource::Mouse => settings.mouse,
            ScrollSource::Trackpad => settings.trackpad,
        };
    (applies && settings.vertical, applies && settings.horizontal)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: ScrollSettings =
        ScrollSettings { enabled: true, mouse: true, trackpad: false, vertical: true, horizontal: true };

    #[test]
    fn off_until_the_user_turns_it_on() {
        let s = ScrollSettings::default();
        assert!(!s.enabled);
        assert!(!s.has_effect());
        assert_eq!(axes_to_reverse(s, ScrollSource::Mouse), (false, false));
        assert_eq!(axes_to_reverse(s, ScrollSource::Trackpad), (false, false));
    }

    #[test]
    fn wheel_mouse_is_reversed_and_trackpad_is_left_alone() {
        assert_eq!(axes_to_reverse(ON, source_of(false, 0, 0)), (true, true));
        // Jari bergerak di trackpad (fase "changed" = 2).
        assert_eq!(axes_to_reverse(ON, source_of(true, 2, 0)), (false, false));
        // Meluncur setelah jari diangkat: fase gestur 0, fase momentum terisi.
        assert_eq!(axes_to_reverse(ON, source_of(true, 0, 2)), (false, false));
    }

    #[test]
    fn smooth_mouse_drivers_count_as_mouse() {
        assert_eq!(source_of(true, 0, 0), ScrollSource::Mouse);
    }

    #[test]
    fn trackpad_only_and_single_axis() {
        let s = ScrollSettings { mouse: false, trackpad: true, horizontal: false, ..ON };
        assert_eq!(axes_to_reverse(s, ScrollSource::Trackpad), (true, false));
        assert_eq!(axes_to_reverse(s, ScrollSource::Mouse), (false, false));
    }

    #[test]
    fn no_tap_needed_when_nothing_would_change() {
        assert!(ON.has_effect());
        assert!(!ScrollSettings { mouse: false, ..ON }.has_effect());
        assert!(!ScrollSettings { vertical: false, horizontal: false, ..ON }.has_effect());
    }

    #[test]
    fn permission_pane_follows_macos_version() {
        assert_eq!(InputPane::for_macos(13, 7), InputPane::Accessibility);
        assert_eq!(InputPane::for_macos(26, 6), InputPane::Accessibility);
        assert_eq!(InputPane::for_macos(27, 2), InputPane::DeviceControl);
        assert_eq!(InputPane::for_macos(27, 3), InputPane::ProtectionOverride);
        assert_eq!(InputPane::for_macos(28, 0), InputPane::ProtectionOverride);
    }

    #[test]
    fn status_survives_the_atomic() {
        use ScrollStatus::*;
        for s in [Off, Active, NeedsPermission, Blocked] {
            assert_eq!(ScrollStatus::from_u8(s as u8), s);
        }
    }

    #[test]
    fn bits_round_trip() {
        for bits in 0..32u8 {
            assert_eq!(ScrollSettings::from_bits(bits).to_bits(), bits);
        }
    }

    #[test]
    fn reversing_flips_every_unit_and_twice_is_identity() {
        let d = AxisDelta { lines: 3, fixed: 2.5, points: -24 };
        assert_eq!(d.reversed(), AxisDelta { lines: -3, fixed: -2.5, points: 24 });
        assert_eq!(d.reversed().reversed(), d);
        assert!(AxisDelta::default().is_zero());
    }
}
